//! The doctor's database checks: each host that should run answers, its data is where it
//! should be (its volume, with Raptr's mark in it), the disk it's on has room, its
//! container is published on 127.0.0.1 only (a host opened to other computers is reached
//! through Raptr's own forwarder, never the container), a host opened on purpose has a
//! list of who may connect (and TLS, over the internet), and the passwords file can be
//! read. Nothing here changes anything.

use std::collections::HashMap;
use std::sync::Arc;

use bollard::Docker;
use bollard::models::PortBinding;

use super::{DbHost, HostState, engines, host, metrics, secrets};
use crate::runtime::docker;
use crate::runtime::docker::db;
use crate::server::Inner;
use crate::server::doctor::{Check, Status};
use crate::{Error, ServerState};

fn check(title: &str, status: Status, detail: impl Into<String>, fix: Option<&str>) -> Check {
    Check {
        title: title.into(),
        status,
        detail: detail.into(),
        fix: fix.map(str::to_string),
    }
}

/// Whether a host's container may publish a port on the address `ip`: 127.0.0.1 (or
/// ::1) only, always. A host opened to other computers (its reach) is no exception: its
/// container stays on 127.0.0.1, and Raptr's own forwarder, in Raptr's process, listens
/// for other computers and checks them against the host's list.
pub fn binding_allowed(ip: &str) -> bool {
    ip.parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

/// The addresses a container's ports are published on that `allowed` doesn't take:
/// `0.0.0.0:13306`. An empty address is every address.
pub fn published_beyond(
    ports: &HashMap<String, Option<Vec<PortBinding>>>,
    allowed: impl Fn(&str) -> bool,
) -> Vec<String> {
    let mut found: Vec<String> = ports
        .values()
        .flatten()
        .flatten()
        .filter_map(|b| {
            let ip = match b.host_ip.as_deref().unwrap_or_default() {
                "" => "0.0.0.0",
                ip => ip,
            };
            let port = b.host_port.as_deref().unwrap_or_default();
            (!allowed(ip)).then(|| format!("{ip}:{port}"))
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

/// The ports the container publishes: as it was made, and as it runs.
async fn published(
    docker: &Docker,
    name: &str,
) -> Option<HashMap<String, Option<Vec<PortBinding>>>> {
    let c = docker.inspect_container(name, None).await.ok()?;
    let mut all = c
        .host_config
        .and_then(|h| h.port_bindings)
        .unwrap_or_default();
    if let Some(ports) = c.network_settings.and_then(|n| n.ports) {
        for (k, v) in ports {
            all.insert(format!("{k} (running)"), v);
        }
    }
    Some(all)
}

/// Whether a host should be running: it's kept running, a server using it runs, or
/// Raptr started it.
fn should_run(inner: &Inner, h: &DbHost) -> Option<String> {
    if h.keep_running {
        return Some("it's set to keep running".into());
    }
    let servers = host::servers_of(inner, &h.id);
    let running: Vec<String> = servers
        .iter()
        .filter(|s| {
            inner
                .state(s)
                .is_ok_and(|st| matches!(st, ServerState::Starting | ServerState::Running))
        })
        .map(|s| inner.config(s).map_or_else(|_| s.clone(), |c| c.name))
        .collect();
    if !running.is_empty() {
        return Some(format!("{} uses it", running.join(", ")));
    }
    (inner.dbs.live(&h.id).state == HostState::Running).then(|| "Raptr started it".into())
}

/// Every database check; none when there are no hosts.
pub(crate) async fn checks(inner: &Arc<Inner>) -> Vec<Check> {
    let state = inner.dbs.snapshot();
    if state.hosts.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();

    // The passwords file.
    let unreadable = state
        .hosts
        .iter()
        .find_map(|h| secrets::get(&inner.paths, &host::admin_key(&h.id)).err());
    let missing: Vec<&str> = state
        .hosts
        .iter()
        .filter(|h| {
            matches!(
                secrets::get(&inner.paths, &host::admin_key(&h.id)),
                Ok(None)
            )
        })
        .map(|h| h.name.as_str())
        .collect();
    out.push(match (unreadable, missing.is_empty()) {
        (Some(e), _) => check(
            "Database passwords",
            Status::Fail,
            format!("The passwords file can't be read: {e}"),
            Some("Check databases/secrets.json and secrets.key in Raptr's data folder (Settings → Storage → Data folder): they must be there and readable by you."),
        ),
        (None, false) => check(
            "Database passwords",
            Status::Fail,
            format!("The passwords file has no admin password for {}.", missing.join(", ")),
            Some("Restore databases/secrets.json from a backup of Raptr's data folder."),
        ),
        (None, true) => check("Database passwords", Status::Ok, "Readable.", None),
    });

    let Ok(docker) = docker::connect().await else {
        let needed: Vec<&str> = state
            .hosts
            .iter()
            .filter(|h| should_run(inner, h).is_some())
            .map(|h| h.name.as_str())
            .collect();
        out.push(if needed.is_empty() {
            check(
                "Database hosts",
                Status::Ok,
                "No container engine is running; nothing needs the database hosts now.",
                None,
            )
        } else {
            check(
                "Database hosts",
                Status::Fail,
                format!(
                    "No container engine is running, and {} should be.",
                    needed.join(", ")
                ),
                Some("Start your container engine (Settings → Containers)."),
            )
        });
        return out;
    };

    for h in &state.hosts {
        let same_name = state.hosts.iter().filter(|o| o.name == h.name).count() > 1;
        let title = if same_name {
            format!("{} ({})", h.name, h.id)
        } else {
            h.name.clone()
        };
        out.extend(host_checks(inner, &docker, h, &title).await);
    }
    out
}

async fn host_checks(inner: &Arc<Inner>, docker: &Docker, h: &DbHost, title: &str) -> Vec<Check> {
    let mut out = Vec::new();
    let name = host::docker_name(&inner.paths, &h.id);
    let spec = engines::spec(h.engine);
    let live = inner.dbs.live(&h.id);
    let status = db::status(docker, &name).await;
    let running = status.is_some_and(|(running, _)| running);

    // It answers, when it should run.
    let answers_title = format!("{title}: answers");
    out.push(match (running, should_run(inner, h)) {
        (true, _) => {
            let users = host::file_users(inner, h).unwrap_or_default();
            let auth = users.first().map(|(u, p)| (u.as_str(), p.as_str()));
            if host::answers(docker, &name, h.engine, auth).await {
                check(
                    &answers_title,
                    Status::Ok,
                    format!("Running on port {}.", h.port),
                    None,
                )
            } else {
                check(
                    &answers_title,
                    Status::Fail,
                    "It's running but doesn't answer.",
                    Some("Restart it from Databases, or look at its logs there."),
                )
            }
        }
        (false, Some(why)) => check(
            &answers_title,
            Status::Fail,
            format!(
                "It isn't running, but {why}.{}",
                live.last_error.map(|e| format!(" {e}")).unwrap_or_default()
            ),
            Some("Start it from Databases, or look at its logs there."),
        ),
        (false, None) => check(
            &answers_title,
            Status::Ok,
            "Stopped. It starts with the servers that use it.",
            None,
        ),
    });

    // Its data is where it should be.
    let data_title = format!("{title}: data");
    let volume = host::volume_of(&inner.paths, h);
    out.push(data_check(docker, h, &name, &volume, spec.data_dir, &data_title).await);

    // The disk has room, and nothing is published beyond this computer (while it runs).
    if running {
        let disk_title = format!("{title}: disk");
        out.push(match metrics::disk(docker, &name, h.engine).await {
            Some(d) if super::alerts::disk_bad(&d, false) => check(
                &disk_title,
                if d.used_share() >= 0.98 {
                    Status::Fail
                } else {
                    Status::Warn
                },
                format!(
                    "The disk its data is on is nearly full: {} free of {}.",
                    crate::storage::backup::human_size(d.free),
                    crate::storage::backup::human_size(d.total)
                ),
                Some("Free some space, or give the container engine a bigger disk."),
            ),
            Some(d) => check(
                &disk_title,
                Status::Ok,
                format!(
                    "{} free of {}.",
                    crate::storage::backup::human_size(d.free),
                    crate::storage::backup::human_size(d.total)
                ),
                None,
            ),
            None => check(
                &disk_title,
                Status::Warn,
                "Couldn't read the disk's free space.",
                None,
            ),
        });
    }
    if status.is_some() {
        let ports_title = format!("{title}: ports");
        let beyond = published(docker, &name)
            .await
            .map(|p| published_beyond(&p, binding_allowed));
        let only_here = match super::reach::opened_on_purpose(inner, &h.id) {
            Some(port) => format!(
                "Its container is on 127.0.0.1 only; other computers connect through Raptr on \
                 port {port}."
            ),
            None => "Only this computer can reach it (127.0.0.1).".into(),
        };
        out.push(match beyond {
            Some(b) if b.is_empty() => check(&ports_title, Status::Ok, only_here, None),
            Some(b) => check(
                &ports_title,
                Status::Fail,
                format!("It's published beyond this computer, on {}.", b.join(", ")),
                Some("Restart it from Databases: Raptr makes its container afresh, on 127.0.0.1 only (other computers connect through Raptr, when it's opened to them)."),
            ),
            None => check(&ports_title, Status::Warn, "Couldn't look at its container's ports.", None),
        });
    }
    if let Some(c) = reach_check(inner, h, running, title) {
        out.push(c);
    }
    out
}

/// A host opened to other computers: who may connect (a list, never empty), TLS over the
/// internet, and Raptr listening for it while it runs. `None` when it's closed.
fn reach_check(inner: &Inner, h: &DbHost, running: bool, title: &str) -> Option<Check> {
    use super::reach::ReachMode;
    let r = &h.reach;
    let to = match r.mode {
        ReachMode::Off => return None,
        ReachMode::Lan => "the local network",
        ReachMode::Internet => "the internet",
    };
    let title = format!("{title}: other computers");
    let fix = Some("Open its page in Databases and change Access from other computers.");
    let list = r.allowlist();
    if list.is_empty() {
        return Some(check(
            &title,
            Status::Fail,
            format!("It's open to {to}, but its list of who may connect is empty."),
            fix,
        ));
    }
    if r.mode == ReachMode::Internet && !r.require_tls {
        return Some(check(
            &title,
            Status::Fail,
            "It's open to the internet without requiring TLS: passwords could cross it in plain.",
            fix,
        ));
    }
    if r.require_tls && !super::tls::has_ca(&inner.paths, &h.id) {
        return Some(check(
            &title,
            Status::Fail,
            "It requires TLS but has no CA certificate, so nobody can connect.",
            Some("Turn Access from other computers off and on again: Raptr makes its CA."),
        ));
    }
    if running && let Err(e) = super::reach::forwarder(inner, &h.id) {
        return Some(check(
            &title,
            Status::Fail,
            format!("It's open to {to}, but Raptr can't listen for it: {e}"),
            fix,
        ));
    }
    let tls = if r.require_tls {
        "TLS required"
    } else {
        "TLS not required"
    };
    let n = list.nets().len();
    let entries = if n == 1 { "entry" } else { "entries" };
    if list.is_wide() {
        return Some(check(
            &title,
            Status::Warn,
            format!(
                "Open to {to} on port {} for anyone, or nearly ({tls}): anyone may try its \
                 passwords.",
                r.port
            ),
            fix,
        ));
    }
    Some(check(
        &title,
        Status::Ok,
        format!(
            "Open to {to} on port {} for {n} allowed {entries} ({tls}).",
            r.port
        ),
        None,
    ))
}

/// Its volume (`volume`: [`host::volume_of`], another one after a major move) is there
/// and holds Raptr's mark for it, read through its container `name`.
async fn data_check(
    docker: &Docker,
    h: &DbHost,
    name: &str,
    volume: &str,
    data_dir: &str,
    title: &str,
) -> Check {
    let gone_fix = Some(
        "Open it in Databases: restore its newest backup, or keep the data that's there if it's the right one.",
    );
    if h.data_gone {
        return check(
            title,
            Status::Fail,
            host::gone_message(h, "its volume was lost or replaced"),
            gone_fix,
        );
    }
    let Some(want) = &h.volume_mark else {
        return check(title, Status::Ok, "Not set up yet.", None);
    };
    match db::volume_exists(docker, volume).await {
        Ok(false) => {
            return check(
                title,
                Status::Fail,
                format!(
                    "Its volume ({volume}) is gone: the container engine was reset, or another one is in use."
                ),
                gone_fix,
            );
        }
        Err(e) => {
            return check(
                title,
                Status::Warn,
                format!("Couldn't look at its volume: {e}"),
                None,
            );
        }
        Ok(true) => {}
    }
    // Read through its container; without one, Raptr would have to make one to look.
    let mark: Result<Option<Vec<u8>>, Error> =
        db::read_file(docker, name, &format!("{data_dir}/{}", engines::MARK_FILE)).await;
    match mark {
        Ok(Some(m)) if String::from_utf8_lossy(&m).trim() == want => check(
            title,
            Status::Ok,
            "Its volume is there, with its data.",
            None,
        ),
        Ok(_) => check(
            title,
            Status::Fail,
            format!("Its volume ({volume}) isn't the one it had: it's empty or another one."),
            gone_fix,
        ),
        Err(_) => check(
            title,
            Status::Ok,
            "Its volume is there (its container isn't, so what's in it is checked at its next start).",
            None,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binding(ip: &str, port: &str) -> PortBinding {
        PortBinding {
            host_ip: Some(ip.into()),
            host_port: Some(port.into()),
        }
    }

    #[test]
    fn containers_publish_on_loopback_only() {
        assert!(binding_allowed("127.0.0.1"));
        assert!(binding_allowed("::1"));
        assert!(!binding_allowed("0.0.0.0"));
        assert!(!binding_allowed("192.168.1.20"));
        assert!(!binding_allowed(""));
    }

    #[test]
    fn a_host_opened_on_purpose_is_checked() {
        use super::super::reach::{AllowEntry, Reach, ReachMode};
        let (_dir, core) = super::super::plugins::tests::core_with_link(&[]);
        let inner = &core.inner;
        let open = |mode, allow: &[&str], require_tls| DbHost {
            reach: Reach {
                mode,
                port: 33306,
                allow: allow
                    .iter()
                    .map(|a| AllowEntry {
                        address: a.to_string(),
                        note: String::new(),
                    })
                    .collect(),
                require_tls,
                ..Reach::default()
            },
            ..DbHost::test()
        };
        let status = |h: &DbHost| reach_check(inner, h, false, "MariaDB").map(|c| c.status);
        assert_eq!(status(&DbHost::test()), None);
        assert_eq!(status(&open(ReachMode::Lan, &[], true)), Some(Status::Fail));
        assert_eq!(
            status(&open(ReachMode::Internet, &["203.0.113.7"], false)),
            Some(Status::Fail)
        );
        // TLS required, but no CA yet.
        let lan = open(ReachMode::Lan, &["192.168.1.0/24"], true);
        assert_eq!(status(&lan), Some(Status::Fail));
        super::super::tls::ensure_ca(&inner.paths, "mariadb").unwrap();
        assert_eq!(status(&lan), Some(Status::Ok));
        assert_eq!(
            status(&open(ReachMode::Lan, &["192.168.1.0/24"], false)),
            Some(Status::Ok)
        );
        assert_eq!(
            status(&open(ReachMode::Internet, &["0.0.0.0/0"], true)),
            Some(Status::Warn)
        );
    }

    #[test]
    fn bindings_beyond_this_computer() {
        let allowed = |ip: &str| ip == "127.0.0.1";
        let only_local = HashMap::from([(
            "3306/tcp".to_string(),
            Some(vec![binding("127.0.0.1", "13306")]),
        )]);
        assert!(published_beyond(&only_local, allowed).is_empty());
        let open = HashMap::from([
            (
                "3306/tcp".to_string(),
                Some(vec![binding("127.0.0.1", "13306"), binding("", "13306")]),
            ),
            (
                "3306/tcp (running)".to_string(),
                Some(vec![binding("0.0.0.0", "13306")]),
            ),
            ("33060/tcp".to_string(), None),
        ]);
        assert_eq!(published_beyond(&open, allowed), vec!["0.0.0.0:13306"]);
    }
}

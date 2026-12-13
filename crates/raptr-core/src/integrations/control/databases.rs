//! The database methods (decision 0010): hosts, databases, links, passwords, plugins
//! and a host's backups.

use serde_json::Value;

use crate::Core;
use crate::databases::api::{DatabaseView, HostAction, HostView};
use crate::databases::reach::{AllowEntry, ReachChange, ReachMode, ReachView};
use crate::databases::updates::UpdateState;
use crate::databases::{DbEngine, HostState};
use crate::protocol as p;
use crate::storage::backup::api::to_protocol;

use super::methods::{confirm, confirm_if_ai, parse, reply, server};
use super::{RpcError, RpcResult};

pub const METHODS: &[&str] = &[
    "db_hosts_list",
    "db_host_create",
    "db_host_power",
    "db_host_settings",
    "db_host_delete",
    "db_host_logs",
    "db_host_keep_data",
    "db_host_reach",
    "db_host_reach_set",
    "db_host_ca",
    "db_host_backups",
    "db_host_backup",
    "db_host_restore",
    "db_host_updates",
    "db_host_update",
    "db_host_go_back",
    "databases_list",
    "database_create",
    "database_delete",
    "database_link",
    "database_unlink",
    "database_connection",
    "database_password",
    "database_password_rotate",
    "database_plugins",
    "database_use_plugin",
    "database_backups",
    "database_restore",
    "database_import",
    "database_export",
    "database_jobs",
    "database_job_cancel",
];

fn done(message: impl Into<String>) -> RpcResult {
    reply(p::Done {
        message: message.into(),
    })
}

fn engine(e: DbEngine) -> p::DbEngine {
    match e {
        DbEngine::Mariadb => p::DbEngine::Mariadb,
        DbEngine::Mysql => p::DbEngine::Mysql,
        DbEngine::Postgres => p::DbEngine::Postgres,
        DbEngine::Valkey => p::DbEngine::Valkey,
        DbEngine::Mongodb => p::DbEngine::Mongodb,
    }
}

fn from_protocol(e: p::DbEngine) -> DbEngine {
    match e {
        p::DbEngine::Mariadb => DbEngine::Mariadb,
        p::DbEngine::Mysql => DbEngine::Mysql,
        p::DbEngine::Postgres => DbEngine::Postgres,
        p::DbEngine::Valkey => DbEngine::Valkey,
        p::DbEngine::Mongodb => DbEngine::Mongodb,
    }
}

pub(super) fn state(s: HostState) -> p::DbHostState {
    match s {
        HostState::Stopped => p::DbHostState::Stopped,
        HostState::Starting => p::DbHostState::Starting,
        HostState::Running => p::DbHostState::Running,
        HostState::Stopping => p::DbHostState::Stopping,
        HostState::Failed => p::DbHostState::Failed,
        HostState::DataGone => p::DbHostState::DataGone,
        HostState::NoEngine => p::DbHostState::NoEngine,
    }
}

pub(super) fn host_view(h: HostView) -> p::DbHostView {
    let release = crate::databases::updates::running_version(&h.host);
    p::DbHostView {
        id: h.host.id,
        name: h.host.name,
        engine: engine(h.host.engine),
        release,
        version: h.host.version,
        port: h.host.port,
        memory_mb: h.host.memory_mb,
        keep_running: h.host.keep_running,
        state: state(h.state),
        last_error: h.last_error,
        databases: u32::try_from(h.databases).unwrap_or(u32::MAX),
        size_bytes: h.size_bytes,
        reach: reach_mode(h.host.reach.mode),
        created: h.host.created,
    }
}

fn update_state(s: UpdateState) -> p::DbUpdateState {
    match s {
        UpdateState::Running => p::DbUpdateState::Running,
        UpdateState::Done => p::DbUpdateState::Done,
        UpdateState::RolledBack => p::DbUpdateState::RolledBack,
        UpdateState::Failed => p::DbUpdateState::Failed,
    }
}

fn host_updates(core: &Core, id: &str) -> Result<p::DbHostUpdates, RpcError> {
    let u = core.db_host_updates(id)?;
    let version = core
        .db_hosts()
        .into_iter()
        .find(|h| h.host.id == id)
        .map(|h| h.host.version)
        .unwrap_or_default();
    Ok(p::DbHostUpdates {
        id: id.to_string(),
        version,
        release: u.running,
        patch: u.patch,
        majors: u.majors,
        go_back: u
            .go_back
            .map(|(version, until)| p::DbHostGoBackView { version, until }),
        progress: u.progress.map(|p| p::DbHostUpdateProgress {
            from: p.from,
            to: p.to,
            major: p.major,
            state: update_state(p.state),
            steps: p.steps,
            detail: p.detail,
            message: p.message,
        }),
    })
}

fn reach_mode(m: ReachMode) -> p::DbReachMode {
    match m {
        ReachMode::Off => p::DbReachMode::Off,
        ReachMode::Lan => p::DbReachMode::Lan,
        ReachMode::Internet => p::DbReachMode::Internet,
    }
}

fn reach_view(id: &str, v: ReachView) -> p::DbHostReach {
    p::DbHostReach {
        id: id.to_string(),
        mode: reach_mode(v.reach.mode),
        port: v.reach.port,
        allow: v
            .reach
            .allow
            .into_iter()
            .map(|e| p::DbAllowEntry {
                address: e.address,
                note: e.note,
            })
            .collect(),
        require_tls: v.reach.require_tls,
        upnp: v.reach.upnp,
        names: v.reach.names,
        listening: v.listening,
        problem: v.problem,
        router: v.router,
        refused: v.refused,
        passed: v.passed,
        addresses: v.addresses,
        suggested: v.suggested,
        has_ca: v.has_ca,
        ca_file: v.ca_file,
        connections: v
            .connections
            .into_iter()
            .map(|c| p::DbRemoteConnection {
                database: c.database,
                user: c.user,
                url: c.url,
                command: c.command,
            })
            .collect(),
        recent: v
            .recent
            .into_iter()
            .map(|e| p::DbReachNote {
                time: e.time.to_rfc3339(),
                text: e.text,
                detail: e.detail,
            })
            .collect(),
    }
}

/// Saves a CA certificate to a new `.pem` / `.crt` file; where it went.
fn save_ca(to: &str, pem: &str) -> Result<String, RpcError> {
    let path = std::path::Path::new(to.trim());
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase);
    if !path.is_absolute() || !matches!(ext.as_deref(), Some("pem" | "crt")) {
        return Err(RpcError::params(
            "save_to must be a full path ending in .pem or .crt",
        ));
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| {
            RpcError::new(
                RpcError::FAILED,
                match e.kind() {
                    std::io::ErrorKind::AlreadyExists => {
                        format!("{} is already there; pick another name", path.display())
                    }
                    _ => format!("couldn't save {}: {e}", path.display()),
                },
            )
        })?;
    std::io::Write::write_all(&mut file, pem.as_bytes())
        .map_err(|e| RpcError::new(RpcError::FAILED, format!("couldn't save it: {e}")))?;
    Ok(path.display().to_string())
}

fn reach_change(q: &p::DbHostReachSet) -> ReachChange {
    ReachChange {
        mode: match q.mode {
            p::DbReachMode::Off => ReachMode::Off,
            p::DbReachMode::Lan => ReachMode::Lan,
            p::DbReachMode::Internet => ReachMode::Internet,
        },
        allow: q.allow.as_ref().map(|list| {
            list.iter()
                .map(|e| AllowEntry {
                    address: e.address.clone(),
                    note: e.note.clone(),
                })
                .collect()
        }),
        port: q.port,
        require_tls: q.require_tls,
        upnp: q.upnp,
        names: q.names.clone(),
        everyone: q.everyone,
    }
}

fn database_view(core: &Core, d: DatabaseView) -> p::DatabaseView {
    p::DatabaseView {
        id: d.database.id,
        host: d.database.host,
        host_name: d.host_name,
        engine: engine(d.engine),
        name: d.database.name,
        user: d.database.user,
        links: d
            .links
            .into_iter()
            .map(|l| p::DatabaseLinkView {
                server_name: core
                    .server(&l.server)
                    .map_or_else(|| l.server.clone(), |s| s.config.name),
                server: l.server,
                label: l.label,
                plugins: l.plugins,
            })
            .collect(),
        size_bytes: d.size_bytes,
        created: d.database.created,
    }
}

fn host_exists(core: &Core, id: &str) -> Result<(), RpcError> {
    if core.db_hosts().iter().any(|h| h.host.id == id) {
        Ok(())
    } else {
        Err(RpcError::params(format!(
            "no database host {id:?}; call db_hosts_list"
        )))
    }
}

/// Calls a database method in this process (the CLI, when the app isn't open).
pub async fn call(core: &Core, method: &str, params: Value) -> Result<Value, String> {
    if super::database_browser::METHODS.contains(&method) {
        return super::database_browser::dispatch(core, method, &params)
            .await
            .map_err(|e| e.message);
    }
    dispatch(core, method, &params).await.map_err(|e| e.message)
}

pub(super) async fn dispatch(core: &Core, method: &str, params: &Value) -> RpcResult {
    match method {
        "db_hosts_list" => reply(
            core.db_hosts()
                .into_iter()
                .map(host_view)
                .collect::<Vec<_>>(),
        ),
        "db_host_create" => {
            let q: p::DbHostCreate = parse(params)?;
            let engine = from_protocol(q.engine);
            let host = core
                .create_db_host(q.name, engine, q.memory_mb, q.version)
                .await?;
            let view = core
                .db_hosts()
                .into_iter()
                .find(|h| h.host.id == host.id)
                .map(host_view);
            reply(view)
        }
        "db_host_power" => {
            let q: p::DbHostPower = parse(params)?;
            host_exists(core, &q.id)?;
            let action = match q.action {
                p::DbHostAction::Start => HostAction::Start,
                p::DbHostAction::Stop => HostAction::Stop,
                p::DbHostAction::Restart => HostAction::Restart,
            };
            core.db_host_power(&q.id, action).await?;
            done("Done.")
        }
        "db_host_settings" => {
            let q: p::DbHostSettings = parse(params)?;
            host_exists(core, &q.id)?;
            core.set_db_host_settings(&q.id, q.memory_mb, q.keep_running)?;
            done("Saved. Memory changes are used from its next start.")
        }
        "db_host_delete" => {
            let q: p::DbHostDelete = parse(params)?;
            host_exists(core, &q.id)?;
            confirm(
                q.confirm,
                &format!(
                    "This deletes the database host {} and every database in it (a final \
                     backup is kept for 30 days).",
                    q.id
                ),
            )?;
            core.delete_db_host(&q.id).await?;
            done("Deleted. Its final backup is kept for 30 days.")
        }
        "db_host_logs" => {
            let q: p::DbHostLogs = parse(params)?;
            host_exists(core, &q.id)?;
            let lines = q.lines.unwrap_or(200).clamp(1, 2000) as usize;
            reply(core.db_host_logs(&q.id, lines).await?)
        }
        "db_host_keep_data" => {
            let q: p::DbHostId = parse(params)?;
            host_exists(core, &q.id)?;
            core.keep_db_host_data(&q.id).await?;
            done("Kept its data, and it's running.")
        }
        "db_host_reach" => {
            let q: p::DbHostId = parse(params)?;
            host_exists(core, &q.id)?;
            reply(reach_view(&q.id, core.db_host_reach(&q.id).await?))
        }
        "db_host_reach_set" => {
            let q: p::DbHostReachSet = parse(params)?;
            host_exists(core, &q.id)?;
            let change = reach_change(&q);
            if core.db_host_reach_widens(&q.id, &change)? {
                confirm_if_ai(
                    q.confirm,
                    &format!(
                        "This lets more computers connect to the database host {} from \
                         the {}.",
                        q.id,
                        match q.mode {
                            p::DbReachMode::Internet => "internet",
                            _ => "local network",
                        }
                    ),
                )?;
            }
            let (view, message) = core.set_db_host_reach(&q.id, change).await?;
            reply(p::DbHostReachSaved {
                message,
                reach: reach_view(&q.id, view),
            })
        }
        "db_host_ca" => {
            let q: p::DbHostCaQuery = parse(params)?;
            host_exists(core, &q.id)?;
            let pem = core.db_host_ca(&q.id)?;
            let saved_to = match q.save_to {
                Some(to) => Some(save_ca(&to, &pem)?),
                None => None,
            };
            reply(p::DbHostCa {
                pem,
                file_name: crate::databases::tls::ca_download_name(&q.id),
                saved_to,
            })
        }
        "db_host_backups" => {
            let q: p::DbHostId = parse(params)?;
            host_exists(core, &q.id)?;
            reply(
                core.db_host_backups(&q.id)?
                    .iter()
                    .map(|b| to_protocol(b, vec!["local".into()]))
                    .collect::<Vec<_>>(),
            )
        }
        "db_host_backup" => {
            let q: p::DbHostId = parse(params)?;
            host_exists(core, &q.id)?;
            let made = core.backup_db_host(&q.id).await?;
            reply(to_protocol(&made, vec!["local".into()]))
        }
        "db_host_restore" => {
            let q: p::DbHostRestore = parse(params)?;
            host_exists(core, &q.id)?;
            confirm(
                q.confirm,
                &format!(
                    "This puts the databases in {} back as they were in the backup {} \
                     (what's there now is backed up first).",
                    q.id, q.backup
                ),
            )?;
            core.restore_db_host(&q.id, &q.backup).await?;
            done("Restored.")
        }
        "db_host_updates" => {
            let q: p::DbHostId = parse(params)?;
            host_exists(core, &q.id)?;
            reply(host_updates(core, &q.id)?)
        }
        "db_host_update" => {
            let q: p::DbHostUpdate = parse(params)?;
            host_exists(core, &q.id)?;
            confirm_if_ai(
                q.confirm,
                &format!(
                    "This updates the database host {} (it's backed up first, and stops for a \
                     moment).",
                    q.id
                ),
            )?;
            let started = core.update_db_host(&q.id, q.to.as_deref())?;
            let next = if started.major {
                format!(
                    "Moving to {}: follow it with db_host_updates. Its old data is kept 7 days \
                     for db_host_go_back.",
                    started.to
                )
            } else {
                format!(
                    "Updating to {}: follow it with db_host_updates (it rolls back by itself \
                     if it doesn't check clean).",
                    started.to
                )
            };
            reply(p::DbHostUpdateStarted {
                id: q.id,
                from: started.from,
                to: started.to,
                major: started.major,
                next,
            })
        }
        "db_host_go_back" => {
            let q: p::DbHostGoBack = parse(params)?;
            host_exists(core, &q.id)?;
            confirm(
                q.confirm,
                &format!(
                    "This puts the database host {} back on the version it had before its \
                     move; what was written since is backed up, then left behind.",
                    q.id
                ),
            )?;
            done(core.db_host_go_back(&q.id).await?)
        }
        "databases_list" => {
            let q: p::DatabasesList = parse(params)?;
            if let Some(s) = &q.server {
                server(core, s)?;
            }
            reply(
                core.databases(q.server.as_deref())
                    .into_iter()
                    .map(|d| database_view(core, d))
                    .collect::<Vec<_>>(),
            )
        }
        "database_create" => {
            let q: p::DatabaseCreate = parse(params)?;
            if let Some(s) = &q.server {
                server(core, s)?;
            }
            let made = core
                .create_database_with(q.engine.map(from_protocol), q.host, &q.label, q.server)
                .await?;
            let view = core
                .databases(None)
                .into_iter()
                .find(|d| d.database.id == made.id)
                .map(|d| database_view(core, d));
            reply(view)
        }
        "database_delete" => {
            let q: p::DatabaseDelete = parse(params)?;
            confirm(
                q.confirm,
                &format!(
                    "This deletes the database {} and everything in it (its host is \
                     backed up first).",
                    q.id
                ),
            )?;
            core.delete_database(&q.id).await?;
            done("Deleted.")
        }
        "database_link" => {
            let q: p::DatabaseLink = parse(params)?;
            server(core, &q.server)?;
            let link = core.link_database(&q.id, &q.server, q.label.as_deref())?;
            done(format!(
                "Linked as {}. The server gets it from its next start.",
                link.label
            ))
        }
        "database_unlink" => {
            let q: p::DatabaseUnlink = parse(params)?;
            core.unlink_database(&q.id, &q.server)?;
            done("Unlinked. The database stays.")
        }
        "database_connection" => {
            let q: p::DatabaseConnectionQuery = parse(params)?;
            if let Some(s) = &q.server {
                server(core, s)?;
            }
            let c = core.database_connection(&q.id, q.server.as_deref())?;
            let variables = match &q.server {
                Some(s) => crate::databases::servers::variable_names(core, s, &q.id),
                None => Vec::new(),
            };
            let of = core
                .databases(None)
                .into_iter()
                .find(|d| d.database.id == q.id)
                .map_or(DbEngine::Mariadb, |d| d.engine);
            reply(p::DatabaseConnection {
                url: c.url_without_password(of),
                host: c.host,
                port: c.port,
                database: c.database,
                user: c.user,
                variables,
            })
        }
        "database_password" => {
            let q: p::DatabasePasswordQuery = parse(params)?;
            confirm_if_ai(
                q.confirm,
                &format!("This shows the password of the database {}.", q.id),
            )?;
            let c = core.database_connection(&q.id, None)?;
            reply(p::DatabasePassword {
                password: c.password,
            })
        }
        "database_password_rotate" => {
            let q: p::DatabaseId = parse(params)?;
            core.rotate_database_password(&q.id).await?;
            done("New password set. Linked servers get it from their next start.")
        }
        "database_plugins" => {
            let q: p::DatabasePluginsQuery = parse(params)?;
            server(core, &q.server)?;
            reply(crate::databases::plugins::on_server(core, &q.server)?)
        }
        "database_use_plugin" => {
            let q: p::DatabaseUsePlugin = parse(params)?;
            server(core, &q.server)?;
            confirm_if_ai(
                q.confirm,
                &format!(
                    "This switches {} on {} to the database {} ({}).",
                    q.plugin,
                    q.server,
                    q.id,
                    if q.start_empty {
                        "it starts empty there, and its data in its own files stays behind"
                    } else {
                        "moving its data where it can"
                    }
                ),
            )?;
            let message = core
                .use_database_for_plugin(&q.server, &q.id, &q.plugin, q.start_empty)
                .await?;
            done(message)
        }
        "database_backups" => {
            let q: p::DatabaseId = parse(params)?;
            let found = core.database_backups(&q.id)?;
            reply(
                found
                    .into_iter()
                    .map(|(server, source_name, b)| p::DatabaseBackup {
                        name: b.name,
                        server,
                        source_name,
                        created: b.created.to_rfc3339(),
                        automatic: b.automatic,
                        label: b.label,
                    })
                    .collect::<Vec<_>>(),
            )
        }
        "database_restore" => {
            let q: p::DatabaseRestore = parse(params)?;
            if let Some(s) = &q.server {
                server(core, s)?;
            }
            let from = match &q.server {
                Some(s) => format!("{s}'s backup {}", q.backup),
                None => format!("its host's backup {}", q.backup),
            };
            confirm(
                q.confirm,
                &format!(
                    "This puts the database {} back as it was in {from} (its host is backed \
                     up first; the servers using it must be stopped).",
                    q.id
                ),
            )?;
            core.restore_database(&q.id, q.server, &q.backup).await?;
            done("Restored.")
        }
        "database_import" => {
            let q: p::DatabaseImport = parse(params)?;
            confirm(
                q.confirm,
                &format!(
                    "This runs {} in the database {} (its host is backed up first, and the \
                     database is put back as it was if it fails).",
                    q.file, q.id
                ),
            )?;
            let job = core.import_database(&q.id, &q.file)?;
            reply(p::DatabaseJobStarted { job })
        }
        "database_export" => {
            let q: p::DatabaseExport = parse(params)?;
            confirm_if_ai(
                q.confirm,
                &format!(
                    "This saves the database {} with all its data to {} on this computer.",
                    q.id, q.to
                ),
            )?;
            let job = core.export_database(&q.id, &q.to)?;
            reply(p::DatabaseJobStarted { job })
        }
        "database_jobs" => {
            let q: p::DatabaseJobsQuery = parse(params)?;
            reply(crate::databases::jobs::list(q.id.as_deref()))
        }
        "database_job_cancel" => {
            let q: p::DatabaseJobCancel = parse(params)?;
            reply(p::TransferCancelled {
                cancelled: crate::databases::jobs::cancel(q.job),
            })
        }
        _ => Err(RpcError::new(RpcError::NO_METHOD, "no such method")),
    }
}

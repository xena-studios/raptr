//! Database hosts' numbers, events and doctor checks in a real container engine
//! (decision 0010, stage 3). Runs only with `RAPTR_DOCKER_TESTS=1`: it pulls MariaDB,
//! MySQL, PostgreSQL, Valkey and MongoDB and starts containers. Everything it makes is labelled with its
//! own data folder's scope and removed at the end, even on failure.

mod common;

use std::process::{Command, Output, Stdio};
use std::time::Duration;

use raptr_core::databases::api::HostAction;
use raptr_core::databases::{DbEngine, HostState, host};
use raptr_core::protocol::{DatabaseJobKind, DatabaseJobState};
use raptr_core::server::doctor::{Check, Status};
use raptr_core::storage::paths::Paths;
use raptr_core::{Core, Event};

/// Removes this data folder's containers, volumes and networks when dropped.
struct Cleanup(String);

impl Drop for Cleanup {
    fn drop(&mut self) {
        let label = format!("label=raptr.data={}", self.0);
        let ids = |args: &[&str]| -> Vec<String> {
            let out = docker(args);
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(str::to_string)
                .filter(|l| !l.is_empty())
                .collect()
        };
        for c in ids(&["ps", "-aq", "--filter", &label]) {
            docker(&["rm", "-f", &c]);
        }
        for v in ids(&["volume", "ls", "-q", "--filter", &label]) {
            docker(&["volume", "rm", "-f", &v]);
        }
        for n in ids(&["network", "ls", "-q", "--filter", &label]) {
            docker(&["network", "rm", &n]);
        }
    }
}

fn docker(args: &[&str]) -> Output {
    Command::new("docker")
        .args(args)
        .output()
        .expect("docker runs")
}

/// The doctor's checks about one host (titled "<name>: …").
fn about<'a>(checks: &'a [Check], name: &str) -> Vec<&'a Check> {
    let start = format!("{name}: ");
    checks
        .iter()
        .filter(|c| c.title.starts_with(&start))
        .collect()
}

/// Waits up to `limit` for an event `want` takes.
fn wait_event(core: &Core, limit: Duration, want: impl Fn(&Event) -> bool) -> bool {
    let events = core.events();
    core.block_on(async {
        tokio::time::timeout(limit, async {
            loop {
                match events.recv().await {
                    Ok(e) if want(&e) => return true,
                    Ok(_) => {}
                    Err(_) => return false,
                }
            }
        })
        .await
        .unwrap_or(false)
    })
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn metrics_events_and_doctor_on_real_hosts() {
    if std::env::var("RAPTR_DOCKER_TESTS").as_deref() != Ok("1") {
        panic!("Set RAPTR_DOCKER_TESTS=1 to run the database host tests (they need Docker)");
    }
    let (dir, core, server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));

    // One host of each engine, each with a database.
    let mut hosts = Vec::new();
    for (engine, label) in [
        (DbEngine::Mariadb, "LuckPerms"),
        (DbEngine::Postgres, "Plan"),
        (DbEngine::Mysql, "CoreProtect"),
        (DbEngine::Valkey, "cache"),
        (DbEngine::Mongodb, "docs"),
    ] {
        let db = core
            .block_on(core.create_database_with(Some(engine), None, label, Some(server.clone())))
            .unwrap();
        let h = core
            .db_hosts()
            .into_iter()
            .find(|h| h.host.id == db.host)
            .unwrap();
        assert_eq!(h.state, HostState::Running, "{:?}", h.last_error);
        hosts.push((h.host, db.name));
    }

    // A MariaDB connection held open while it's sampled.
    let (mariadb, _) = &hosts[0];
    let name = host::docker_name(&paths, &mariadb.id);
    let mut held = Command::new("docker")
        .args([
            "exec",
            &name,
            "mariadb",
            "--defaults-extra-file=/etc/raptr/root.cnf",
            "-e",
            "SELECT SLEEP(20)",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_secs(2));

    // Real numbers from each engine.
    for (h, database) in &hosts {
        let m = core.block_on(core.db_host_metrics(&h.id)).unwrap();
        assert_eq!(m.state, HostState::Running, "{}", h.id);
        assert!(m.started_at.is_some(), "{}: {m:?}", h.id);
        assert!(m.cpu_percent.is_some(), "{}: {m:?}", h.id);
        assert!(
            m.memory_bytes.is_some_and(|b| b > 1024 * 1024),
            "{}: {m:?}",
            h.id
        );
        assert_eq!(m.memory_limit_bytes, u64::from(h.memory_mb) * 1024 * 1024);
        let disk = m.disk.unwrap_or_else(|| panic!("{}: no disk: {m:?}", h.id));
        assert!(disk.total > 0 && disk.free > 0 && disk.free <= disk.total);
        assert!(m.volume_bytes.is_some_and(|b| b > 0), "{}: {m:?}", h.id);
        let c = m
            .connections
            .unwrap_or_else(|| panic!("{}: no connections: {m:?}", h.id));
        match h.engine {
            // Sized to memory: a fifth of it, at least 50.
            DbEngine::Mariadb | DbEngine::Mysql | DbEngine::Postgres => {
                assert_eq!(c.max, h.memory_mb / 5)
            }
            DbEngine::Valkey => assert!(c.max > 0, "{c:?}"),
            // What it has room for, from `--maxConns`.
            DbEngine::Mongodb => assert_eq!(c.max, h.memory_mb / 5),
        }
        if h.engine == DbEngine::Mariadb {
            assert!(c.current >= 1, "the held connection: {c:?}");
        }
        assert!(
            m.databases.iter().any(|(n, _)| n == database),
            "{}: {m:?}",
            h.id
        );
    }
    let _ = held.kill();
    let _ = held.wait();

    // Watched: samples follow as events.
    assert!(
        wait_event(&core, Duration::from_secs(20), |e| matches!(
            e,
            Event::DbHostStats { id, metrics } if id == &mariadb.id && metrics.cpu_percent.is_some()
        )),
        "no stats event"
    );

    // A backup is followed as a job, to its end.
    let backup = core.backup_db_host(&mariadb.id);
    assert!(
        wait_event(&core, Duration::from_secs(60), |e| matches!(
            e,
            Event::DatabaseJob(j) if j.database == mariadb.id
                && j.kind == DatabaseJobKind::Backup
                && j.state == DatabaseJobState::Done
        )),
        "no finished backup job"
    );
    core.block_on(backup).unwrap();

    // The doctor: every host healthy.
    let checks = core.block_on(core.doctor());
    let passwords = checks
        .iter()
        .find(|c| c.title == "Database passwords")
        .unwrap();
    assert_eq!(passwords.status, Status::Ok, "{passwords:?}");
    for (h, _) in &hosts {
        let mine = about(&checks, &h.name);
        assert_eq!(mine.len(), 4, "{}: {mine:#?}", h.name);
        for c in mine {
            assert_ne!(c.status, Status::Fail, "{c:?}");
            if !c.title.ends_with(": disk") {
                assert_eq!(c.status, Status::Ok, "{c:?}");
            }
        }
    }

    // MariaDB's volume removed behind Raptr's back: the doctor says its data is gone.
    core.block_on(core.db_host_power(&mariadb.id, HostAction::Stop))
        .unwrap();
    docker(&["rm", "-f", &name]);
    let removed = docker(&["volume", "rm", &name]);
    assert!(removed.status.success(), "{removed:?}");
    let checks = core.block_on(core.doctor());
    let data = checks
        .iter()
        .find(|c| c.title == format!("{}: data", mariadb.name))
        .unwrap();
    assert_eq!(data.status, Status::Fail, "{data:?}");
    assert!(data.detail.contains("gone"), "{data:?}");
    // The others are still fine.
    for (h, _) in &hosts[1..] {
        for c in about(&checks, &h.name) {
            assert_ne!(c.status, Status::Fail, "{c:?}");
        }
    }
}

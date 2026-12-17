//! Database host updates in a real container engine (decision 0010, "Updates"): a patch
//! update keeps the data, one whose check fails rolls back, a major move (MariaDB 11.4 →
//! 11.8, PostgreSQL 17 → 18) keeps the data and users, and Go back puts the old version
//! and data back. Runs only with `RAPTR_DOCKER_TESTS=1`. Everything it makes is labelled
//! with its own data folder's scope and removed at the end, even on failure.

mod common;

use std::process::{Command, Output};
use std::time::{Duration, Instant};

use raptr_core::Core;
use raptr_core::databases::updates::{self, UpdateState};
use raptr_core::databases::{DbEngine, HostState, host};
use raptr_core::storage::paths::Paths;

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

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn enabled() -> bool {
    if std::env::var("RAPTR_DOCKER_TESTS").as_deref() == Ok("1") {
        return true;
    }
    panic!("Set RAPTR_DOCKER_TESTS=1 to run the database update tests (they need Docker)");
}

/// Runs SQL as a database user over TCP from inside the host's container.
fn sql(engine: DbEngine, container: &str, user: &str, password: &str, db: &str, q: &str) -> Output {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => docker(&[
            "exec",
            "-e",
            &format!("MYSQL_PWD={password}"),
            container,
            raptr_core::databases::engines::client(engine),
            "-h127.0.0.1",
            "-P3306",
            &format!("-u{user}"),
            "-N",
            db,
            "-e",
            q,
        ]),
        _ => docker(&[
            "exec",
            "-e",
            &format!("PGPASSWORD={password}"),
            container,
            "psql",
            "-h",
            "127.0.0.1",
            "-U",
            user,
            "-d",
            db,
            "-X",
            "-A",
            "-t",
            "-v",
            "ON_ERROR_STOP=1",
            "-c",
            q,
        ]),
    }
}

/// Starts an update and waits for it to end; how it ended, and its message.
fn update(core: &Core, id: &str, to: Option<&str>) -> (UpdateState, String) {
    core.update_db_host(id, to).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15 * 60);
    loop {
        let p = core.db_host_updates(id).unwrap().progress.unwrap();
        if p.state != UpdateState::Running {
            eprintln!("{id} → {}: {:?}\n  {}", p.to, p.state, p.steps.join("\n  "));
            return (p.state, p.message.unwrap_or_default());
        }
        assert!(Instant::now() < deadline, "the update didn't end: {p:?}");
        std::thread::sleep(Duration::from_millis(500));
    }
}

fn host_of(core: &Core, id: &str) -> raptr_core::databases::api::HostView {
    core.db_hosts()
        .into_iter()
        .find(|h| h.host.id == id)
        .unwrap()
}

fn volume_exists(name: &str) -> bool {
    docker(&["volume", "inspect", name]).status.success()
}

/// The rows a table holds, as the database's user sees them.
fn rows(engine: DbEngine, core: &Core, host: &str, db: &str, paths: &Paths) -> String {
    let c = core.database_connection(db, None).unwrap();
    let name = host::docker_name(paths, host);
    let out = sql(
        engine,
        &name,
        &c.user,
        &c.password,
        &c.database,
        "SELECT v FROM t ORDER BY id",
    );
    assert!(out.status.success(), "{}", text(&out));
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .replace('\n', ",")
}

fn insert(engine: DbEngine, core: &Core, host: &str, db: &str, paths: &Paths, q: &str) {
    let c = core.database_connection(db, None).unwrap();
    let out = sql(
        engine,
        &host::docker_name(paths, host),
        &c.user,
        &c.password,
        &c.database,
        q,
    );
    assert!(out.status.success(), "{}", text(&out));
}

fn labels(core: &Core, host: &str) -> Vec<String> {
    core.db_host_backups(host)
        .unwrap()
        .into_iter()
        .filter_map(|b| b.label)
        .collect()
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn mariadb_patch_update_rollback_major_move_and_go_back() {
    if !enabled() {
        return;
    }
    let (dir, core, server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let e = DbEngine::Mariadb;

    // A host on an older patch release, with data.
    let made = core
        .block_on(core.create_db_host(None, e, None, Some("11.4.13".into())))
        .unwrap();
    assert_eq!(
        (made.id.as_str(), made.version.as_str()),
        ("mariadb", "11.4")
    );
    let db = core
        .block_on(core.create_database(Some("mariadb".into()), "kept", Some(server)))
        .unwrap();
    insert(
        e,
        &core,
        "mariadb",
        &db.id,
        &paths,
        "CREATE TABLE t (id INT PRIMARY KEY, v TEXT) ENGINE=InnoDB; INSERT INTO t VALUES (1, 'one'), (2, 'two'); \
         CREATE TABLE `back\\slash` (id INT); CREATE TABLE `new\nline\ttab` (id INT);",
    );
    let u = core.db_host_updates("mariadb").unwrap();
    assert_eq!(u.running, "11.4.13");
    assert_eq!(u.patch.as_deref(), Some("11.4.14"));
    assert_eq!(u.majors, vec!["11.8".to_string()]);

    // A check that fails: back on 11.4.13, data as it was.
    updates::fail_next_check(&paths);
    let (state, message) = update(&core, "mariadb", None);
    assert_eq!(state, UpdateState::RolledBack, "{message}");
    assert!(message.contains("back on 11.4.13"), "{message}");
    let h = host_of(&core, "mariadb");
    assert_eq!(h.state, HostState::Running, "{:?}", h.last_error);
    assert_eq!(updates::running_version(&h.host), "11.4.13");
    assert_eq!(rows(e, &core, "mariadb", &db.id, &paths), "one,two");
    assert!(labels(&core, "mariadb").contains(&"Before update to 11.4.14".to_string()));

    // The patch update itself keeps the data.
    let (state, message) = update(&core, "mariadb", None);
    assert_eq!(state, UpdateState::Done, "{message}");
    let h = host_of(&core, "mariadb");
    assert_eq!(updates::running_version(&h.host), "11.4.14");
    assert_eq!(h.host.volume, None);
    assert_eq!(rows(e, &core, "mariadb", &db.id, &paths), "one,two");
    assert_eq!(core.db_host_updates("mariadb").unwrap().patch, None);

    // A major move whose check fails leaves it on 11.4 and its own volume.
    let own_volume = host::volume_of(&paths, &h.host);
    updates::fail_next_check(&paths);
    let (state, message) = update(&core, "mariadb", Some("11.8"));
    assert_eq!(state, UpdateState::RolledBack, "{message}");
    let h = host_of(&core, "mariadb");
    assert_eq!(
        (h.host.version.as_str(), h.host.volume.clone()),
        ("11.4", None)
    );
    assert_eq!(h.host.previous, None);
    assert_eq!(rows(e, &core, "mariadb", &db.id, &paths), "one,two");
    let scope = host::scope(&paths);
    let volumes = text(&docker(&[
        "volume",
        "ls",
        "-q",
        "--filter",
        &format!("label=raptr.data={scope}"),
    ]));
    assert_eq!(volumes.trim(), own_volume, "the new volume was left behind");

    // The move: data, the user and its password all there on 11.8.
    let (state, message) = update(&core, "mariadb", Some("11.8"));
    assert_eq!(state, UpdateState::Done, "{message}");
    let h = host_of(&core, "mariadb");
    assert_eq!(h.state, HostState::Running, "{:?}", h.last_error);
    assert_eq!(h.host.version, "11.8");
    assert_eq!(updates::running_version(&h.host), "11.8.9");
    let new_volume = host::volume_of(&paths, &h.host);
    assert_ne!(new_volume, own_volume);
    assert!(volume_exists(&own_volume), "the old volume is kept");
    assert_eq!(rows(e, &core, "mariadb", &db.id, &paths), "one,two");
    let u = core.db_host_updates("mariadb").unwrap();
    assert_eq!(u.go_back.as_ref().map(|g| g.0.as_str()), Some("11.4"));
    assert!(u.majors.is_empty());
    assert!(labels(&core, "mariadb").contains(&"Before moving to 11.8.9".to_string()));

    // Written on 11.8, then Go back: 11.4's data, and the newer volume goes.
    insert(
        e,
        &core,
        "mariadb",
        &db.id,
        &paths,
        "INSERT INTO t VALUES (3, 'three');",
    );
    let said = core.block_on(core.db_host_go_back("mariadb")).unwrap();
    assert!(said.contains("back on 11.4.14"), "{said}");
    let h = host_of(&core, "mariadb");
    assert_eq!(h.state, HostState::Running, "{:?}", h.last_error);
    assert_eq!(
        (h.host.version.as_str(), h.host.volume.clone()),
        ("11.4", None)
    );
    assert_eq!(h.host.previous, None);
    assert_eq!(rows(e, &core, "mariadb", &db.id, &paths), "one,two");
    assert!(!volume_exists(&new_volume));
    assert!(labels(&core, "mariadb").contains(&"Before going back to 11.4".to_string()));
}

/// MySQL has one line (8.4 LTS): patch updates, with a rollback, and no major moves.
#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn mysql_patch_update_and_rollback() {
    if !enabled() {
        return;
    }
    let (dir, core, server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let e = DbEngine::Mysql;
    let made = core
        .block_on(core.create_db_host(None, e, None, Some("8.4.10".into())))
        .unwrap();
    assert_eq!((made.id.as_str(), made.version.as_str()), ("mysql", "8.4"));
    let db = core
        .block_on(core.create_database(Some("mysql".into()), "kept", Some(server)))
        .unwrap();
    insert(
        e,
        &core,
        "mysql",
        &db.id,
        &paths,
        "CREATE TABLE t (id INT PRIMARY KEY, v TEXT) ENGINE=InnoDB; INSERT INTO t VALUES (1, 'one'), (2, 'two');",
    );
    // Tables whose names hold a backslash, a tab and a line break still check clean.
    insert(
        e,
        &core,
        "mysql",
        &db.id,
        &paths,
        "CREATE TABLE `back\\slash` (id INT); CREATE TABLE `new\nline\ttab` (id INT);",
    );
    let u = core.db_host_updates("mysql").unwrap();
    assert_eq!(u.running, "8.4.10");
    assert_eq!(u.patch.as_deref(), Some("8.4.11"));
    assert!(u.majors.is_empty(), "{:?}", u.majors);

    // A check that fails: back on 8.4.10 (with the dump, since MySQL upgraded its
    // files), data as it was.
    updates::fail_next_check(&paths);
    let (state, message) = update(&core, "mysql", None);
    assert_eq!(state, UpdateState::RolledBack, "{message}");
    assert!(message.contains("back on 8.4.10"), "{message}");
    let h = host_of(&core, "mysql");
    assert_eq!(h.state, HostState::Running, "{:?}", h.last_error);
    assert_eq!(updates::running_version(&h.host), "8.4.10");
    assert_eq!(rows(e, &core, "mysql", &db.id, &paths), "one,two");

    // The update keeps the data, and mysqlcheck finds its tables clean.
    let (state, message) = update(&core, "mysql", None);
    assert_eq!(state, UpdateState::Done, "{message}");
    let steps = core
        .db_host_updates("mysql")
        .unwrap()
        .progress
        .unwrap()
        .steps;
    assert!(
        steps.iter().any(|s| s.ends_with("3 tables check clean")),
        "{steps:?}"
    );
    let h = host_of(&core, "mysql");
    assert_eq!(updates::running_version(&h.host), "8.4.11");
    assert_eq!(rows(e, &core, "mysql", &db.id, &paths), "one,two");
    assert_eq!(core.db_host_updates("mysql").unwrap().patch, None);
    assert!(labels(&core, "mysql").contains(&"Before update to 8.4.11".to_string()));
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn postgres_major_move_keeps_data_and_users_and_goes_back() {
    if !enabled() {
        return;
    }
    let (dir, core, server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let e = DbEngine::Postgres;

    core.block_on(core.create_db_host(None, e, None, None))
        .unwrap();
    let mut dbs = Vec::new();
    for label in ["plan", "bans"] {
        let db = core
            .block_on(core.create_database(Some("postgres".into()), label, Some(server.clone())))
            .unwrap();
        insert(
            e,
            &core,
            "postgres",
            &db.id,
            &paths,
            &format!(
                "CREATE TABLE t (id INT PRIMARY KEY, v TEXT); INSERT INTO t VALUES (1, '{label}');"
            ),
        );
        dbs.push(db);
    }
    let u = core.db_host_updates("postgres").unwrap();
    assert_eq!((u.running.as_str(), u.patch.clone()), ("17.12", None));
    assert_eq!(u.majors, vec!["18".to_string()]);

    let (state, message) = update(&core, "postgres", Some("18"));
    assert_eq!(state, UpdateState::Done, "{message}");
    let h = host_of(&core, "postgres");
    assert_eq!(h.state, HostState::Running, "{:?}", h.last_error);
    assert_eq!(updates::running_version(&h.host), "18.7");
    let name = host::docker_name(&paths, "postgres");
    for (db, label) in dbs.iter().zip(["plan", "bans"]) {
        assert_eq!(rows(e, &core, "postgres", &db.id, &paths), label);
        // Each user owns its database, and still can't reach the other.
        let c = core.database_connection(&db.id, None).unwrap();
        let other = dbs.iter().find(|d| d.id != db.id).unwrap();
        let out = sql(e, &name, &c.user, &c.password, &other.name, "SELECT 1");
        assert!(!out.status.success(), "{} reached {}", c.user, other.name);
        let out = sql(
            e,
            &name,
            &c.user,
            &c.password,
            &c.database,
            "SHOW server_version",
        );
        assert!(text(&out).starts_with("18."), "{}", text(&out));
    }

    let said = core.block_on(core.db_host_go_back("postgres")).unwrap();
    assert!(said.contains("back on 17.12"), "{said}");
    let h = host_of(&core, "postgres");
    assert_eq!(
        (h.host.version.as_str(), h.host.volume.clone()),
        ("17", None)
    );
    for (db, label) in dbs.iter().zip(["plan", "bans"]) {
        assert_eq!(rows(e, &core, "postgres", &db.id, &paths), label);
    }
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn valkey_major_move_keeps_its_keys() {
    if !enabled() {
        return;
    }
    let (dir, core, server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));

    let db = core
        .block_on(core.create_database_with(Some(DbEngine::Valkey), None, "cache", Some(server)))
        .unwrap();
    let id = db.host.clone();
    let c = core.database_connection(&db.id, None).unwrap();
    let name = host::docker_name(&paths, &id);
    let cli = |cmd: &[&str]| {
        let mut args = vec![
            "exec",
            "-e",
            "REDISCLI_AUTH=",
            name.as_str(),
            "valkey-cli",
            "--no-auth-warning",
            "--user",
            c.user.as_str(),
            "--pass",
            c.password.as_str(),
        ];
        args.extend_from_slice(cmd);
        let out = docker(&args);
        assert!(out.status.success(), "{}", text(&out));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    assert_eq!(cli(&["SET", "kept", "yes"]), "OK");

    let (state, message) = update(&core, &id, Some("9.1"));
    assert_eq!(state, UpdateState::Done, "{message}");
    let h = host_of(&core, &id);
    assert_eq!(updates::running_version(&h.host), "9.1.3");
    assert_eq!(cli(&["GET", "kept"]), "yes");
    assert!(cli(&["INFO", "server"]).contains("valkey_version:9.1"));

    core.block_on(core.db_host_go_back(&id)).unwrap();
    let h = host_of(&core, &id);
    assert_eq!(updates::running_version(&h.host), "8.1.11");
    assert_eq!(cli(&["GET", "kept"]), "yes");
}

/// A MariaDB host opened to other computers, with a read-only user: through a patch
/// update, a major move and Go back, other computers still connect through Raptr's
/// forwarder with TLS, as the database's user and as its read-only user, and the doctor
/// finds it healthy on whichever volume it has.
#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn reach_and_read_only_users_last_through_updates() {
    use raptr_core::databases::reach::{AllowEntry, ReachChange, ReachMode};
    use raptr_core::server::doctor::Status;
    use std::io::Write as _;
    use std::process::Stdio;

    if !enabled() {
        return;
    }
    let (dir, core, server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let e = DbEngine::Mariadb;
    // The "other computer": a client in the host's own container connecting to this
    // computer through the container engine, from one of its local addresses.
    const OTHER: &str = "host.docker.internal";
    const CA: &str = "/tmp/raptr-ca.pem";
    const LOCAL: [&str; 6] = [
        "127.0.0.1",
        "::1",
        "10.0.0.0/8",
        "172.16.0.0/12",
        "192.168.0.0/16",
        "fd00::/8",
    ];

    core.block_on(core.create_db_host(None, e, None, Some("11.4.13".into())))
        .unwrap();
    let db = core
        .block_on(core.create_database(Some("mariadb".into()), "kept", Some(server)))
        .unwrap();
    insert(
        e,
        &core,
        "mariadb",
        &db.id,
        &paths,
        "CREATE TABLE t (id INT PRIMARY KEY, v TEXT) ENGINE=InnoDB; INSERT INTO t VALUES (1, 'one');",
    );
    let reader = core.block_on(core.add_database_reader(&db.id)).unwrap();
    let reader_password = core.database_reader_password(&db.id).unwrap();
    let change = ReachChange {
        mode: ReachMode::Lan,
        allow: Some(
            LOCAL
                .iter()
                .map(|a| AllowEntry {
                    address: a.to_string(),
                    note: "test".into(),
                })
                .collect(),
        ),
        names: Some(vec![OTHER.into()]),
        ..ReachChange::default()
    };
    core.block_on(core.set_db_host_reach("mariadb", change))
        .unwrap();
    let owner = core.database_connection(&db.id, None).unwrap();
    let name = host::docker_name(&paths, "mariadb");

    // Both users, from "another computer", with TLS checked against the host's CA.
    let from_outside = |when: &str| {
        let view = core.block_on(core.db_host_reach("mariadb")).unwrap();
        assert!(view.listening, "{when}: {:?}", view.problem);
        assert_eq!(
            core.db_host_opened_on_purpose("mariadb"),
            Some(view.reach.port)
        );
        let users: Vec<&str> = view.connections.iter().map(|c| c.user.as_str()).collect();
        assert_eq!(users, [owner.user.as_str(), reader.user.as_str()], "{when}");
        common::name_this_computer(&name);
        let pem = core.db_host_ca("mariadb").unwrap();
        let mut child = Command::new("docker")
            .args(["exec", "-i", &name, "sh", "-c", &format!("cat > {CA}")])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(pem.as_bytes())
            .unwrap();
        assert!(child.wait().unwrap().success());
        for (user, password, q) in [
            (&owner.user, &owner.password, "SELECT v FROM t ORDER BY id"),
            (
                &reader.user,
                &reader_password,
                "SELECT v FROM t ORDER BY id",
            ),
        ] {
            let out = docker(&[
                "exec",
                "-e",
                &format!("MYSQL_PWD={password}"),
                &name,
                "mariadb",
                &format!("--host={OTHER}"),
                &format!("--port={}", view.reach.port),
                &format!("--user={user}"),
                &format!("--ssl-ca={CA}"),
                "--ssl-verify-server-cert",
                "-N",
                &owner.database,
                "-e",
                q,
            ]);
            assert!(out.status.success(), "{when}, {user}: {}", text(&out));
            assert!(
                text(&out).starts_with("one"),
                "{when}, {user}: {}",
                text(&out)
            );
        }
        // The reader still only reads.
        let out = docker(&[
            "exec",
            "-e",
            &format!("MYSQL_PWD={reader_password}"),
            &name,
            "mariadb",
            "-h127.0.0.1",
            "-P3306",
            "--skip-ssl",
            &format!("-u{}", reader.user),
            &owner.database,
            "-e",
            "INSERT INTO t VALUES (9, 'no')",
        ]);
        assert!(!out.status.success(), "{when}: the reader wrote");
        assert!(text(&out).contains("denied"), "{when}: {}", text(&out));
        // The doctor: its data on the volume it has now, its ports, its reach.
        let checks = core.block_on(core.doctor());
        // (Not the disk: this computer's may be nearly full.)
        for c in checks
            .iter()
            .filter(|c| c.title.starts_with("MariaDB: ") && c.title != "MariaDB: disk")
        {
            assert_eq!(c.status, Status::Ok, "{when}: {c:?}");
        }
        assert!(
            checks
                .iter()
                .any(|c| c.title == "MariaDB: other computers" && c.status == Status::Ok),
            "{when}: {checks:?}"
        );
    };
    from_outside("opened");

    let (state, message) = update(&core, "mariadb", None);
    assert_eq!(state, UpdateState::Done, "{message}");
    from_outside("after the patch update");

    let (state, message) = update(&core, "mariadb", Some("11.8"));
    assert_eq!(state, UpdateState::Done, "{message}");
    let h = host_of(&core, "mariadb");
    assert!(h.host.volume.is_some());
    from_outside("after the major move");

    core.block_on(core.db_host_go_back("mariadb")).unwrap();
    assert_eq!(host_of(&core, "mariadb").host.volume, None);
    from_outside("after going back");
}

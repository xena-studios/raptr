//! Limits of the databases feature lifted, in a real container engine: MariaDB's
//! `DELIMITER` and PostgreSQL's dollar quotes in the SQL editor and in imports, query
//! results a page at a time, Valkey's data safe to the second (AOF) and imported and
//! exported as `.rdb` files, and its read-only users changed without a restart. Runs only
//! with `RAPTR_DOCKER_TESTS=1`. Everything it makes is labelled with its own data
//! folder's scope and removed at the end, even on failure.

mod common;

use std::process::{Command, Output};
use std::time::{Duration, Instant};

use raptr_core::Core;
use raptr_core::databases::browse::QueryOptions;
use raptr_core::databases::{DbEngine, host, jobs};
use raptr_core::protocol::{DatabaseJob, DatabaseJobState, DbQueryOutcome};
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

fn enabled() -> bool {
    if std::env::var("RAPTR_DOCKER_TESTS").as_deref() == Ok("1") {
        return true;
    }
    panic!("Set RAPTR_DOCKER_TESTS=1 to run the database limits tests (they need Docker)");
}

fn run(
    core: &Core,
    id: &str,
    sql: &str,
    options: QueryOptions,
) -> raptr_core::Result<DbQueryOutcome> {
    core.block_on(core.query_database(id, sql, options))
}

fn write() -> QueryOptions {
    QueryOptions {
        write: true,
        ..Default::default()
    }
}

/// Every result's rows, one value each, joined by commas.
fn values(out: &DbQueryOutcome) -> Vec<String> {
    out.results
        .iter()
        .filter(|r| !r.columns.is_empty())
        .map(|r| {
            r.rows
                .iter()
                .map(|row| row[0].clone().unwrap_or_else(|| "NULL".into()))
                .collect::<Vec<_>>()
                .join(",")
        })
        .collect()
}

/// Waits for a job to end (2 minutes at most).
fn wait_job(job: u64) -> DatabaseJob {
    let start = Instant::now();
    loop {
        let found = jobs::list(None)
            .into_iter()
            .find(|j| j.job == job)
            .expect("the job is listed");
        if found.state != DatabaseJobState::Running {
            return found;
        }
        assert!(start.elapsed() < Duration::from_secs(120), "{found:?}");
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Procedures, functions and triggers with `;` in their bodies, from the editor (with
/// DELIMITER lines) and from an imported file; the client's own commands still refused.
#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn mariadb_delimiter_in_the_editor_and_imports() {
    if enabled() {
        delimiter_in_the_editor_and_imports(DbEngine::Mariadb);
    }
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn mysql_delimiter_in_the_editor_and_imports() {
    if enabled() {
        delimiter_in_the_editor_and_imports(DbEngine::Mysql);
    }
}

/// MariaDB's or MySQL's DELIMITER lines, from the editor and an import, and big results
/// a page at a time.
fn delimiter_in_the_editor_and_imports(engine: DbEngine) {
    let (dir, core) = common::setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let db = core
        .block_on(core.create_database_with(Some(engine), None, "shop", None))
        .unwrap();
    let id = db.id.as_str();
    let out = run(
        &core,
        id,
        "CREATE TABLE t (id INT PRIMARY KEY, v TEXT);\n\
         DELIMITER //\n\
         CREATE PROCEDURE add_row(IN n INT)\n\
         BEGIN\n  INSERT INTO t VALUES (n, 'a;b');\n  SELECT COUNT(*) FROM t;\nEND //\n\
         CREATE FUNCTION twice(n INT) RETURNS INT DETERMINISTIC BEGIN RETURN n * 2; END//\n\
         CREATE TRIGGER t_v BEFORE INSERT ON t FOR EACH ROW BEGIN SET NEW.v = UPPER(NEW.v); END//\n\
         DELIMITER ;\n\
         CALL add_row(1);\n\
         SELECT twice(21);",
        write(),
    )
    .unwrap();
    assert_eq!(out.statements, 6);
    assert_eq!(values(&out), ["1", "42"]);
    let out = run(&core, id, "SELECT v FROM t", Default::default()).unwrap();
    assert_eq!(values(&out), ["A;B"]);
    // Read-only, a procedure can't be called; the client's commands never run.
    assert!(run(&core, id, "CALL add_row(2)", Default::default()).is_err());
    let e = run(&core, id, "DELIMITER //\nsystem id//", write()).unwrap_err();
    let client = raptr_core::databases::engines::client(engine);
    assert!(e.to_string().contains(&format!("{client} client")), "{e}");
    let e = run(&core, id, "DELIMITER $$\nSELECT 1 \\! id$$", write()).unwrap_err();
    assert!(e.to_string().contains('\\'), "{e}");

    // An imported file with DELIMITER lines, as mariadb-dump writes routines.
    let files = tempfile::tempdir().unwrap();
    let file = files.path().join("routines.sql");
    std::fs::write(
        &file,
        "DROP PROCEDURE IF EXISTS more_rows;\n\
         DELIMITER ;;\n\
         CREATE PROCEDURE more_rows()\nBEGIN\n  INSERT INTO t VALUES (10, 'x;y');\n  INSERT INTO t VALUES (11, 'z');\nEND ;;\n\
         DELIMITER ;\n\
         CALL more_rows();\n",
    )
    .unwrap();
    let done = wait_job(core.import_database(id, &file.to_string_lossy()).unwrap());
    assert_eq!(done.state, DatabaseJobState::Done, "{done:?}");
    let out = run(&core, id, "SELECT v FROM t ORDER BY id", Default::default()).unwrap();
    assert_eq!(values(&out), ["A;B,X;Y,Z"]);
    let numbers = match engine {
        DbEngine::Mysql => {
            "WITH d (n) AS (SELECT 0 UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 \
             UNION ALL SELECT 4 UNION ALL SELECT 5 UNION ALL SELECT 6 UNION ALL SELECT 7 \
             UNION ALL SELECT 8 UNION ALL SELECT 9) SELECT 1 + a.n + 10 * b.n + 100 * c.n + \
             1000 * e.n + 10000 * f.n + 100000 * g.n AS seq FROM d a, d b, d c, d e, d f, \
             (SELECT 0 AS n UNION ALL SELECT 1) g ORDER BY seq"
        }
        _ => "SELECT seq FROM seq_1_to_200000",
    };
    big_results_come_a_page_at_a_time(&core, id, numbers);
}

/// A result far bigger than a page: read through and counted, a page kept, the next
/// pages asked for one by one.
fn big_results_come_a_page_at_a_time(core: &Core, id: &str, sql: &str) {
    use raptr_core::databases::browse::tables::QueryPage;
    let out = run(core, id, sql, Default::default()).unwrap();
    let r = &out.results[0];
    assert_eq!((r.rows.len(), r.offset, r.more), (500, 0, true));
    assert_eq!(r.total, Some(200_000));
    assert_eq!(r.rows[499][0].as_deref(), Some("500"));
    let next = run(
        core,
        id,
        sql,
        QueryOptions {
            page: Some(QueryPage {
                statement: 1,
                result: 1,
                offset: 199_000,
            }),
            max_rows: Some(5000),
            ..Default::default()
        },
    )
    .unwrap();
    let r = &next.results[0];
    assert_eq!((r.rows.len(), r.offset, r.more), (1000, 199_000, false));
    assert_eq!(r.rows[0][0].as_deref(), Some("199001"));
    assert_eq!(r.total, Some(200_000));
}

/// Dollar-quoted bodies, with `;` and other quotes inside, from the editor and an import.
#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn postgres_dollar_quotes_in_the_editor_and_imports() {
    if !enabled() {
        return;
    }
    let (dir, core) = common::setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let db = core
        .block_on(core.create_database_with(Some(DbEngine::Postgres), None, "shop", None))
        .unwrap();
    let id = db.id.as_str();
    let out = run(
        &core,
        id,
        "CREATE TABLE t (id INT PRIMARY KEY, v TEXT);\n\
         CREATE FUNCTION add_row(n INT) RETURNS INT LANGUAGE plpgsql AS $body$\n\
         BEGIN\n  INSERT INTO t VALUES (n, 'a;b $$ ''q''');\n  RETURN (SELECT COUNT(*) FROM t);\nEND\n$body$;\n\
         DO $$ BEGIN PERFORM add_row(1); END $$;\n\
         SELECT add_row(2);",
        write(),
    )
    .unwrap();
    assert_eq!(values(&out), ["2"]);
    let out = run(
        &core,
        id,
        "SELECT v FROM t WHERE id = 1",
        Default::default(),
    )
    .unwrap();
    assert_eq!(values(&out), ["a;b $$ 'q'"]);

    let files = tempfile::tempdir().unwrap();
    let file = files.path().join("fn.sql");
    std::fs::write(
        &file,
        "CREATE FUNCTION three() RETURNS INT LANGUAGE sql AS $f$ SELECT 3; $f$;\n\
         INSERT INTO t VALUES (three(), 'x;y');\n",
    )
    .unwrap();
    let done = wait_job(core.import_database(id, &file.to_string_lossy()).unwrap());
    assert_eq!(done.state, DatabaseJobState::Done, "{done:?}");
    let out = run(
        &core,
        id,
        "SELECT v FROM t WHERE id = 3",
        Default::default(),
    )
    .unwrap();
    assert_eq!(values(&out), ["x;y"]);
    big_results_come_a_page_at_a_time(&core, id, "SELECT g FROM generate_series(1, 200000) g");
}

/// Valkey: every change on disk within a second (a crash right after a write keeps it),
/// a host from before that turned on keeps its data, backups still go back, `.rdb`
/// exports and imports (a broken file changes nothing), and read-only users added and
/// removed while it keeps running.
#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn valkey_append_only_files_and_import_export() {
    use raptr_core::databases::api::HostAction;
    if !enabled() {
        return;
    }
    let (dir, core) = common::setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let db = core
        .block_on(core.create_database_with(Some(DbEngine::Valkey), None, "cache", None))
        .unwrap();
    let id = db.id.as_str();
    let name = host::docker_name(&paths, &db.host);
    let get = |key: &str| {
        core.block_on(core.database_key(id, key, None, None, false))
            .ok()
            .and_then(|v| v.text)
    };
    let set = |key: &str, value: &str| {
        core.block_on(core.set_database_key(id, key, value, None))
            .unwrap();
    };
    set("a", "1");
    let ls = |path: &str| text(&docker(&["exec", &name, "ls", path]));
    assert!(ls("/data/appendonlydir").contains("appendonly.aof.manifest"));

    // Killed a moment after a write: the write is there after the next start.
    set("b", "2");
    std::thread::sleep(Duration::from_millis(1500));
    assert!(docker(&["kill", &name]).status.success());
    core.block_on(core.db_host_power(&db.host, HostAction::Start))
        .unwrap();
    assert_eq!(get("b").as_deref(), Some("2"));

    // A host from before: no append-only file, only its snapshot. It keeps its data.
    core.block_on(core.db_host_power(&db.host, HostAction::Stop))
        .unwrap();
    let volume = text(&docker(&[
        "inspect",
        "-f",
        "{{range .Mounts}}{{.Name}}{{end}}",
        &name,
    ]));
    let image = text(&docker(&["inspect", "-f", "{{.Config.Image}}", &name]));
    let wiped = docker(&[
        "run",
        "--rm",
        "-v",
        &format!("{volume}:/data"),
        "--entrypoint",
        "rm",
        &image,
        "-rf",
        "/data/appendonlydir",
    ]);
    assert!(wiped.status.success(), "{}", text(&wiped));
    core.block_on(core.db_host_power(&db.host, HostAction::Start))
        .unwrap();
    assert_eq!(get("a").as_deref(), Some("1"));
    assert_eq!(get("b").as_deref(), Some("2"));
    assert!(ls("/data/appendonlydir").contains("appendonly.aof.manifest"));

    // A backup still goes back over what's there.
    let backup = core.block_on(core.backup_db_host(&db.host)).unwrap();
    set("a", "changed");
    core.block_on(core.restore_db_host(&db.host, &backup.name))
        .unwrap();
    assert_eq!(get("a").as_deref(), Some("1"));
    // And stays after another start (it's in the append-only file now).
    core.block_on(core.db_host_power(&db.host, HostAction::Restart))
        .unwrap();
    assert_eq!(get("a").as_deref(), Some("1"));

    // Exported as a snapshot, then imported over later changes.
    let files = tempfile::tempdir().unwrap();
    let exported = wait_job(
        core.export_database(id, &files.path().to_string_lossy())
            .unwrap(),
    );
    assert_eq!(exported.state, DatabaseJobState::Done, "{exported:?}");
    assert!(exported.file.ends_with(".rdb"), "{}", exported.file);
    let bytes = std::fs::read(&exported.file).unwrap();
    assert!(bytes.starts_with(b"REDIS") || bytes.starts_with(b"VALKEY"));
    set("c", "3");
    core.block_on(core.delete_database_key(id, "a")).unwrap();
    let imported = wait_job(core.import_database(id, &exported.file).unwrap());
    assert_eq!(imported.state, DatabaseJobState::Done, "{imported:?}");
    assert_eq!(get("a").as_deref(), Some("1"));
    assert_eq!(get("c"), None);
    assert!(
        core.db_host_backups(&db.host)
            .unwrap()
            .iter()
            .any(|b| b.label.as_deref() == Some("Before importing into cache"))
    );
    // A file that only starts like one: Valkey's check refuses it, nothing changes.
    let broken = files.path().join("broken.rdb");
    std::fs::write(&broken, b"REDIS0011\xfa\x09garbage-not-a-snapshot").unwrap();
    set("d", "4");
    let failed = wait_job(core.import_database(id, &broken.to_string_lossy()).unwrap());
    assert_eq!(failed.state, DatabaseJobState::Failed, "{failed:?}");
    assert!(failed.error.unwrap_or_default().contains("can't load"));
    assert_eq!(get("d").as_deref(), Some("4"));
    // Not a snapshot at all: refused before it starts.
    let sql = files.path().join("dump.rdb");
    std::fs::write(&sql, "SELECT 1;").unwrap();
    assert!(core.import_database(id, &sql.to_string_lossy()).is_err());

    // A read-only user, added and removed without a restart.
    let started = || text(&docker(&["inspect", "-f", "{{.State.StartedAt}}", &name]));
    let before = started();
    let r = core.block_on(core.add_database_reader(id)).unwrap();
    let pw = core.database_reader_password(id).unwrap();
    let as_reader = |args: &[&str]| {
        let mut all = vec![
            "exec",
            "-e",
            "REDISCLI_AUTH",
            name.as_str(),
            "valkey-cli",
            "--no-auth-warning",
            "--user",
            r.user.as_str(),
        ];
        all.extend_from_slice(args);
        let out = Command::new("docker")
            .env("REDISCLI_AUTH", &pw)
            .args(&all)
            .output()
            .unwrap();
        text(&out)
    };
    assert_eq!(as_reader(&["GET", "d"]), "4");
    assert!(as_reader(&["SET", "d", "5"]).contains("NOPERM"));
    core.block_on(core.rotate_database_reader(id)).unwrap();
    core.block_on(core.remove_database_reader(id)).unwrap();
    assert!(as_reader(&["GET", "d"]).contains("WRONGPASS"));
    // So is a new password for its own user: the new one works, the old one doesn't.
    let old = core.database_connection(id, None).unwrap().password;
    core.block_on(core.rotate_database_password(id)).unwrap();
    assert_ne!(core.database_connection(id, None).unwrap().password, old);
    assert_eq!(get("d").as_deref(), Some("4"));
    assert_eq!(started(), before, "the host restarted");
    // The users file is what the next start reads: still no read-only user.
    core.block_on(core.db_host_power(&db.host, HostAction::Restart))
        .unwrap();
    assert!(as_reader(&["GET", "d"]).contains("WRONGPASS"));
    assert_eq!(get("d").as_deref(), Some("4"));
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout).trim(),
        String::from_utf8_lossy(&out.stderr).trim()
    )
}

/// Edits a data folder's saved database state (Raptr closed).
fn edit_state(paths: &Paths, f: impl FnOnce(&mut serde_json::Value)) {
    let file = paths.root().join("databases/state.json");
    let mut state: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    f(&mut state);
    std::fs::write(&file, serde_json::to_vec_pretty(&state).unwrap()).unwrap();
}

/// A patch update Raptr closed during is picked up before the host runs again: finished
/// with its check when it was on the new image, and its going back done again (with the
/// backup from before put back) when it was going back. Never the new image unchecked.
#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn a_patch_update_cut_short_is_finished_or_rolled_back() {
    if enabled() {
        patch_cut_short(DbEngine::Mariadb, "11.4.13", "11.4.14");
    }
}

/// The same for MySQL, whose check after the update is `CHECK TABLE`.
#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn a_mysql_patch_update_cut_short_is_finished_or_rolled_back() {
    if enabled() {
        patch_cut_short(DbEngine::Mysql, "8.4.10", "8.4.11");
    }
}

#[allow(clippy::too_many_lines)]
fn patch_cut_short(engine: DbEngine, from: &str, to: &str) {
    use raptr_core::databases::api::HostAction;
    use raptr_core::databases::updates::{self, UpdateState};
    let host_id = engine.id();
    let (dir, core) = common::setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    core.block_on(core.create_db_host(None, engine, None, Some(from.into())))
        .unwrap();
    let db = core
        .block_on(core.create_database_with(None, Some(host_id.into()), "kept", None))
        .unwrap();
    run(
        &core,
        &db.id,
        "CREATE TABLE t (id INT PRIMARY KEY, v TEXT); INSERT INTO t VALUES (1, 'one')",
        write(),
    )
    .unwrap();
    let old_image = core
        .db_hosts()
        .into_iter()
        .find(|h| h.host.id == host_id)
        .unwrap()
        .host
        .image;
    let new_image = raptr_core::databases::versions::find(engine, &old_image)
        .and_then(|(line, _)| line.releases.last().cloned())
        .unwrap()
        .image;
    assert_ne!(old_image, new_image);
    let backup = core.block_on(core.backup_db_host(host_id)).unwrap();
    core.block_on(core.db_host_power(host_id, HostAction::Stop))
        .unwrap();
    drop(core);

    // Closed after switching to the new image, before its check.
    let cut_short = |going_back: bool| {
        let (old, new, backup) = (old_image.clone(), new_image.clone(), backup.name.clone());
        move |state: &mut serde_json::Value| {
            state["hosts"][0]["image"] = new.clone().into();
            state["patches"] = serde_json::json!([{
                "host": host_id,
                "from": from,
                "from_image": old,
                "to": to,
                "to_image": new,
                "backup": backup,
                "going_back": going_back,
            }]);
        }
    };
    edit_state(&paths, cut_short(false));
    let core = Core::new(paths.clone()).unwrap();
    core.block_on(core.db_host_power(host_id, HostAction::Start))
        .unwrap();
    let h = core
        .db_hosts()
        .into_iter()
        .find(|h| h.host.id == host_id)
        .unwrap();
    assert_eq!(updates::running_version(&h.host), to);
    let p = core.db_host_updates(host_id).unwrap().progress.unwrap();
    assert_eq!(p.state, UpdateState::Done, "{p:?}");
    assert!(
        p.steps
            .iter()
            .any(|s| s.starts_with(&format!("Checking {to}"))),
        "{p:?}"
    );
    let out = run(&core, &db.id, "SELECT v FROM t", Default::default()).unwrap();
    assert_eq!(values(&out), ["one"]);
    run(&core, &db.id, "INSERT INTO t VALUES (2, 'after')", write()).unwrap();
    core.block_on(core.db_host_power(host_id, HostAction::Stop))
        .unwrap();
    drop(core);
    let state = std::fs::read_to_string(paths.root().join("databases/state.json")).unwrap();
    assert!(!state.contains("\"patches\""), "{state}");

    // Closed while going back: back on the old release, with the backup from before put
    // back.
    edit_state(&paths, cut_short(true));
    let core = Core::new(paths.clone()).unwrap();
    core.block_on(core.db_host_power(host_id, HostAction::Start))
        .unwrap();
    let h = core
        .db_hosts()
        .into_iter()
        .find(|h| h.host.id == host_id)
        .unwrap();
    assert_eq!(updates::running_version(&h.host), from);
    let p = core.db_host_updates(host_id).unwrap().progress.unwrap();
    assert_eq!(p.state, UpdateState::RolledBack, "{p:?}");
    let out = run(
        &core,
        &db.id,
        "SELECT v FROM t ORDER BY id",
        Default::default(),
    )
    .unwrap();
    assert_eq!(values(&out), ["one"]);
    core.block_on(core.db_host_power(host_id, HostAction::Stop))
        .unwrap();
    drop(core);

    // Going back that fails (its checks fail even with the backup in): starts are
    // refused, but the backup it names can be restored, and then it starts.
    let failing_going_back = |paths: &Paths| {
        edit_state(paths, cut_short(true));
        let core = Core::new(paths.clone()).unwrap();
        updates::fail_next_check(paths);
        updates::fail_next_check(paths);
        let e = core
            .block_on(core.db_host_power(host_id, HostAction::Start))
            .unwrap_err();
        assert!(
            e.to_string().contains(&format!("Before update to {to}")),
            "{e}"
        );
        let p = core.db_host_updates(host_id).unwrap().progress.unwrap();
        assert_eq!(p.state, UpdateState::Failed, "{p:?}");
        core
    };
    let core = failing_going_back(&paths);
    core.block_on(core.restore_db_host(host_id, &backup.name))
        .unwrap();
    let state = std::fs::read_to_string(paths.root().join("databases/state.json")).unwrap();
    assert!(!state.contains("\"patches\""), "{state}");
    core.block_on(core.db_host_power(host_id, HostAction::Restart))
        .unwrap();
    let out = run(&core, &db.id, "SELECT v FROM t", Default::default()).unwrap();
    assert_eq!(values(&out), ["one"]);
    core.block_on(core.db_host_power(host_id, HostAction::Stop))
        .unwrap();
    drop(core);

    // Or the host deleted, its update with it.
    let core = failing_going_back(&paths);
    core.block_on(core.delete_db_host(host_id)).unwrap();
    let state = std::fs::read_to_string(paths.root().join("databases/state.json")).unwrap();
    assert!(!state.contains("\"patches\""), "{state}");
}

/// A Valkey host started before its users could reload their file restarts to remove a
/// read-only user, which needs its servers stopped: refused while one runs, the user
/// stays (for Valkey and for Raptr, password and all), and goes once it's stopped.
#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn a_valkey_reader_stays_until_its_host_can_let_it_go() {
    if !enabled() {
        return;
    }
    let (dir, core, server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let db = core
        .block_on(core.create_database_with(
            Some(DbEngine::Valkey),
            None,
            "cache",
            Some(server.clone()),
        ))
        .unwrap();
    let id = db.id.as_str();
    let name = host::docker_name(&paths, &db.host);
    let r = core.block_on(core.add_database_reader(id)).unwrap();
    let cli = |user: &str, password: &str, args: &[&str]| {
        let mut all = vec![
            "exec",
            "-e",
            "REDISCLI_AUTH",
            name.as_str(),
            "valkey-cli",
            "--no-auth-warning",
            "--user",
            user,
        ];
        all.extend_from_slice(args);
        let out = Command::new("docker")
            .env("REDISCLI_AUTH", password)
            .args(&all)
            .output()
            .unwrap();
        text(&out)
    };
    // Its users as a host from before have them: without ACL LOAD.
    let c = core.database_connection(id, None).unwrap();
    let edited = docker(&[
        "exec",
        &name,
        "sed",
        "-i",
        "s/ +acl|load//",
        "/etc/raptr-users.acl",
    ]);
    assert!(edited.status.success(), "{}", text(&edited));
    assert_eq!(cli(&c.user, &c.password, &["ACL", "LOAD"]), "OK");
    assert!(cli(&c.user, &c.password, &["ACL", "LOAD"]).contains("NOPERM"));

    let mut console = Vec::new();
    core.start(&server).unwrap();
    common::wait_for(&core, raptr_core::ServerState::Running, &mut console);
    let e = core.block_on(core.remove_database_reader(id)).unwrap_err();
    assert!(e.to_string().contains("Stop"), "{e}");
    assert!(core.database_reader(id).unwrap().is_some());
    let pw = core.database_reader_password(id).unwrap();
    assert!(!cli(&r.user, &pw, &["GET", "x"]).contains("WRONGPASS"));

    core.stop(&server).unwrap();
    common::wait_for(&core, raptr_core::ServerState::Offline, &mut console);
    core.block_on(core.remove_database_reader(id)).unwrap();
    assert!(core.database_reader(id).unwrap().is_none());
    assert!(cli(&r.user, &pw, &["GET", "x"]).contains("WRONGPASS"));
}

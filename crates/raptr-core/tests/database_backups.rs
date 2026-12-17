//! Databases in server backups, restoring one alone, import and export, in a real
//! container engine (decision 0010, stage 2). Runs only with `RAPTR_DOCKER_TESTS=1`: it
//! pulls MariaDB and starts containers. Everything it makes is labelled with its own
//! data folder's scope and removed at the end, even on failure.

mod common;

use std::io::{Read as _, Write as _};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use raptr_core::databases::api::HostAction;
use raptr_core::databases::{Connection, host, jobs};
use raptr_core::protocol::{DatabaseJob, DatabaseJobState};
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
    panic!("Set RAPTR_DOCKER_TESTS=1 to run the database host tests (they need Docker)");
}

/// Runs SQL as the database's user over TCP inside the host's container; its output.
fn sql(container: &str, c: &Connection, sql: &str) -> String {
    let out = docker(&[
        "exec",
        "-e",
        &format!("MYSQL_PWD={}", c.password),
        container,
        client_of(container),
        "-h127.0.0.1",
        "-P3306",
        &format!("-u{}", c.user),
        "-N",
        &c.database,
        "-e",
        sql,
    ]);
    assert!(
        out.status.success(),
        "{sql}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// The engine's client in a MariaDB or MySQL host's container (`raptr-db-…-mysql`).
fn client_of(container: &str) -> &'static str {
    if container.ends_with("-mysql") {
        "mysql"
    } else {
        "mariadb"
    }
}

/// The rows of `t`, as `id:v` joined by commas.
fn rows(container: &str, c: &Connection) -> String {
    sql(
        container,
        c,
        "SELECT GROUP_CONCAT(CONCAT(id, ':', v) ORDER BY id) FROM t;",
    )
}

fn tables(container: &str, c: &Connection) -> String {
    sql(
        container,
        c,
        "SELECT GROUP_CONCAT(table_name ORDER BY table_name) FROM information_schema.tables \
         WHERE table_schema = DATABASE();",
    )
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

/// Backups are named by the second.
fn next_second() {
    std::thread::sleep(Duration::from_millis(1100));
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn a_server_backup_holds_its_database_and_puts_it_back() {
    if enabled() {
        server_backups(raptr_core::databases::DbEngine::Mariadb);
    }
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn a_server_backup_holds_its_mysql_database_and_puts_it_back() {
    if enabled() {
        server_backups(raptr_core::databases::DbEngine::Mysql);
    }
}

/// A server's backup with its MariaDB or MySQL database, put back with it or alone.
#[allow(clippy::too_many_lines)]
fn server_backups(engine: raptr_core::databases::DbEngine) {
    let id = engine.id();
    let (dir, core, server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let db = core
        .block_on(core.create_database_with(Some(engine), None, "luckperms", Some(server.clone())))
        .unwrap();
    let name = host::docker_name(&paths, id);
    let c = core.database_connection(&db.id, None).unwrap();
    sql(
        &name,
        &c,
        "CREATE TABLE t (id INT PRIMARY KEY, v TEXT); INSERT INTO t VALUES (1, 'one');",
    );

    // The server's backup holds a dump of its database, and says so.
    let made = core.block_on(core.create_backup(&server)).unwrap();
    assert_eq!(made.databases.len(), 1, "{:?}", made.databases);
    let held = &made.databases[0];
    assert_eq!(
        (held.id.as_str(), held.label.as_str()),
        (db.id.as_str(), "luckperms")
    );
    assert!(held.file.is_some() && held.skipped.is_none(), "{held:?}");
    assert_eq!(core.backups(&server)[0].databases, made.databases);
    // Never among its files, and never with a password.
    let files = core.backup_entries(&server, &made.name).unwrap();
    assert!(
        files
            .iter()
            .all(|f| !f.path.starts_with(".raptr-databases"))
    );
    let manifest = std::fs::read_to_string(
        paths
            .backups(&server)
            .join("snapshots")
            .join(format!("{}.json", made.name)),
    )
    .unwrap();
    assert!(!manifest.contains(&c.password));
    // database_backups finds it, and its host's own.
    let found = core.database_backups(&db.id).unwrap();
    assert!(
        found
            .iter()
            .any(|(s, _, b)| s.as_deref() == Some(server.as_str()) && b.name == made.name)
    );
    assert!(found.iter().any(|(s, _, _)| s.is_none()));

    // Changed since: restoring the server brings its rows back.
    sql(
        &name,
        &c,
        "UPDATE t SET v = 'changed'; INSERT INTO t VALUES (2, 'two'); CREATE TABLE extra (x INT);",
    );
    next_second();
    core.block_on(core.restore_backup(&server, &made.name))
        .unwrap();
    assert_eq!(rows(&name, &c), "1:one");
    assert_eq!(tables(&name, &c), "t");
    // A safety dump of its host came first.
    assert!(
        core.db_host_backups(id)
            .unwrap()
            .iter()
            .any(|b| b.label.as_deref() == Some("Before restoring fake_luckperms"))
    );

    // Restoring the files alone leaves the database as it is.
    sql(&name, &c, "INSERT INTO t VALUES (3, 'three');");
    next_second();
    let restored = core
        .block_on(core.restore_backup_from(&server, &made.name, None, Some(Vec::new())))
        .unwrap();
    assert!(restored.is_empty());
    assert_eq!(rows(&name, &c), "1:one,3:three");

    // One database alone, from the server's backup…
    next_second();
    core.block_on(core.restore_database(&db.id, Some(server.clone()), &made.name))
        .unwrap();
    assert_eq!(rows(&name, &c), "1:one");
    // …and from its host's own backup, which holds every database in the host.
    let other = core
        .block_on(core.create_database_with(Some(engine), None, "other", None))
        .unwrap();
    let oc = core.database_connection(&other.id, None).unwrap();
    sql(
        &name,
        &oc,
        "CREATE TABLE t (id INT PRIMARY KEY, v TEXT); INSERT INTO t VALUES (7, 'seven');",
    );
    sql(&name, &c, "INSERT INTO t VALUES (4, 'four');");
    next_second();
    let host_dump = core.block_on(core.backup_db_host(id)).unwrap();
    sql(&name, &c, "DELETE FROM t;");
    sql(&name, &oc, "DELETE FROM t;");
    next_second();
    core.block_on(core.restore_database(&db.id, None, &host_dump.name))
        .unwrap();
    assert_eq!(rows(&name, &c), "1:one,4:four");
    // The other database was left alone.
    assert_eq!(rows(&name, &oc), "NULL");
    // Its user still signs in with its password.
    assert_eq!(sql(&name, &c, "SELECT 1;"), "1");

    // Not while a server using it runs.
    let mut console = Vec::new();
    core.start(&server).unwrap();
    common::wait_for(&core, raptr_core::ServerState::Running, &mut console);
    let err = core
        .block_on(core.restore_database(&db.id, Some(server.clone()), &made.name))
        .unwrap_err()
        .to_string();
    assert!(err.starts_with("Stop "), "{err}");
    let file = dir.path().join("x.sql");
    std::fs::write(&file, "SELECT 1;").unwrap();
    let err = core
        .import_database(&db.id, &file.to_string_lossy())
        .unwrap_err()
        .to_string();
    assert!(err.starts_with("Stop "), "{err}");
    // A backup while it runs still holds the database.
    let running = core.block_on(core.create_backup(&server)).unwrap();
    assert!(running.databases[0].file.is_some());
    core.stop(&server).unwrap();
    common::wait_for(&core, raptr_core::ServerState::Offline, &mut console);

    // Turned off: no databases in its backups.
    let off = raptr_core::protocol::BackupSettingsSet {
        id: server.clone(),
        keep: None,
        copy_to: None,
        copy_keep: None,
        include_databases: Some(false),
    };
    let overview = core.block_on(core.set_backup_options(off)).unwrap();
    assert!(!overview.include_databases);
    next_second();
    assert!(
        core.block_on(core.create_backup(&server))
            .unwrap()
            .databases
            .is_empty()
    );
    let on = raptr_core::protocol::BackupSettingsSet {
        id: server.clone(),
        keep: None,
        copy_to: None,
        copy_keep: None,
        include_databases: Some(true),
    };
    core.block_on(core.set_backup_options(on)).unwrap();

    // A host that can't start: the backup is still made, and says what was skipped.
    core.block_on(core.db_host_power(id, HostAction::Stop))
        .unwrap();
    docker(&["rm", "-f", &name]);
    let out = docker(&["volume", "rm", "-f", &name]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    next_second();
    let without = core.block_on(core.create_backup(&server)).unwrap();
    let skipped = without.databases[0].skipped.clone().unwrap_or_default();
    assert!(without.databases[0].file.is_none());
    assert!(
        skipped.starts_with(&format!("its host {} didn't start", engine.name())),
        "{skipped}"
    );
    assert!(!skipped.contains(&c.password));
    // Restoring it can't put back what it doesn't hold.
    let err = core
        .block_on(core.restore_database(&db.id, Some(server.clone()), &without.name))
        .unwrap_err()
        .to_string();
    assert!(err.contains("doesn't hold"), "{err}");
}

fn gz(text: &str) -> Vec<u8> {
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(text.as_bytes()).unwrap();
    enc.finish().unwrap()
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn import_and_export_as_jobs() {
    if enabled() {
        import_and_export(raptr_core::databases::DbEngine::Mariadb);
    }
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn mysql_import_and_export_as_jobs() {
    if enabled() {
        import_and_export(raptr_core::databases::DbEngine::Mysql);
    }
}

/// Import and export of a MariaDB or MySQL database, as jobs.
#[allow(clippy::too_many_lines)]
fn import_and_export(engine: raptr_core::databases::DbEngine) {
    let id = engine.id();
    let (dir, core, server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let db = core
        .block_on(core.create_database_with(Some(engine), None, "data", Some(server.clone())))
        .unwrap();
    let other = core
        .block_on(core.create_database_with(Some(engine), None, "secret", None))
        .unwrap();
    let name = host::docker_name(&paths, id);
    let c = core.database_connection(&db.id, None).unwrap();
    let oc = core.database_connection(&other.id, None).unwrap();
    sql(
        &name,
        &c,
        "CREATE TABLE t (id INT PRIMARY KEY, v TEXT); INSERT INTO t VALUES (1, 'one'), (2, 'two');",
    );
    sql(&name, &oc, "CREATE TABLE hidden (x INT);");
    let files = dir.path().join("files");
    std::fs::create_dir_all(&files).unwrap();
    let path = |n: &str| files.join(n).to_string_lossy().into_owned();

    // Export: that database alone, no users or passwords.
    let job = core
        .export_database(&db.id, &files.to_string_lossy())
        .unwrap();
    let ended = wait_job(job);
    assert_eq!(ended.state, DatabaseJobState::Done, "{ended:?}");
    assert!(
        ended.file.ends_with(".sql.gz") && ended.done > 0,
        "{ended:?}"
    );
    let mut exported = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&ended.file).unwrap())
        .read_to_string(&mut exported)
        .unwrap();
    assert!(exported.contains("CREATE TABLE `t`") && exported.contains("'two'"));
    for never in [
        "hidden",
        "CREATE USER",
        "IDENTIFIED",
        "mysql",
        "CREATE DATABASE",
        &c.password,
        &oc.password,
    ] {
        assert!(!exported.contains(never), "the export holds {never}");
    }
    assert!(
        std::fs::read_dir(&files)
            .unwrap()
            .flatten()
            .all(|f| !f.file_name().to_string_lossy().ends_with(".part"))
    );
    // Never over a file that's there.
    assert!(core.export_database(&db.id, &ended.file).is_err());

    // Import the export back after losing the table: the rows are back.
    sql(&name, &c, "DROP TABLE t;");
    let job = core.import_database(&db.id, &ended.file).unwrap();
    let done = wait_job(job);
    assert_eq!(done.state, DatabaseJobState::Done, "{done:?}");
    assert_eq!(rows(&name, &c), "1:one,2:two");
    assert_eq!(
        done.total,
        Some(std::fs::metadata(&ended.file).unwrap().len())
    );
    assert!(
        core.db_host_backups(id)
            .unwrap()
            .iter()
            .any(|b| b.label.as_deref() == Some("Before importing into fake_data"))
    );

    // A plain .sql file, and a gzipped one.
    std::fs::write(
        path("more.sql"),
        "CREATE TABLE u (id INT); INSERT INTO u VALUES (5);\n",
    )
    .unwrap();
    assert_eq!(
        wait_job(core.import_database(&db.id, &path("more.sql")).unwrap()).state,
        DatabaseJobState::Done
    );
    std::fs::write(path("more.sql.gz"), gz("INSERT INTO u VALUES (6);\n")).unwrap();
    assert_eq!(
        wait_job(core.import_database(&db.id, &path("more.sql.gz")).unwrap()).state,
        DatabaseJobState::Done
    );
    assert_eq!(
        sql(&name, &c, "SELECT GROUP_CONCAT(id ORDER BY id) FROM u;"),
        "5,6"
    );

    // A file that fails half-way: the database is as it was.
    std::fs::write(
        path("bad.sql"),
        "CREATE TABLE v (id INT); INSERT INTO t VALUES (3, 'three'); NOT SQL;\n",
    )
    .unwrap();
    let failed = wait_job(core.import_database(&db.id, &path("bad.sql")).unwrap());
    assert_eq!(failed.state, DatabaseJobState::Failed, "{failed:?}");
    let why = failed.error.unwrap_or_default();
    assert!(why.contains("as it was before"), "{why}");
    assert!(!why.contains(&c.password), "{why}");
    assert_eq!(tables(&name, &c), "t,u");
    assert_eq!(rows(&name, &c), "1:one,2:two");

    // It runs as the database's user: another database is out of its reach.
    std::fs::write(path("reach.sql"), "USE secret;\nDROP TABLE hidden;\n").unwrap();
    let refused = wait_job(core.import_database(&db.id, &path("reach.sql")).unwrap());
    assert_eq!(refused.state, DatabaseJobState::Failed, "{refused:?}");
    assert!(
        refused
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("denied"),
        "{refused:?}"
    );
    let other_tables = sql(
        &name,
        &oc,
        "SELECT GROUP_CONCAT(table_name) FROM information_schema.tables WHERE table_schema = DATABASE();",
    );
    assert_eq!(other_tables, "hidden");

    // Cancelled while it runs: the database is as it was, and nothing is left in the
    // container.
    std::fs::write(
        path("slow.sql"),
        "CREATE TABLE w (id INT); INSERT INTO t VALUES (9, 'nine'); SELECT SLEEP(60);\n",
    )
    .unwrap();
    let job = core.import_database(&db.id, &path("slow.sql")).unwrap();
    let start = Instant::now();
    while jobs::list(None)
        .iter()
        .find(|j| j.job == job)
        .is_some_and(|j| j.step != "Importing…")
    {
        assert!(start.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(100));
    }
    // Give the file a moment to reach the SLEEP.
    std::thread::sleep(Duration::from_secs(2));
    assert!(jobs::cancel(job));
    let cancelled = wait_job(job);
    assert_eq!(
        cancelled.state,
        DatabaseJobState::Cancelled,
        "{cancelled:?}"
    );
    assert!(
        start.elapsed() < Duration::from_secs(55),
        "the cancel waited"
    );
    assert_eq!(tables(&name, &c), "t,u");
    assert_eq!(rows(&name, &c), "1:one,2:two");
    let left = docker(&["exec", &name, "ls", "/etc/raptr", "/tmp"]);
    let left = String::from_utf8_lossy(&left.stdout).to_string();
    assert!(
        !left.contains("user-") && !left.contains("raptr-job"),
        "{left}"
    );

    // Wrong files are refused up front.
    assert!(core.import_database(&db.id, &path("missing.sql")).is_err());
    std::fs::write(path("x.zip"), "x").unwrap();
    assert!(core.import_database(&db.id, &path("x.zip")).is_err());
}

/// Runs SQL as a PostgreSQL database's user over TCP inside its host's container; its
/// output (rows as `a|b`, one per line).
fn psql(container: &str, c: &Connection, sql: &str) -> String {
    let out = docker(&[
        "exec",
        "-e",
        &format!("PGPASSWORD={}", c.password),
        container,
        "psql",
        "-h",
        "127.0.0.1",
        "-U",
        &c.user,
        "-d",
        &c.database,
        "-X",
        "-A",
        "-t",
        "-v",
        "ON_ERROR_STOP=1",
        "-c",
        sql,
    ]);
    assert!(
        out.status.success(),
        "{sql}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn pg_rows(container: &str, c: &Connection) -> String {
    psql(
        container,
        c,
        "SELECT COALESCE(string_agg(id || ':' || v, ',' ORDER BY id), '') FROM t;",
    )
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn postgres_in_server_backups_import_and_export() {
    if !enabled() {
        return;
    }
    use raptr_core::databases::DbEngine;
    let (dir, core, server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let db = core
        .block_on(core.create_database_with(
            Some(DbEngine::Postgres),
            None,
            "plan",
            Some(server.clone()),
        ))
        .unwrap();
    let other = core
        .block_on(core.create_database(Some("postgres".into()), "secret", None))
        .unwrap();
    let name = host::docker_name(&paths, "postgres");
    let c = core.database_connection(&db.id, None).unwrap();
    let oc = core.database_connection(&other.id, None).unwrap();
    psql(
        &name,
        &c,
        "CREATE TABLE t (id INT PRIMARY KEY, v TEXT); INSERT INTO t VALUES (1, 'one');",
    );
    psql(
        &name,
        &oc,
        "CREATE TABLE hidden (x INT); INSERT INTO hidden VALUES (9);",
    );

    // The server's backup holds the database, as a PostgreSQL dump.
    let made = core.block_on(core.create_backup(&server)).unwrap();
    assert_eq!(made.databases.len(), 1, "{:?}", made.databases);
    let held = made.databases[0].file.clone().unwrap_or_default();
    assert_eq!(held, ".raptr-databases/postgres/fake_plan.pgdump");

    // Changed since: restoring the server brings its rows back, the other database
    // stays as it is.
    psql(
        &name,
        &c,
        "UPDATE t SET v = 'changed'; INSERT INTO t VALUES (2, 'two');",
    );
    psql(&name, &oc, "INSERT INTO hidden VALUES (10);");
    next_second();
    core.block_on(core.restore_backup(&server, &made.name))
        .unwrap();
    assert_eq!(pg_rows(&name, &c), "1:one");
    assert_eq!(psql(&name, &oc, "SELECT count(*) FROM hidden;"), "2");
    // Still its user's: it can write, and owns the table.
    psql(&name, &c, "INSERT INTO t VALUES (3, 'three');");
    assert_eq!(
        psql(
            &name,
            &c,
            "SELECT tableowner FROM pg_tables WHERE tablename = 't';"
        ),
        c.user
    );

    // One database alone from its host's own backup.
    next_second();
    let host_dump = core.block_on(core.backup_db_host("postgres")).unwrap();
    psql(&name, &c, "DELETE FROM t;");
    next_second();
    core.block_on(core.restore_database(&db.id, None, &host_dump.name))
        .unwrap();
    assert_eq!(pg_rows(&name, &c), "1:one,3:three");

    // Export: that database alone, plain SQL without owners or passwords.
    let files = dir.path().join("files");
    std::fs::create_dir_all(&files).unwrap();
    let ended = wait_job(
        core.export_database(&db.id, &files.to_string_lossy())
            .unwrap(),
    );
    assert_eq!(ended.state, DatabaseJobState::Done, "{ended:?}");
    let mut exported = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&ended.file).unwrap())
        .read_to_string(&mut exported)
        .unwrap();
    assert!(exported.contains("CREATE TABLE public.t"), "{exported}");
    for never in ["hidden", "OWNER TO", "CREATE ROLE", "PASSWORD", &c.password] {
        assert!(!exported.contains(never), "the export holds {never}");
    }

    // Import it back after losing the table, as the database's user.
    psql(&name, &c, "DROP TABLE t;");
    let done = wait_job(core.import_database(&db.id, &ended.file).unwrap());
    assert_eq!(done.state, DatabaseJobState::Done, "{done:?}");
    assert_eq!(pg_rows(&name, &c), "1:one,3:three");
    // A file that fails is undone: the database is as it was.
    let bad = files.join("bad.sql");
    std::fs::write(
        &bad,
        "INSERT INTO t VALUES (8, 'eight');\nSELECT * FROM hidden;\n",
    )
    .unwrap();
    let failed = wait_job(
        core.import_database(&db.id, &bad.to_string_lossy())
            .unwrap(),
    );
    assert_eq!(failed.state, DatabaseJobState::Failed, "{failed:?}");
    assert!(
        failed
            .error
            .as_deref()
            .unwrap_or_default()
            .contains("as it was before"),
        "{failed:?}"
    );
    assert_eq!(pg_rows(&name, &c), "1:one,3:three");
    assert!(
        !files
            .join("bad.sql")
            .to_string_lossy()
            .contains(&c.password)
    );
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn valkey_in_server_backups_and_no_sql_files() {
    if !enabled() {
        return;
    }
    use raptr_core::databases::DbEngine;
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
    let name = host::docker_name(&paths, &db.host);
    let c = core.database_connection(&db.id, None).unwrap();
    let cli = |args: &[&str]| {
        let mut all = vec![
            "exec",
            "-e",
            "REDISCLI_AUTH",
            &name,
            "valkey-cli",
            "--no-auth-warning",
            "--user",
            &c.user,
        ];
        all.extend_from_slice(args);
        let out = Command::new("docker")
            .env("REDISCLI_AUTH", &c.password)
            .args(&all)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    assert_eq!(cli(&["SET", "k", "one"]), "OK");

    // The server's backup holds its data, and restoring the server brings it back.
    let made = core.block_on(core.create_backup(&server)).unwrap();
    let held = made.databases[0].file.clone().unwrap_or_default();
    assert_eq!(held, format!(".raptr-databases/{}/fake_cache.rdb", db.host));
    assert_eq!(cli(&["SET", "k", "changed"]), "OK");
    next_second();
    core.block_on(core.restore_backup(&server, &made.name))
        .unwrap();
    assert_eq!(cli(&["GET", "k"]), "one");
    // And alone.
    assert_eq!(cli(&["DEL", "k"]), "1");
    next_second();
    core.block_on(core.restore_database(&db.id, Some(server.clone()), &made.name))
        .unwrap();
    assert_eq!(cli(&["GET", "k"]), "one");

    // No SQL files for Valkey, said plainly: its files are .rdb snapshots.
    let file = dir.path().join("x.sql");
    std::fs::write(&file, "SELECT 1;").unwrap();
    let err = core
        .import_database(&db.id, &file.to_string_lossy())
        .unwrap_err()
        .to_string();
    assert!(err.contains(".rdb"), "{err}");
    let named = dir.path().join("cache.sql.gz");
    assert!(
        core.export_database(&db.id, &named.to_string_lossy())
            .is_err()
    );
}

/// Runs `cmd` in the container as root (Raptr's own files); its output.
fn as_root(container: &str, cmd: &[&str]) -> String {
    let mut args = vec!["exec", container];
    args.extend_from_slice(cmd);
    String::from_utf8_lossy(&docker(&args).stdout).to_string()
}

/// Runs `cmd` in the container as `nobody`, as imports run: whether it worked, and what
/// it said.
fn as_nobody(container: &str, cmd: &[&str]) -> (bool, String) {
    let mut args = vec!["exec", "-u", "65534:65534", container];
    args.extend_from_slice(cmd);
    let out = docker(&args);
    (
        out.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

/// A file's client commands (`\!`, `system`, `LOAD DATA LOCAL INFILE`, `\copy`) can't
/// read the admin's sign-in files, and the import gains no rights: it runs as `nobody`,
/// MariaDB's client in its sandbox, MySQL's with its own commands off, without local
/// files.
#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn an_import_cant_reach_the_admins_secrets() {
    if !enabled() {
        return;
    }
    use raptr_core::databases::DbEngine;
    let (dir, core, _server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let files = dir.path().join("files");
    std::fs::create_dir_all(&files).unwrap();
    let path = |n: &str, text: &str| {
        let p = files.join(n);
        std::fs::write(&p, text).unwrap();
        p.to_string_lossy().into_owned()
    };

    // MariaDB and MySQL.
    for engine in [DbEngine::Mariadb, DbEngine::Mysql] {
        let db = core
            .block_on(core.create_database_with(Some(engine), None, "target", None))
            .unwrap();
        let name = host::docker_name(&paths, engine.id());
        let c = core.database_connection(&db.id, None).unwrap();
        sql(&name, &c, "CREATE TABLE t (line TEXT);");
        let root_cnf = as_root(&name, &["cat", "/etc/raptr/root.cnf"]);
        let admin = root_cnf
            .lines()
            .find_map(|l| l.strip_prefix("password="))
            .expect("the admin's password")
            .to_string();
        let grants = sql(&name, &c, "SHOW GRANTS;");
        for (file, text) in [
            (
                "shell.sql",
                "\\! cat /etc/raptr/root.cnf > /tmp/leak 2>&1\n",
            ),
            (
                "system.sql",
                "system cat /etc/raptr/root.cnf > /tmp/leak 2>&1\n",
            ),
            (
                "local.sql",
                "LOAD DATA LOCAL INFILE '/etc/raptr/root.cnf' INTO TABLE t;\n",
            ),
            (
                "server.sql",
                "LOAD DATA INFILE '/etc/raptr/root.cnf' INTO TABLE t;\n",
            ),
            ("source.sql", "source /etc/raptr/root.cnf\n"),
            ("tee.sql", "tee /tmp/leak\nSELECT 1;\n"),
            // After a statement, and with \! inside one: MySQL's client reads its own
            // commands anywhere on a line.
            (
                "after.sql",
                "INSERT INTO t VALUES ('a');\nsystem touch /tmp/leak\n",
            ),
            ("inside.sql", "SELECT 1 \\! touch /tmp/leak\n;\n"),
            (
                "delimiter.sql",
                "DELIMITER //\nsystem touch /tmp/leak //\nDELIMITER ;\n",
            ),
        ] {
            let job = wait_job(core.import_database(&db.id, &path(file, text)).unwrap());
            assert_eq!(job.state, DatabaseJobState::Failed, "{file}: {job:?}");
            let error = job.error.unwrap_or_default();
            assert!(!error.contains(&admin), "{file}: {error}");
            if file != "after.sql" {
                assert_eq!(sql(&name, &c, "SELECT COUNT(*) FROM t;"), "0", "{file}");
            }
            sql(&name, &c, "DELETE FROM t;");
            assert!(
                !docker(&["exec", &name, "test", "-e", "/tmp/leak"])
                    .status
                    .success(),
                "{file} left /tmp/leak"
            );
        }
        assert_eq!(sql(&name, &c, "SHOW GRANTS;"), grants);
        // As `nobody`: no admin files, no way in as root or the engine's own user.
        let (read, said) = as_nobody(&name, &["cat", "/etc/raptr/root.cnf"]);
        assert!(!read && !said.contains(&admin), "{said}");
        for user in ["root", "mysql", "healthcheck"] {
            let (ok, said) = as_nobody(
                &name,
                &[client_of(&name), &format!("-u{user}"), "-e", "SELECT 1"],
            );
            assert!(!ok, "{user}: {said}");
        }
        // A plain file still imports.
        let fine = wait_job(
            core.import_database(&db.id, &path("fine.sql", "INSERT INTO t VALUES ('x');\n"))
                .unwrap(),
        );
        assert_eq!(fine.state, DatabaseJobState::Done, "{fine:?}");
        assert_eq!(sql(&name, &c, "SELECT COUNT(*) FROM t;"), "1");
    }

    // PostgreSQL: psql has no sandbox, so a `\!` runs, as `nobody`.
    let pg = core
        .block_on(core.create_database_with(Some(DbEngine::Postgres), None, "target", None))
        .unwrap();
    let pname = host::docker_name(&paths, "postgres");
    let pc = core.database_connection(&pg.id, None).unwrap();
    psql(&pname, &pc, "CREATE TABLE t (line TEXT);");
    let pgpass = as_root(&pname, &["cat", "/etc/raptr/pgpass"]);
    let padmin = pgpass.trim().rsplit(':').next().unwrap().to_string();
    assert!(padmin.len() >= 16, "{pgpass}");
    let shell = path(
        "shell-pg.sql",
        "\\! id -u > /tmp/who; cat /etc/raptr/pgpass > /tmp/leak 2>&1; \
         psql -w -h /var/run/postgresql -U postgres -c 'SELECT 1' > /tmp/su 2>&1\n\
         \\copy t from '/etc/raptr/pgpass'\n",
    );
    let job = wait_job(core.import_database(&pg.id, &shell).unwrap());
    assert_eq!(job.state, DatabaseJobState::Failed, "{job:?}");
    assert!(!job.error.unwrap_or_default().contains(&padmin));
    assert_eq!(as_root(&pname, &["cat", "/tmp/who"]).trim(), "65534");
    let leak = as_root(&pname, &["cat", "/tmp/leak"]);
    assert!(
        leak.contains("Permission denied") && !leak.contains(&padmin),
        "{leak}"
    );
    let su = as_root(&pname, &["cat", "/tmp/su"]);
    assert!(su.contains("password") && !su.contains("?column?"), "{su}");
    assert_eq!(psql(&pname, &pc, "SELECT count(*) FROM t;"), "0");
    for (file, text) in [
        ("copy.sql", "\\copy t from '/etc/raptr/pgpass'\n"),
        (
            "pipe.sql",
            "\\o | cat /etc/raptr/pgpass > /tmp/leak2\nSELECT 1;\n",
        ),
        ("server-pg.sql", "COPY t FROM '/etc/raptr/pgpass';\n"),
        ("role.sql", "ALTER ROLE CURRENT_USER SUPERUSER;\n"),
    ] {
        let job = wait_job(core.import_database(&pg.id, &path(file, text)).unwrap());
        let error = job.error.clone().unwrap_or_default();
        assert!(!error.contains(&padmin), "{file}: {error}");
        assert_eq!(psql(&pname, &pc, "SELECT count(*) FROM t;"), "0", "{file}");
        if file != "pipe.sql" {
            assert_eq!(job.state, DatabaseJobState::Failed, "{file}: {job:?}");
        }
    }
    let leak2 = as_root(&pname, &["cat", "/tmp/leak2"]);
    assert!(!leak2.contains(&padmin), "{leak2}");
    assert_eq!(
        psql(
            &pname,
            &pc,
            "SELECT rolsuper OR rolcreaterole OR rolcreatedb FROM pg_roles WHERE rolname = current_user;"
        ),
        "f"
    );
    let (read, said) = as_nobody(&pname, &["cat", "/etc/raptr/pgpass"]);
    assert!(!read && !said.contains(&padmin), "{said}");
    let left = as_root(&pname, &["ls", "/tmp"]);
    assert!(!left.contains("raptr-job"), "{left}");
}

/// A database restore that fails half way (here: its dump gives a table to a role that's
/// gone) says where its data from just before is, and that puts it back.
#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn a_failed_database_restore_names_the_backup_from_before() {
    if !enabled() {
        return;
    }
    use raptr_core::databases::DbEngine;
    let (dir, core, server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let db = core
        .block_on(core.create_database_with(
            Some(DbEngine::Postgres),
            None,
            "plan",
            Some(server.clone()),
        ))
        .unwrap();
    let name = host::docker_name(&paths, "postgres");
    let c = core.database_connection(&db.id, None).unwrap();
    psql(
        &name,
        &c,
        "CREATE TABLE t (id INT PRIMARY KEY, v TEXT); INSERT INTO t VALUES (1, 'one');",
    );
    let admin = |sql: &str| {
        let out = docker(&[
            "exec",
            &name,
            "psql",
            &format!(
                "host=/var/run/postgresql user=postgres dbname={} passfile=/etc/raptr/pgpass",
                c.database
            ),
            "-X",
            "-v",
            "ON_ERROR_STOP=1",
            "-c",
            sql,
        ]);
        assert!(
            out.status.success(),
            "{sql}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    admin("CREATE ROLE extra; ALTER TABLE t OWNER TO extra;");
    let made = core.block_on(core.create_backup(&server)).unwrap();
    admin(&format!(
        "ALTER TABLE t OWNER TO {}; DROP ROLE extra;",
        c.user
    ));
    psql(&name, &c, "INSERT INTO t VALUES (2, 'two');");
    next_second();
    let err = core
        .block_on(core.restore_database(&db.id, Some(server.clone()), &made.name))
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("\"Before restoring fake_plan\"") && err.contains("PostgreSQL"),
        "{err}"
    );
    let before = core
        .db_host_backups("postgres")
        .unwrap()
        .into_iter()
        .find(|b| b.label.as_deref() == Some("Before restoring fake_plan"))
        .expect("the backup from before");
    next_second();
    core.block_on(core.restore_database(&db.id, None, &before.name))
        .unwrap();
    assert_eq!(pg_rows(&name, &c), "1:one,2:two");
}

/// A database's user writes a `-- Current Database:` line into a procedure's body (dumps
/// copy bodies as they are). Putting another database back alone from the host's backup
/// never runs what follows it as the admin: each database has its own file, nothing is
/// cut apart.
#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn a_marker_planted_in_a_procedure_never_runs_as_the_admin() {
    if !enabled() {
        return;
    }
    use raptr_core::databases::DbEngine;
    let (dir, core, _server) = common::setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    for engine in [DbEngine::Mariadb, DbEngine::Mysql] {
        let plant = core
            .block_on(core.create_database_with(Some(engine), None, "plant", None))
            .unwrap();
        let victim = core
            .block_on(core.create_database_with(Some(engine), None, "victim", None))
            .unwrap();
        let name = host::docker_name(&paths, engine.id());
        let (pc, vc) = (
            core.database_connection(&plant.id, None).unwrap(),
            core.database_connection(&victim.id, None).unwrap(),
        );
        let body = format!(
            "DELIMITER //\nCREATE PROCEDURE p() BEGIN SELECT \"\n-- Current Database: `{v}`\n\
             GRANT ALL ON *.* TO '{u}'@'%' WITH GRANT OPTION;\n\"; END//\nDELIMITER ;\n",
            v = vc.database,
            u = pc.user
        );
        sql(&name, &pc, &body);
        sql(
            &name,
            &vc,
            "CREATE TABLE t (id INT PRIMARY KEY); INSERT INTO t VALUES (1);",
        );
        let grants = sql(&name, &pc, "SHOW GRANTS;");
        let made = core.block_on(core.backup_db_host(engine.id())).unwrap();
        next_second();
        sql(&name, &vc, "DELETE FROM t;");
        core.block_on(core.restore_database(&victim.id, None, &made.name))
            .unwrap();
        assert_eq!(
            sql(&name, &vc, "SELECT COUNT(*) FROM t;"),
            "1",
            "{engine:?}"
        );
        let after = sql(&name, &pc, "SHOW GRANTS;");
        assert_eq!(after, grants, "{engine:?}");
        assert!(!after.contains("ALL PRIVILEGES ON *.*"), "{after}");
        // Its own database back alone keeps the procedure as it was.
        next_second();
        core.block_on(core.restore_database(&plant.id, None, &made.name))
            .unwrap();
        let routines = sql(
            &name,
            &pc,
            "SELECT COUNT(*) FROM information_schema.ROUTINES WHERE ROUTINE_SCHEMA = DATABASE() \
             AND ROUTINE_DEFINITION LIKE '%GRANT ALL%';",
        );
        assert_eq!(routines, "1", "{engine:?}");
        assert_eq!(sql(&name, &pc, "SHOW GRANTS;"), grants, "{engine:?}");
    }
}

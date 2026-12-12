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
    eprintln!("Set RAPTR_DOCKER_TESTS=1 to run the database limits tests; skipping");
    false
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
fn mariadb_delimiter_in_the_editor_and_imports() {
    if !enabled() {
        return;
    }
    let (dir, core) = common::setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let db = core
        .block_on(core.create_database_with(Some(DbEngine::Mariadb), None, "shop", None))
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
    assert!(e.to_string().contains("mariadb client"), "{e}");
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
}

/// Dollar-quoted bodies, with `;` and other quotes inside, from the editor and an import.
#[test]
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
}

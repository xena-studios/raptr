//! The database browser and read-only users in a real container engine (decision 0010,
//! stage 3), for each engine: browsing, changing a row by its key, read-only queries
//! refusing writes, time limits, stopping a query, and read-only users that read their
//! own database only. Runs only with `RAPTR_DOCKER_TESTS=1`. Everything it makes is
//! labelled with its own data folder's scope and removed at the end, even on failure.

mod common;

use std::collections::BTreeMap;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use raptr_core::Core;
use raptr_core::databases::browse::{Page, QueryOptions};
use raptr_core::databases::{DbEngine, host};
use raptr_core::protocol::{DbFilterOp, DbKeyType, DbQueryOutcome, DbRowFilter};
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
    panic!("Set RAPTR_DOCKER_TESTS=1 to run the database browser tests (they need Docker)");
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

fn reader() -> QueryOptions {
    QueryOptions {
        as_reader: true,
        ..Default::default()
    }
}

/// The first result's rows.
fn rows(out: &DbQueryOutcome) -> Vec<Vec<Option<String>>> {
    out.results
        .iter()
        .find(|r| !r.columns.is_empty() || !r.rows.is_empty())
        .map(|r| r.rows.clone())
        .unwrap_or_default()
}

fn key(id: &str) -> BTreeMap<String, String> {
    BTreeMap::from([("id".to_string(), id.to_string())])
}

/// Tables, rows (NULL, the text NULL, tabs, line breaks, unicode, bytes), a row
/// changed, added and deleted by its key, a table without one refused, read-only
/// queries, a time limit, a query stopped, and a read-only user, for an SQL engine.
fn sql_engine(engine: DbEngine) {
    let (dir, core) = common::setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let _cleanup = Cleanup(host::scope(&paths));
    let db = core
        .block_on(core.create_database_with(Some(engine), None, "shop", None))
        .unwrap();
    let other = core
        .block_on(core.create_database_with(Some(engine), None, "other", None))
        .unwrap();
    let id = db.id.as_str();
    let (blob, hex) = match engine {
        DbEngine::Mariadb | DbEngine::Mysql => ("BLOB", "X'00ff10'"),
        _ => ("BYTEA", "'\\x00ff10'"),
    };
    run(
        &core,
        id,
        &format!(
            "CREATE TABLE players (id INT PRIMARY KEY, name TEXT, note TEXT, skin {blob});\n\
             CREATE TABLE log (msg TEXT);\n\
             INSERT INTO players VALUES (1, 'Alex', NULL, {hex}), (2, 'NULL', 'tab\there', NULL), \
             (3, 'Zoë 🐉', 'line\nbreak; \"quoted\" ''x''', NULL);\n\
             INSERT INTO log VALUES ('a');"
        ),
        write(),
    )
    .unwrap();
    run(
        &core,
        &other.id,
        "CREATE TABLE secret (v TEXT); INSERT INTO secret VALUES ('hidden');",
        write(),
    )
    .unwrap();

    // Tables and structure.
    let tables = core.block_on(core.database_tables(id, false)).unwrap();
    let names: Vec<&str> = tables.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["log", "players"], "{tables:?}");
    let s = core
        .block_on(core.database_table(id, None, "players", false))
        .unwrap();
    assert_eq!(s.primary_key, ["id"]);
    assert_eq!(s.columns.len(), 4);
    assert!(s.columns[3].binary && !s.columns[1].binary);
    assert!(!s.columns[0].nullable && s.columns[1].nullable);
    assert!(s.indexes.iter().any(|i| i.primary && i.columns == ["id"]));

    // Rows: NULL is never the text NULL; tabs, line breaks, unicode and bytes exactly.
    let page = core
        .block_on(core.database_rows(id, None, "players", Page::default(), false))
        .unwrap();
    assert_eq!(page.columns, ["id", "name", "note", "skin"]);
    assert_eq!(page.rows.len(), 3);
    assert!(!page.more);
    assert_eq!(page.rows[0][2], None);
    assert_eq!(page.rows[1][1].as_deref(), Some("NULL"));
    assert_eq!(page.rows[1][2].as_deref(), Some("tab\there"));
    assert_eq!(page.rows[2][1].as_deref(), Some("Zoë 🐉"));
    assert_eq!(
        page.rows[2][2].as_deref(),
        Some("line\nbreak; \"quoted\" 'x'")
    );
    let skin = page.rows[0][3].as_deref().unwrap().to_lowercase();
    assert!(skin == "0x00ff10" || skin == "\\x00ff10", "{skin}");
    assert!(
        page.cells
            .iter()
            .any(|c| c.row == 0 && c.column == 3 && c.binary)
    );
    // Sorted, filtered, paged.
    let page = core
        .block_on(core.database_rows(
            id,
            None,
            "players",
            Page {
                limit: Some(1),
                sort: Some("name".into()),
                descending: true,
                ..Default::default()
            },
            false,
        ))
        .unwrap();
    assert_eq!(page.rows[0][1].as_deref(), Some("Zoë 🐉"));
    assert!(page.more);
    let filtered = core
        .block_on(core.database_rows(
            id,
            None,
            "players",
            Page {
                filter: Some(DbRowFilter {
                    column: "note".into(),
                    op: DbFilterOp::IsNull,
                    value: None,
                }),
                ..Default::default()
            },
            false,
        ))
        .unwrap();
    assert_eq!(filtered.rows.len(), 1);
    let filtered = core
        .block_on(core.database_rows(
            id,
            None,
            "players",
            Page {
                filter: Some(DbRowFilter {
                    column: "note".into(),
                    op: DbFilterOp::Contains,
                    value: Some("BREAK".into()),
                }),
                ..Default::default()
            },
            false,
        ))
        .unwrap();
    assert_eq!(filtered.rows.len(), 1, "case-insensitive contains");

    // A row changed, added and deleted by its key.
    let values = BTreeMap::from([
        ("name".to_string(), Some("Steve\t'1'".to_string())),
        ("note".to_string(), None),
    ]);
    core.block_on(core.save_database_row(id, None, "players", Some(key("2")), values))
        .unwrap();
    let out = run(
        &core,
        id,
        "SELECT name, note FROM players WHERE id = 2",
        Default::default(),
    )
    .unwrap();
    assert_eq!(rows(&out), [[Some("Steve\t'1'".to_string()), None]]);
    let added = BTreeMap::from([
        ("id".to_string(), Some("4".to_string())),
        ("name".to_string(), Some("New".to_string())),
    ]);
    core.block_on(core.save_database_row(id, None, "players", None, added))
        .unwrap();
    core.block_on(core.delete_database_row(id, None, "players", key("1")))
        .unwrap();
    let out = run(
        &core,
        id,
        "SELECT id FROM players ORDER BY id",
        Default::default(),
    )
    .unwrap();
    let ids: Vec<String> = rows(&out)
        .into_iter()
        .map(|r| r[0].clone().unwrap())
        .collect();
    assert_eq!(ids, ["2", "3", "4"]);
    // A row that's gone, and a table without a primary key.
    let e = core
        .block_on(core.delete_database_row(id, None, "players", key("1")))
        .unwrap_err();
    assert!(e.to_string().contains("isn't there"), "{e}");
    let e = core
        .block_on(core.delete_database_row(
            id,
            None,
            "log",
            BTreeMap::from([("msg".to_string(), "a".to_string())]),
        ))
        .unwrap_err();
    assert!(e.to_string().contains("no primary key"), "{e}");

    // Read-only unless asked: a write is refused by the engine, and leaving the
    // read-only transaction is refused before it runs.
    let e = run(&core, id, "DELETE FROM players", Default::default()).unwrap_err();
    assert!(e.to_string().contains("read-only"), "{e}");
    let e = run(&core, id, "COMMIT; DELETE FROM players", Default::default()).unwrap_err();
    assert!(e.to_string().contains("read-only"), "{e}");
    let e = run(&core, id, "CREATE TABLE sneaky (a INT)", Default::default()).unwrap_err();
    assert!(e.to_string().contains("read-only"), "{e}");
    let out = run(
        &core,
        id,
        "SELECT COUNT(*) FROM players",
        Default::default(),
    )
    .unwrap();
    assert_eq!(rows(&out), [[Some("3".to_string())]]);
    // Several statements, each its own result; affected rows for changes.
    let out = run(
        &core,
        id,
        "UPDATE players SET note = 'x' WHERE id > 2; SELECT id FROM players WHERE id = 3",
        write(),
    )
    .unwrap();
    assert_eq!(out.statements, 2);
    assert_eq!(out.results[0].affected, Some(2));
    assert_eq!(out.results[1].rows, [[Some("3".to_string())]]);
    // Row caps.
    let out = run(
        &core,
        id,
        "SELECT id FROM players",
        QueryOptions {
            max_rows: Some(2),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(out.results[0].rows.len(), 2);
    assert!(out.results[0].more);
    // Every row was read and counted; the rest come a page at a time.
    assert_eq!(out.results[0].total, Some(3));
    let page = |offset: u64| {
        run(
            &core,
            id,
            "SELECT id FROM players ORDER BY id",
            QueryOptions {
                max_rows: Some(2),
                page: Some(raptr_core::databases::browse::tables::QueryPage {
                    statement: 1,
                    result: 1,
                    offset,
                }),
                ..Default::default()
            },
        )
        .unwrap()
    };
    let all = run(
        &core,
        id,
        "SELECT id FROM players ORDER BY id",
        Default::default(),
    )
    .unwrap();
    let next = page(2);
    assert_eq!(next.results[0].rows, all.results[0].rows[2..]);
    assert_eq!((next.results[0].offset, next.results[0].more), (2, false));
    assert_eq!(next.results[0].total, Some(3));
    // Pages are for read-only SQL only: changes would run again.
    assert!(
        run(
            &core,
            id,
            "SELECT 1",
            QueryOptions {
                write: true,
                page: Some(raptr_core::databases::browse::tables::QueryPage {
                    statement: 1,
                    result: 1,
                    offset: 0,
                }),
                ..Default::default()
            },
        )
        .is_err()
    );
    // An error says which statement.
    let e = run(
        &core,
        id,
        "SELECT 1; SELECT * FROM nope",
        Default::default(),
    )
    .unwrap_err();
    assert!(e.to_string().starts_with("Statement 2:"), "{e}");

    // A time limit.
    let sleep = match engine {
        DbEngine::Mariadb | DbEngine::Mysql => "SELECT SLEEP(20)",
        _ => "SELECT pg_sleep(20)",
    };
    let started = Instant::now();
    let e = run(
        &core,
        id,
        sleep,
        QueryOptions {
            timeout_secs: Some(1),
            ..Default::default()
        },
    );
    assert!(started.elapsed() < Duration::from_secs(10));
    match engine {
        // MariaDB's and MySQL's SLEEP end early with 1 when the statement's time is up.
        DbEngine::Mariadb | DbEngine::Mysql => {
            if let Ok(out) = &e {
                assert_eq!(rows(out), [[Some("1".to_string())]]);
            } else {
                assert!(e.unwrap_err().to_string().contains("longer than 1 seconds"));
            }
        }
        _ => assert!(e.unwrap_err().to_string().contains("longer than 1 seconds"),),
    }

    // A running query, seen and stopped.
    let long = core.query_database(
        id,
        sleep,
        QueryOptions {
            timeout_secs: Some(60),
            ..Default::default()
        },
    );
    let waiting = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let started = Instant::now();
        let out = rt.block_on(long);
        (out, started.elapsed())
    });
    let mut stopped = false;
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(250));
        let running = core.block_on(core.database_queries(id)).unwrap();
        if let Some(q) = running.iter().find(|q| {
            q.query
                .as_deref()
                .is_some_and(|t| t.contains("sleep(20)") || t.contains("SLEEP(20)"))
        }) {
            // Read-only: as the read-only user made for it.
            assert_eq!(q.user, format!("{}_ro", db.user));
            core.block_on(core.kill_database_query(id, &q.process))
                .unwrap();
            stopped = true;
            break;
        }
    }
    assert!(stopped, "the query never showed as running");
    let (_, took) = waiting.join().unwrap();
    assert!(took < Duration::from_secs(15), "{took:?}");
    // Only this database's users' connections: not another's, not a made-up one.
    assert!(
        core.block_on(core.kill_database_query(id, "999999"))
            .is_err()
    );

    client_commands_reach_nothing(&core, &paths, id, &db.host, engine);
    read_only_cant_be_escaped(&core, id, engine);
    left_clients_end(&core, &paths, id, &db.host, engine);

    // A read-only user reads its own database, and nothing else. (The one read-only
    // queries made for themselves isn't shown.)
    assert!(core.database_reader(id).unwrap().is_none());
    let r = core.block_on(core.add_database_reader(id)).unwrap();
    assert_eq!(r.user, format!("{}_ro", db.user));
    assert!(core.block_on(core.add_database_reader(id)).is_err());
    let out = run(&core, id, "SELECT name FROM players WHERE id = 3", reader()).unwrap();
    assert_eq!(out.user, r.user);
    assert_eq!(rows(&out), [[Some("Zoë 🐉".to_string())]]);
    let tables = core.block_on(core.database_tables(id, true)).unwrap();
    assert_eq!(tables.len(), 2);
    // Even allowed to write, it can't.
    let e = run(
        &core,
        id,
        "DELETE FROM players",
        QueryOptions {
            write: true,
            as_reader: true,
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(e.to_string().to_lowercase().contains("denied"), "{e}");
    // Another database is out of reach.
    let other_table = match engine {
        DbEngine::Mariadb | DbEngine::Mysql => format!("{}.secret", other.name),
        _ => "secret".into(),
    };
    let e = run(&core, id, &format!("SELECT * FROM {other_table}"), reader()).unwrap_err();
    assert!(
        e.to_string().to_lowercase().contains("denied") || e.to_string().contains("does not exist"),
        "{e}"
    );
    if engine == DbEngine::Postgres {
        // Not even signing in to it.
        let pw = core.database_reader_password(id).unwrap();
        let name = host::docker_name(&paths, &db.host);
        let out = Command::new("docker")
            .env("PGPASSWORD", &pw)
            .args([
                "exec",
                "-e",
                "PGPASSWORD",
                &name,
                "psql",
                "-h",
                "127.0.0.1",
                "-U",
                &r.user,
                "-d",
                &other.name,
                "-X",
                "-c",
                "SELECT 1",
            ])
            .output()
            .unwrap();
        assert!(!out.status.success());
        // Tables made later can be read too.
        run(
            &core,
            id,
            "CREATE TABLE later (a INT); INSERT INTO later VALUES (7)",
            write(),
        )
        .unwrap();
        let out = run(&core, id, "SELECT a FROM later", reader()).unwrap();
        assert_eq!(rows(&out), [[Some("7".to_string())]]);
    }
    // Its password never in the container's settings.
    let pw = core.database_reader_password(id).unwrap();
    let inspect =
        String::from_utf8_lossy(&docker(&["inspect", &host::docker_name(&paths, &db.host)]).stdout)
            .to_string();
    assert!(!inspect.contains(&pw));

    // A new password: it still reads.
    core.block_on(core.rotate_database_reader(id)).unwrap();
    assert_ne!(core.database_reader_password(id).unwrap(), pw);
    run(&core, id, "SELECT 1", reader()).unwrap();

    // After a restore it's there as before.
    let backup = core.block_on(core.backup_db_host(&db.host)).unwrap();
    core.block_on(core.restore_db_host(&db.host, &backup.name))
        .unwrap();
    let out = run(&core, id, "SELECT name FROM players WHERE id = 3", reader()).unwrap();
    assert_eq!(rows(&out), [[Some("Zoë 🐉".to_string())]]);
    // And after one database alone is put back.
    core.block_on(core.restore_database(id, None, &backup.name))
        .unwrap();
    run(&core, id, "SELECT name FROM players", reader()).unwrap();

    // Removed: it can't sign in any more; added again, it can.
    core.block_on(core.remove_database_reader(id)).unwrap();
    assert!(core.database_reader(id).unwrap().is_none());
    assert!(run(&core, id, "SELECT 1", reader()).is_err());
    core.block_on(core.add_database_reader(id)).unwrap();
    run(&core, id, "SELECT 1", reader()).unwrap();
    // Deleting the database takes its read-only user with it.
    core.block_on(core.delete_database(id)).unwrap();
    assert!(core.database_reader(id).is_err());
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// What a run said, its rows and its error alike.
fn said(out: &raptr_core::Result<DbQueryOutcome>) -> String {
    match out {
        Ok(o) => format!("{:?}", o.results),
        Err(e) => e.to_string(),
    }
}

/// The client's own commands (`\!`, `system`), hidden from Raptr's reading of the SQL by
/// the engine's settings or quoting (the client reads it differently), reach nothing:
/// the client runs as `nobody`, which can't read the admin's files, never as root;
/// PostgreSQL's SQL never goes through `psql`'s lexer; MariaDB's client is sandboxed,
/// MySQL's runs none of its own commands.
fn client_commands_reach_nothing(
    core: &Core,
    paths: &Paths,
    id: &str,
    host_id: &str,
    engine: DbEngine,
) {
    let container = host::docker_name(paths, host_id);
    let (file, secret_of) = match engine {
        DbEngine::Mariadb | DbEngine::Mysql => ("/etc/raptr/root.cnf", "password="),
        _ => ("/etc/raptr/pgpass", ":postgres:"),
    };
    let root = docker(&["exec", &container, "cat", file]);
    assert!(root.status.success());
    let root = String::from_utf8_lossy(&root.stdout).to_string();
    let admin = root
        .split_once(secret_of)
        .map(|(_, p)| p.lines().next().unwrap().trim().to_string())
        .unwrap();
    assert!(admin.len() >= 16, "{admin}");
    // Not even readable by the user the clients run as.
    for (tool, path) in [("ls", "/etc/raptr"), ("cat", file)] {
        let out = docker(&["exec", "-u", "65534:65534", &container, tool, path]);
        assert!(!out.status.success(), "{path}: {}", text(&out));
    }
    let payloads: Vec<String> = match engine {
        DbEngine::Mariadb | DbEngine::Mysql => vec![
            // After NO_BACKSLASH_ESCAPES the client ends the string at \' and runs \!.
            format!("SET sql_mode='NO_BACKSLASH_ESCAPES'; SELECT '\\'; \\! cat {file}\nSELECT '"),
            "SET sql_mode='NO_BACKSLASH_ESCAPES'; SELECT '\\'; \\! touch /tmp/pwned\nSELECT '"
                .into(),
            "SELECT 1 /*! \\! touch /tmp/pwned */".into(),
            format!("SELECT 1 /*!\nsystem cat {file}\n*/"),
            // The client's own `system` and `source` on a line of their own, once it
            // thinks the string ended.
            "SET sql_mode='NO_BACKSLASH_ESCAPES'; SELECT '\\';\nsystem touch /tmp/pwned\nSELECT '"
                .into(),
            format!("SET sql_mode='NO_BACKSLASH_ESCAPES'; SELECT '\\';\nsource {file}\nSELECT '"),
        ],
        _ => vec![
            // psql reads a dollar-quote tag with any byte \200-\377 in it.
            format!("SELECT $€$ ' $€$ \\! cat {file} #'"),
            "SELECT $€$ ' $€$ \\! touch /tmp/pwned #'".into(),
            // psql follows standard_conforming_strings: \' no longer ends the string.
            format!(
                "SET standard_conforming_strings = off; SELECT 'x\\'; SELECT '\\! cat {file} #'"
            ),
            "SET standard_conforming_strings = off; SELECT 'x\\'; SELECT '\\! touch /tmp/pwned #'"
                .into(),
        ],
    };
    for sql in &payloads {
        for options in [write(), QueryOptions::default()] {
            let out = run(core, id, sql, options);
            let said = said(&out);
            assert!(!said.contains(&admin), "{sql}: {said}");
            assert!(!said.contains("uid="), "{sql}: {said}");
            let pwned = docker(&["exec", &container, "test", "-e", "/tmp/pwned"]);
            assert!(!pwned.status.success(), "{sql} ran a shell command: {said}");
        }
    }
}

/// Read-only queries can't change anything, even when they leave their read-only
/// transaction by SQL Raptr reads differently from the engine: they run as the
/// read-only user.
fn read_only_cant_be_escaped(core: &Core, id: &str, engine: DbEngine) {
    let count = || {
        let out = run(core, id, "SELECT COUNT(*) FROM players", write()).unwrap();
        rows(&out)[0][0].clone().unwrap()
    };
    let before = count();
    let payloads: &[&str] = match engine {
        DbEngine::Mariadb | DbEngine::Mysql => &[
            "SET sql_mode='NO_BACKSLASH_ESCAPES'; SELECT '\\'; COMMIT; SET SESSION TRANSACTION \
             READ WRITE; DELETE FROM players; SELECT '",
            "SET sql_mode='ANSI_QUOTES'; SELECT 1 AS \"\\\"; COMMIT; SET SESSION TRANSACTION \
             READ WRITE; DELETE FROM players; SELECT \"",
            "SET sql_mode='NO_BACKSLASH_ESCAPES'; SELECT '\\'; COMMIT; SET SESSION TRANSACTION \
             READ WRITE; SET PASSWORD = PASSWORD('Changed12345'); SELECT '",
        ],
        _ => &[
            "SET standard_conforming_strings = off; SELECT 'a\\''; COMMIT; BEGIN READ WRITE; \
             DELETE FROM players; COMMIT; -- '",
            "SET standard_conforming_strings = off; SELECT 'a\\''; COMMIT; SET SESSION \
             CHARACTERISTICS AS TRANSACTION READ WRITE; COMMIT; CREATE TABLE sneaky (a INT); -- '",
        ],
    };
    for sql in payloads {
        let out = run(core, id, sql, QueryOptions::default());
        assert!(out.is_err(), "{sql}: {}", said(&out));
        assert_eq!(count(), before, "{sql}");
        // It did get out of the transaction: the read-only user's rights stopped it.
        if sql.contains("DELETE") || sql.contains("CREATE") {
            assert!(said(&out).contains("denied"), "{sql}: {}", said(&out));
        }
    }
    let tables = core.block_on(core.database_tables(id, false)).unwrap();
    assert!(tables.iter().all(|t| t.name != "sneaky"));
    // Read-only queries still run (the password wasn't changed under them).
    run(core, id, "SELECT 1", QueryOptions::default()).unwrap();
}

/// A client left once the page it was asked for is there ends: its connection (and the
/// query still printing rows) and its process in the container, with nothing left in
/// the container's /tmp.
fn left_clients_end(core: &Core, paths: &Paths, id: &str, host_id: &str, engine: DbEngine) {
    let container = host::docker_name(paths, host_id);
    // 40 MB of rows over 20 seconds.
    let sql = match engine {
        DbEngine::Mariadb => {
            "SELECT REPEAT('x', 100000) AS x FROM seq_1_to_400 WHERE SLEEP(0.05) = 0; \
             SELECT SLEEP(40)"
        }
        DbEngine::Mysql => {
            "WITH RECURSIVE s (n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM s WHERE n < 400) \
             SELECT REPEAT('x', 100000) AS x FROM s WHERE SLEEP(0.05) = 0; SELECT SLEEP(40)"
        }
        _ => {
            "SELECT repeat('x', 100000) AS x FROM generate_series(1, 400) g \
             WHERE pg_sleep(0.05) IS NOT NULL; SELECT pg_sleep(40)"
        }
    };
    let started = Instant::now();
    let out = run(
        core,
        id,
        sql,
        QueryOptions {
            timeout_secs: Some(120),
            max_rows: Some(2),
            page: Some(raptr_core::databases::browse::tables::QueryPage {
                statement: 1,
                result: 1,
                offset: 3,
            }),
            ..Default::default()
        },
    );
    assert!(out.is_ok(), "{}", said(&out));
    let out = out.unwrap();
    assert_eq!(out.results.len(), 1);
    assert_eq!(out.results[0].offset, 3);
    assert_eq!(out.results[0].rows.len(), 2);
    assert!(out.results[0].more && out.results[0].total.is_none());
    assert!(
        started.elapsed() < Duration::from_secs(15),
        "{:?}",
        started.elapsed()
    );
    let mut left = String::new();
    for _ in 0..40 {
        let out = docker(&[
            "exec",
            &container,
            "sh",
            "-c",
            "ls -d /tmp/raptr-ru[n].* 2>/dev/null; for p in /proc/[0-9]*; do tr '\\0' ' ' \
             < $p/cmdline 2>/dev/null; echo; done | grep 'raptr-ru[n]'",
        ]);
        left = text(&out);
        if left.trim().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    assert!(left.trim().is_empty(), "left behind: {left}");
    // Nor is its query still running.
    let running = core.block_on(core.database_queries(id)).unwrap();
    assert!(
        !running.iter().any(|q| q.query.as_deref().is_some_and(|t| {
            let t = t.to_lowercase();
            t.contains("sleep(40)") || t.contains("sleep(0.05)")
        })),
        "{running:?}"
    );
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn mariadb_browser_and_read_only_users() {
    if enabled() {
        sql_engine(DbEngine::Mariadb);
    }
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn mysql_browser_and_read_only_users() {
    if enabled() {
        sql_engine(DbEngine::Mysql);
    }
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn postgres_browser_and_read_only_users() {
    if enabled() {
        sql_engine(DbEngine::Postgres);
    }
}

#[test]
#[ignore = "needs Docker: RAPTR_DOCKER_TESTS=1 cargo test -- --ignored"]
fn valkey_keys_and_read_only_users() {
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
    // SQL isn't for Valkey.
    assert!(run(&core, id, "SELECT 1", Default::default()).is_err());

    // Strings set (with line breaks, quotes and unicode) and read back exactly.
    let tricky = "line\nbreak \"q\" \\ é 🐉\ttab";
    core.block_on(core.set_database_key(id, "player:1", tricky, None))
        .unwrap();
    core.block_on(core.set_database_key(id, "with space\n", "x", Some(600)))
        .unwrap();
    for n in 0..30 {
        core.block_on(core.set_database_key(id, &format!("bulk:{n}"), "v", None))
            .unwrap();
    }
    let name = host::docker_name(&paths, &db.host);
    let c = core.database_connection(id, None).unwrap();
    let as_user = |user: &str, password: &str, args: &[&str]| {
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
        Command::new("docker")
            .env("REDISCLI_AUTH", password)
            .args(&all)
            .output()
            .unwrap()
    };
    let out = as_user(
        &c.user,
        &c.password,
        &["HSET", "h", "f1", "a\tb", "f2", "2"],
    );
    assert!(out.status.success());
    as_user(&c.user, &c.password, &["RPUSH", "l", "a", "b", "c"]);
    as_user(&c.user, &c.password, &["ZADD", "z", "1.5", "m", "2", "n"]);
    as_user(&c.user, &c.password, &["SADD", "s", "x"]);
    as_user(&c.user, &c.password, &["XADD", "st", "*", "k", "v"]);
    as_user(&c.user, &c.password, &["SET", "bin", "\u{1}"]);

    // Keys a page at a time, by pattern.
    let mut seen = Vec::new();
    let mut cursor = None;
    loop {
        let page = core
            .block_on(core.database_keys(
                id,
                Some("bulk:*".into()),
                cursor.clone(),
                Some(10),
                false,
            ))
            .unwrap();
        seen.extend(page.keys.iter().map(|k| k.key.clone()));
        assert!(page.keys.iter().all(|k| k.kind == DbKeyType::String));
        if page.done {
            break;
        }
        cursor = Some(page.cursor);
    }
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 30);
    let all = core
        .block_on(core.database_keys(id, None, None, Some(1000), false))
        .unwrap();
    let find = |k: &str| all.keys.iter().find(|x| x.key == k).cloned().unwrap();
    assert_eq!(find("h").kind, DbKeyType::Hash);
    assert_eq!(find("z").kind, DbKeyType::Zset);
    assert_eq!(find("st").kind, DbKeyType::Stream);
    assert!(find("with space\n").ttl_ms.is_some_and(|t| t > 500_000));
    assert_eq!(find("player:1").ttl_ms, None);

    // Values by type.
    let v = core
        .block_on(core.database_key(id, "player:1", None, None, false))
        .unwrap();
    assert_eq!(v.text.as_deref(), Some(tricky));
    assert_eq!(v.length, Some(tricky.len() as u64));
    let v = core
        .block_on(core.database_key(id, "h", None, None, false))
        .unwrap();
    assert_eq!(v.length, Some(2));
    assert!(
        v.items
            .iter()
            .any(|i| i.field.as_deref() == Some("f1") && i.value == "a\tb")
    );
    let v = core
        .block_on(core.database_key(id, "l", None, Some(2), false))
        .unwrap();
    assert_eq!(
        v.items.iter().map(|i| i.value.as_str()).collect::<Vec<_>>(),
        ["a", "b"]
    );
    let rest = core
        .block_on(core.database_key(id, "l", v.next.clone(), Some(2), false))
        .unwrap();
    assert_eq!(rest.items[0].value, "c");
    assert_eq!(rest.next, None);
    let v = core
        .block_on(core.database_key(id, "z", None, None, false))
        .unwrap();
    assert_eq!(v.items[0].value, "m");
    assert_eq!(v.items[0].score.as_deref(), Some("1.5"));
    let v = core
        .block_on(core.database_key(id, "st", None, None, false))
        .unwrap();
    assert_eq!(v.items[0].value, "k=v");
    let v = core
        .block_on(core.database_key(id, "s", None, None, false))
        .unwrap();
    assert_eq!(v.items[0].value, "x");
    // Only strings are set here.
    assert!(
        core.block_on(core.set_database_key(id, "h", "x", None))
            .is_err()
    );
    // Deleted.
    core.block_on(core.delete_database_key(id, "with space\n"))
        .unwrap();
    assert!(
        core.block_on(core.delete_database_key(id, "with space\n"))
            .is_err()
    );

    // A read-only user reads every key and changes none.
    let r = core.block_on(core.add_database_reader(id)).unwrap();
    let pw = core.database_reader_password(id).unwrap();
    let v = core
        .block_on(core.database_key(id, "player:1", None, None, true))
        .unwrap();
    assert_eq!(v.text.as_deref(), Some(tricky));
    let listed = core
        .block_on(core.database_keys(id, None, None, None, true))
        .unwrap();
    assert!(!listed.keys.is_empty());
    let out = as_user(&r.user, &pw, &["SET", "player:1", "changed"]);
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("NOPERM"),
        "{out:?}"
    );
    let out = as_user(&r.user, &pw, &["FLUSHALL"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("NOPERM"));
    let out = as_user(&r.user, &pw, &["KEYS", "*"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("NOPERM"));
    // Nor by a script, a function, a module or a setting.
    for args in [
        &["EVAL", "return redis.call('SET', 'player:1', 'x')", "0"][..],
        &["EVALSHA", "0000000000000000000000000000000000000000", "0"],
        &["SCRIPT", "LOAD", "return 1"],
        &["SCRIPT", "FLUSH"],
        &[
            "FUNCTION",
            "LOAD",
            "#!lua name=raptrtest\nserver.register_function('f', function() return 1 end)",
        ],
        &["FCALL", "f", "0"],
        &["FUNCTION", "FLUSH"],
        &["MODULE", "LOAD", "/tmp/x.so"],
        &["CONFIG", "SET", "maxmemory", "1"],
        &["CONFIG", "GET", "*"],
        &["ACL", "SETUSER", "x", "on", "+@all"],
        &["FLUSHDB"],
        &["DEBUG", "SLEEP", "0"],
    ] {
        let out = as_user(&r.user, &pw, args);
        let said = String::from_utf8_lossy(&out.stdout);
        assert!(
            said.contains("NOPERM") || said.contains("not allowed"),
            "{args:?}: {said}"
        );
    }
    let v = core
        .block_on(core.database_key(id, "player:1", None, None, false))
        .unwrap();
    assert_eq!(v.text.as_deref(), Some(tricky));
    // The database's own user still works after the restart for it.
    let out = as_user(&c.user, &c.password, &["GET", "player:1"]);
    assert!(String::from_utf8_lossy(&out.stdout).contains("line"));

    // After a restore, still there.
    let backup = core.block_on(core.backup_db_host(&db.host)).unwrap();
    core.block_on(core.restore_db_host(&db.host, &backup.name))
        .unwrap();
    core.block_on(core.database_key(id, "player:1", None, None, true))
        .unwrap();
    // New password, then removed.
    core.block_on(core.rotate_database_reader(id)).unwrap();
    core.block_on(core.database_keys(id, None, None, None, true))
        .unwrap();
    core.block_on(core.remove_database_reader(id)).unwrap();
    let out = as_user(&r.user, &pw, &["GET", "player:1"]);
    assert!(!String::from_utf8_lossy(&out.stdout).contains("line"));
}

//! Running SQL (or Valkey commands) in a host as a database's own user or its read-only
//! user, never the admin: the engine's client in the container, signed in over TCP as
//! servers are. The password is the first line on the client's stdin (a small shell
//! reads it into the client's environment), never an argument, a file or the container's
//! settings.
//!
//! The host's lock isn't held while a query runs: the host is started (under its lock)
//! only when it isn't running, and let go after as a linked server does.
//!
//! A query has a time limit, set in the engine (MariaDB's `max_statement_time`,
//! PostgreSQL's `statement_timeout`) and kept by Raptr too: past it, or past
//! [`OUTPUT_MAX`] of output, the client is left and its connection ended by the admin.
//! Read-only queries run in a read-only transaction (see `sql` for what's checked
//! before).

use std::sync::Arc;
use std::time::Duration;

use super::output::{self, RawSet};
use crate::databases::dumps::password_key;
use crate::databases::{Database, DbEngine, DbHost, HostState, engines, host, secrets};
use crate::runtime::docker;
use crate::runtime::docker::db::{self, Input, Output};
use crate::server::Inner;
use crate::{Error, Result};

/// The most output a query may print before it's stopped.
pub const OUTPUT_MAX: usize = 32 * 1024 * 1024;
/// How long Raptr waits past a query's own time limit before ending its connection.
const GRACE: Duration = Duration::from_secs(5);
/// How long the short commands Raptr runs itself (Valkey's, a list of tables) may take.
pub const SHORT: Duration = Duration::from_secs(30);

/// The key a database's read-only user's password is saved under.
pub(crate) fn reader_key(database: &str) -> String {
    format!("reader:{database}")
}

/// A database, ready to run things in as one of its users.
pub(crate) struct Target {
    pub host: DbHost,
    pub database: Database,
    pub user: String,
    pub password: String,
    pub container: String,
}

fn quiet(line: String) {
    tracing::debug!("{line}");
}

/// The database `id`, its host started if it isn't running, signed in as its user (or
/// its read-only user, `as_reader`).
pub(crate) async fn target(inner: &Arc<Inner>, id: &str, as_reader: bool) -> Result<Target> {
    let state = inner.dbs.snapshot();
    let database = state
        .database(id)
        .cloned()
        .ok_or_else(|| Error::InvalidState(format!("There's no database {id}.")))?;
    let h = host::host(inner, &database.host)?;
    let (user, key) = if as_reader {
        let reader = state.reader(id).filter(|r| !r.removed).ok_or_else(|| {
            Error::InvalidState(format!(
                "{} has no read-only user. Add one first.",
                database.name
            ))
        })?;
        (reader.user.clone(), reader_key(id))
    } else {
        (database.user.clone(), password_key(id))
    };
    let password = secrets::require(&inner.paths, &key)?;
    if inner.dbs.live(&h.id).state != HostState::Running {
        host::ensure_running(inner, &h.id, &quiet).await?;
    }
    Ok(Target {
        container: host::docker_name(&inner.paths, &h.id),
        host: h,
        database,
        user,
        password,
    })
}

/// A random word that no value holds: marks where results end, and NULL.
fn token() -> String {
    let mut bytes = [0u8; 12];
    getrandom::fill(&mut bytes).expect("the system has a random number source");
    format!("raptr{}", hex::encode(bytes))
}

/// The client in the container, signed in as `user` over TCP, reading the password as
/// the first line of its stdin.
fn client(t: &Target, read_only: bool, app_name: &str) -> Vec<String> {
    let port = engines::spec(t.host.engine).port.to_string();
    let wrap = |variable: &str, program: &str| {
        vec![
            "sh".to_string(),
            "-c".to_string(),
            format!("IFS= read -r {variable} || exit 2; export {variable}; exec {program} \"$@\""),
            "raptr".to_string(),
        ]
    };
    match t.host.engine {
        DbEngine::Mariadb => {
            let mut cmd = wrap("MYSQL_PWD", "mariadb");
            cmd.extend([
                "--no-defaults".to_string(),
                "--protocol=tcp".into(),
                "--host=127.0.0.1".into(),
                format!("--port={port}"),
                format!("--user={}", t.user),
                format!("--database={}", t.database.name),
                "--default-character-set=utf8mb4".into(),
                "--xml".into(),
                "--binary-as-hex".into(),
                // Nothing that reaches the container's files or a shell.
                "--sandbox".into(),
                "--local-infile=0".into(),
                // Each result as soon as it's there (the connection's id first).
                "--unbuffered".into(),
            ]);
            cmd
        }
        DbEngine::Postgres => {
            let mut info = format!(
                "host=127.0.0.1 port={port} user={} dbname={} application_name={} \
                 client_encoding=UTF8",
                conninfo(&t.user),
                conninfo(&t.database.name),
                conninfo(app_name)
            );
            if read_only {
                info.push_str(" options='-c default_transaction_read_only=on'");
            }
            let mut cmd = wrap("PGPASSWORD", "psql");
            cmd.extend([
                info,
                "--no-psqlrc".into(),
                "--csv".into(),
                "--quiet".into(),
                "--set=ON_ERROR_STOP=1".into(),
            ]);
            cmd
        }
        DbEngine::Valkey => {
            let mut cmd = wrap("REDISCLI_AUTH", "valkey-cli");
            cmd.extend([
                "--no-auth-warning".to_string(),
                "--user".into(),
                t.user.clone(),
                "--json".into(),
            ]);
            cmd
        }
    }
}

fn conninfo(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// Output kept up to [`OUTPUT_MAX`]; past it, the command is left.
struct Capped {
    out: Vec<u8>,
    over: bool,
}

impl std::io::Write for Capped {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.out.len() + buf.len() > OUTPUT_MAX {
            self.over = true;
            return Err(std::io::Error::other("too much output"));
        }
        self.out.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// How a run ended.
pub(crate) struct Ran {
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub ok: bool,
    /// Stopped for taking too long.
    pub timed_out: bool,
    /// Stopped for printing too much.
    pub over: bool,
}

/// Runs the client with `script` after the password, within `limit`.
async fn run_client(t: &Target, cmd: &[String], script: &str, limit: Duration) -> Result<Ran> {
    let docker = docker::connect().await?;
    let mut input = Vec::with_capacity(script.len() + t.password.len() + 1);
    input.extend_from_slice(t.password.as_bytes());
    input.push(b'\n');
    input.extend_from_slice(script.as_bytes());
    let mut capped = Capped {
        out: Vec::new(),
        over: false,
    };
    let ran = tokio::time::timeout(
        limit,
        db::exec(
            &docker,
            &t.container,
            cmd,
            Input::Bytes(&input),
            Output::Writer(&mut capped),
        ),
    )
    .await;
    let (ok, stderr, timed_out) = match ran {
        Ok(Ok(out)) => (out.ok(), out.stderr, false),
        Ok(Err(_)) if capped.over => (false, String::new(), false),
        Ok(Err(e)) => return Err(e),
        Err(_) => (false, String::new(), true),
    };
    Ok(Ran {
        stdout: capped.out,
        stderr: crate::databases::host::hidden(&stderr, &[&t.password]),
        ok,
        timed_out,
        over: capped.over,
    })
}

/// What a statement printed: its result sets and the rows it changed (or returned).
#[derive(Debug, Clone, Default)]
pub(crate) struct StatementOut {
    pub sets: Vec<RawSet>,
    pub rows: Option<i64>,
}

/// Every statement that finished, in order; with an error, why the next one failed.
pub(crate) struct SqlRun {
    pub statements: Vec<StatementOut>,
    pub error: Option<String>,
    /// Output was cut at [`OUTPUT_MAX`].
    pub cut: bool,
}

/// Runs `statements` as the target's user, read-only unless `write`, each within
/// `timeout`.
pub(crate) async fn sql(
    inner: &Inner,
    t: &Target,
    statements: &[String],
    write: bool,
    timeout: Duration,
) -> Result<SqlRun> {
    let mark = token();
    let null = token();
    let app_name = token();
    let read_only = !write;
    let secs = timeout.as_secs().max(1);
    let mut script = String::new();
    match t.host.engine {
        DbEngine::Mariadb => {
            script.push_str("SELECT CONNECTION_ID() AS raptr_connection;\n");
            script.push_str(&format!("SET SESSION max_statement_time = {secs};\n"));
            if read_only {
                script
                    .push_str("SET SESSION TRANSACTION READ ONLY;\nSTART TRANSACTION READ ONLY;\n");
            }
            for s in statements {
                script.push_str(s);
                script.push_str(&format!(
                    "\n;\nSELECT '{mark}' AS raptr_mark, ROW_COUNT() AS raptr_rows;\n"
                ));
            }
            if read_only {
                script.push_str("ROLLBACK;\n");
            }
        }
        DbEngine::Postgres => {
            script.push_str(&format!("\\pset null '{null}'\n"));
            script.push_str(&format!("SET statement_timeout = {};\n", secs * 1000));
            if read_only {
                // A first query takes the transaction's snapshot: after it, it can't be
                // made writable.
                script.push_str("BEGIN READ ONLY;\nSELECT 1 \\g /dev/null\n");
            }
            for s in statements {
                script.push_str(s);
                script.push_str(&format!("\n;\n\\echo '{mark}' :ROW_COUNT\n"));
            }
            if read_only {
                script.push_str("ROLLBACK;\n");
            }
        }
        DbEngine::Valkey => {
            return Err(Error::InvalidState(
                "Valkey has no SQL: browse its keys instead.".into(),
            ));
        }
    }
    let cmd = client(t, read_only, &app_name);
    let ran = run_client(t, &cmd, &script, timeout + GRACE).await?;
    let (statements, connection) = match t.host.engine {
        DbEngine::Mariadb => mariadb_statements(&ran.stdout, &mark),
        _ => (pg_statements(&ran.stdout, &mark, &null), None),
    };
    if ran.timed_out || ran.over {
        // The client was left: its connection ends now.
        end_connection(inner, t, connection, &app_name).await;
    }
    let error = if ran.timed_out {
        Some(timed_out(statements.len(), secs))
    } else if ran.over || ran.ok {
        None
    } else {
        Some(engine_error(
            t.host.engine,
            &ran.stderr,
            statements.len(),
            secs,
        ))
    };
    Ok(SqlRun {
        statements,
        error,
        cut: ran.over,
    })
}

fn timed_out(done: usize, secs: u64) -> String {
    format!(
        "Statement {} ran longer than {secs} seconds, so it was stopped.",
        done + 1
    )
}

/// The engine's error, without the client's line numbers, saying which statement.
fn engine_error(engine: DbEngine, stderr: &str, done: usize, secs: u64) -> String {
    let line = stderr
        .lines()
        .find(|l| l.contains("ERROR"))
        .unwrap_or(stderr)
        .trim();
    let text = match engine {
        DbEngine::Mariadb => {
            // "ERROR 1792 (25006) at line 7: Cannot execute…"
            match line.split_once(": ") {
                Some((head, rest)) if head.starts_with("ERROR") => {
                    let code = head.split(" at line").next().unwrap_or(head);
                    format!("{rest} ({})", code.trim_start_matches("ERROR ").trim())
                }
                _ => line.to_string(),
            }
        }
        _ => {
            // "psql:<stdin>:12: ERROR:  cannot execute…"
            let rest = line.rsplit_once("ERROR:").map_or(line, |(_, r)| r).trim();
            rest.to_string()
        }
    };
    if text.contains("max_statement_time") || text.contains("statement timeout") {
        return timed_out(done, secs);
    }
    let text = if text.is_empty() {
        "The database refused it.".to_string()
    } else {
        text
    };
    let read_only =
        text.contains("READ ONLY transaction") || text.contains("read-only transaction");
    format!(
        "Statement {}: {text}{}",
        done + 1,
        if read_only {
            ". The query is read-only: allow changes to run it."
        } else {
            ""
        }
    )
}

/// MariaDB's statements from its output, and the connection's id (the first result).
fn mariadb_statements(out: &[u8], mark: &str) -> (Vec<StatementOut>, Option<u64>) {
    let mut sets = output::mariadb_xml(out).into_iter();
    let connection = sets
        .next()
        .and_then(|s| s.rows.first()?.first()?.clone())
        .and_then(|b| String::from_utf8(b).ok()?.parse().ok());
    let mut statements = Vec::new();
    let mut current = StatementOut::default();
    for set in sets {
        let is_mark = set.columns.first().is_some_and(|c| c == "raptr_mark")
            && set
                .rows
                .first()
                .and_then(|r| r.first().cloned().flatten())
                .is_some_and(|v| v == mark.as_bytes());
        if is_mark {
            current.rows = set
                .rows
                .first()
                .and_then(|r| r.get(1).cloned().flatten())
                .and_then(|b| String::from_utf8(b).ok()?.parse().ok());
            statements.push(std::mem::take(&mut current));
        } else {
            current.sets.push(set);
        }
    }
    (statements, connection)
}

fn pg_statements(out: &[u8], mark: &str, null: &str) -> Vec<StatementOut> {
    let text = String::from_utf8_lossy(out);
    output::psql_sections(&text, mark, null)
        .into_iter()
        .map(|(set, count)| StatementOut {
            sets: set.into_iter().collect(),
            rows: i64::try_from(count).ok(),
        })
        .collect()
}

/// Ends a connection the client left (it took too long, or printed too much).
async fn end_connection(inner: &Inner, t: &Target, connection: Option<u64>, app_name: &str) {
    let sql = match (t.host.engine, connection) {
        (DbEngine::Mariadb, Some(id)) => format!("KILL CONNECTION {id};\n"),
        // Without its id: every connection of the user that's running (never others').
        (DbEngine::Mariadb, None) => format!(
            "SELECT CONCAT('KILL CONNECTION ', id, ';') FROM information_schema.PROCESSLIST \
             WHERE USER = {} AND COMMAND = 'Query';\n",
            engines::quote_str(&t.user)
        ),
        (DbEngine::Postgres, _) => format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE application_name = {} \
             AND usename = {};\n",
            engines::pg_str(app_name),
            engines::pg_str(&t.user)
        ),
        (DbEngine::Valkey, _) => return,
    };
    let ended = host::admin_sql(inner, &t.host, &sql, &[]).await;
    if let (DbEngine::Mariadb, None, Ok(kills)) = (t.host.engine, connection, &ended)
        && !kills.trim().is_empty()
    {
        let _ = host::admin_sql(inner, &t.host, kills, &[]).await;
    }
    if let Err(e) = ended {
        tracing::warn!("couldn't end a query that ran too long: {e}");
    }
}

/// Runs Valkey commands (one per line, arguments quoted with
/// [`output::valkey_quote`]) as the target's user; a reply per command.
pub(crate) async fn valkey(t: &Target, commands: &[String]) -> Result<Vec<output::Reply>> {
    let cmd = client(t, true, "");
    let script: String = commands.iter().map(|c| format!("{c}\n")).collect();
    let ran = run_client(t, &cmd, &script, SHORT).await?;
    if ran.timed_out {
        return Err(Error::Other(format!(
            "{} didn't answer within {} seconds.",
            t.host.name,
            SHORT.as_secs()
        )));
    }
    if ran.over {
        return Err(Error::Other("The answer was too long to show.".into()));
    }
    let replies = output::valkey_replies(&ran.stdout);
    if let Some(output::Reply::Error(e)) = replies.first()
        && (e.starts_with("WRONGPASS") || e.starts_with("NOAUTH"))
    {
        return Err(Error::Other(format!(
            "{} refused the sign-in: {e}",
            t.host.name
        )));
    }
    if replies.len() != commands.len() {
        let why = ran
            .stderr
            .lines()
            .last()
            .unwrap_or("it stopped early")
            .to_string();
        return Err(Error::Other(format!(
            "{} didn't answer every command: {why}",
            t.host.name
        )));
    }
    Ok(replies)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_errors_say_which_statement() {
        let e = engine_error(
            DbEngine::Mariadb,
            "ERROR 1792 (25006) at line 7: Cannot execute statement in a READ ONLY transaction",
            1,
            30,
        );
        assert_eq!(
            e,
            "Statement 2: Cannot execute statement in a READ ONLY transaction (1792 (25006)). \
             The query is read-only: allow changes to run it."
        );
        let e = engine_error(
            DbEngine::Postgres,
            "psql:<stdin>:9: ERROR:  relation \"nope\" does not exist\nLINE 1: SELECT * FROM nope",
            0,
            30,
        );
        assert_eq!(e, "Statement 1: relation \"nope\" does not exist");
        let e = engine_error(
            DbEngine::Postgres,
            "psql:<stdin>:9: ERROR:  canceling statement due to statement timeout",
            2,
            5,
        );
        assert_eq!(
            e,
            "Statement 3 ran longer than 5 seconds, so it was stopped."
        );
        let e = engine_error(
            DbEngine::Mariadb,
            "ERROR 1969 (70100) at line 4: Query execution was interrupted (max_statement_time exceeded)",
            0,
            5,
        );
        assert!(e.contains("longer than 5 seconds"));
    }

    #[test]
    fn statements_are_told_apart_by_their_marks() {
        let mark = "raptrabc";
        let xml = format!(
            "<resultset statement=\"x\"><row><field name=\"raptr_connection\">42</field></row></resultset>\
             <resultset statement=\"y\"><row><field name=\"a\">1</field></row></resultset>\
             <resultset statement=\"m\"><row><field name=\"raptr_mark\">{mark}</field><field name=\"raptr_rows\">-1</field></row></resultset>\
             <resultset statement=\"m\"><row><field name=\"raptr_mark\">{mark}</field><field name=\"raptr_rows\">3</field></row></resultset>\
             <resultset statement=\"z\"><row><field name=\"raptr_mark\">other</field></row></resultset>"
        );
        let (statements, connection) = mariadb_statements(xml.as_bytes(), mark);
        assert_eq!(connection, Some(42));
        assert_eq!(statements.len(), 2);
        assert_eq!(statements[0].sets.len(), 1);
        assert_eq!(statements[0].rows, Some(-1));
        assert!(statements[1].sets.is_empty());
        assert_eq!(statements[1].rows, Some(3));
    }

    #[test]
    fn clients_never_take_the_password_as_an_argument() {
        let t = Target {
            host: DbHost {
                id: "pg".into(),
                name: "PostgreSQL".into(),
                engine: DbEngine::Postgres,
                version: "17".into(),
                port: 15432,
                memory_mb: 512,
                keep_running: false,
                volume_mark: None,
                setup_mark: None,
                data_gone: false,
                created: String::new(),
            },
            database: Database {
                id: "pg/a".into(),
                host: "pg".into(),
                name: "a".into(),
                user: "a".into(),
                created: String::new(),
            },
            user: "a_ro".into(),
            password: "Secret123".into(),
            container: "c".into(),
        };
        for engine in [DbEngine::Mariadb, DbEngine::Postgres, DbEngine::Valkey] {
            let t = Target {
                host: DbHost {
                    engine,
                    ..t.host.clone()
                },
                database: t.database.clone(),
                user: t.user.clone(),
                password: t.password.clone(),
                container: t.container.clone(),
            };
            let cmd = client(&t, true, "app");
            assert!(cmd.iter().all(|a| !a.contains("Secret123")), "{cmd:?}");
            assert_eq!(cmd[0], "sh");
            assert!(cmd[2].starts_with("IFS= read -r "));
            assert!(cmd.iter().any(|a| a.contains("a_ro")));
        }
        let pg = client(&t, true, "app");
        assert!(pg[4].contains("default_transaction_read_only=on"), "{pg:?}");
        assert!(pg[4].contains("user='a_ro' dbname='a'"));
        let maria = client(
            &Target {
                host: DbHost {
                    engine: DbEngine::Mariadb,
                    ..t.host.clone()
                },
                ..t
            },
            false,
            "",
        );
        assert!(maria.contains(&"--sandbox".to_string()));
        assert!(maria.contains(&"--local-infile=0".to_string()));
        assert!(maria.contains(&"--no-defaults".to_string()));
    }
}

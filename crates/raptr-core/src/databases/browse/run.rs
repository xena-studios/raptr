//! Running SQL (or Valkey commands) in a host as a database's own user or its read-only
//! user, never the admin: the engine's client in the container, signed in over TCP as
//! servers are.
//!
//! The client never runs as root. It runs as `nobody` ([`engines::UNPRIVILEGED_USER`]),
//! which can't read the admin's sign-in files (`/etc/raptr`, root's only) nor TLS keys
//! (`/etc/raptr-tls`, the engine's user's only), in a folder of its own in `/tmp` that
//! only it can read, made for the run and removed after: its sign-in file (MariaDB's
//! option file, PostgreSQL's password file) and its pid, to end it if it's left. The
//! password reaches it as the first lines of stdin, never an argument or the container's
//! settings (Valkey's client takes it in its environment: it has no file for it). So the
//! client's own commands (`\!`, `system`), if one ever got past the checks in `sql`,
//! reach nothing.
//!
//! - **MariaDB** reads the SQL from stdin, with `--sandbox` (no commands that reach
//!   files or a shell) and `--local-infile=0`. **MySQL**'s client has no sandbox: its own
//!   commands are off instead (`--skip-commands`, `--skip-system-command`): only
//!   `delimiter` and `\C` stay, and `use` goes to the server as SQL.
//! - **PostgreSQL** gets each statement as its own `-c` argument: `psql` sends a `-c`
//!   that isn't a backslash command to the server as it is, so its own lexer (and its
//!   backslash commands, variables and `\gexec`) never sees the SQL. A statement that
//!   starts with `\` is refused. The SQL is in the client's arguments: inside the
//!   container only, holding nothing but what the person typed.
//! - **MongoDB**'s `mongosh` runs a script Raptr writes, from stdin, signing in with its
//!   first line (the password a JSON string in it). What the person typed (a filter, a
//!   document) is only ever in it as a JSON string, given to `EJSON.parse`: never as
//!   code. Its home is the run's folder.
//!
//! Read-only queries run as the database's read-only user ([`As::ReadOnly`]; one is made
//! for them when the database has none), so the engine's rights, not the checks in
//! `sql`, keep them from changing anything. They run in a read-only transaction too.
//!
//! The host's lock isn't held while a query runs: the host is started (under its lock)
//! only when it isn't running, marked busy so it isn't stopped meanwhile, and let go
//! after as a linked server does.
//!
//! A query has a time limit, set in the engine (MariaDB's `max_statement_time`, MySQL's
//! `max_execution_time` for `SELECT`s, PostgreSQL's `statement_timeout`) and kept by
//! Raptr too. Its output is read as it comes (`stream`), a page of each result kept:
//! past the time limit, once a later page it asked for is there, or for a single value
//! too long to read, the client is left, its connection ended by the admin (by the
//! connection's id, which the run prints first) and its process in the container
//! ended.

use std::sync::Arc;
use std::time::Duration;

use super::output;
pub(crate) use super::stream::StatementOut;
use super::stream::{Collector, Keep, MariadbReader, PsqlReader, Stop};
use crate::databases::dumps::password_key;
use crate::databases::{Database, DbEngine, DbHost, HostState, engines, host, secrets};
use crate::runtime::docker;
use crate::runtime::docker::db::{self, Input, Output};
use crate::server::Inner;
use crate::{Error, Result};

/// The most output Raptr's own Valkey commands may print before they're stopped.
pub const OUTPUT_MAX: usize = 32 * 1024 * 1024;
/// How long Raptr waits past a query's own time limit before ending its connection.
const GRACE: Duration = Duration::from_secs(5);
/// How long the short commands Raptr runs itself (Valkey's, a list of tables) may take.
pub const SHORT: Duration = Duration::from_secs(30);
/// PostgreSQL's statements go as arguments: at most this long each, and in all (Linux
/// takes 128 KB per argument, about 2 MB in all).
const PG_STATEMENT_MAX: usize = 100 * 1024;
/// How many rows `psql` fetches at a time.
const PG_FETCH: u32 = 100;
const PG_SQL_MAX: usize = 1024 * 1024;

/// The key a database's read-only user's password is saved under.
pub(crate) fn reader_key(database: &str) -> String {
    format!("reader:{database}")
}

/// Who a run signs in as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum As {
    /// The database's own user.
    Owner,
    /// Its read-only user, which must have been added.
    Reader,
    /// Read-only rights: its read-only user, made (not shown) when it has none. Valkey
    /// (no SQL, only Raptr's own commands): its own user.
    ReadOnly,
}

/// A database, ready to run things in as one of its users. Its host counts as busy
/// while this is held.
pub(crate) struct Target {
    pub host: DbHost,
    pub database: Database,
    pub user: String,
    pub password: String,
    pub container: String,
    pub _busy: Option<host::Busy>,
}

impl From<bool> for As {
    /// `as_reader`: the read-only user, else the database's own.
    fn from(as_reader: bool) -> As {
        if as_reader { As::Reader } else { As::Owner }
    }
}

fn quiet(line: String) {
    tracing::debug!("{line}");
}

/// The database `id`, its host started if it isn't running, signed in as `who`.
pub(crate) async fn target(inner: &Arc<Inner>, id: &str, who: As) -> Result<Target> {
    let no_database = || Error::InvalidState(format!("There's no database {id}."));
    let database = inner
        .dbs
        .snapshot()
        .database(id)
        .cloned()
        .ok_or_else(no_database)?;
    // Busy before it's started, so a stop that was due doesn't come in between.
    let busy = host::Busy::new(&inner.paths, &database.host);
    let h = host::host(inner, &database.host)?;
    let who = match (who, h.engine) {
        (As::ReadOnly, DbEngine::Valkey) => As::Owner,
        (As::ReadOnly, _) => {
            super::readers::ensure_internal(inner, id).await?;
            As::Reader
        }
        (who, _) => who,
    };
    let state = inner.dbs.snapshot();
    let (user, key) = match who {
        As::Reader => {
            let reader = state.reader(id).filter(|r| !r.removed).ok_or_else(|| {
                Error::InvalidState(format!(
                    "{} has no read-only user. Add one first.",
                    database.name
                ))
            })?;
            (reader.user.clone(), reader_key(id))
        }
        _ => (database.user.clone(), password_key(id)),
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
        _busy: Some(busy),
    })
}

/// A random word that no value holds: marks where results end, and NULL.
pub(crate) fn token() -> String {
    let mut bytes = [0u8; 12];
    getrandom::fill(&mut bytes).expect("the system has a random number source");
    format!("raptr{}", hex::encode(bytes))
}

/// A random word short enough for the mariadb client's delimiter (at most 15
/// characters).
fn short_token() -> String {
    let mut bytes = [0u8; 5];
    getrandom::fill(&mut bytes).expect("the system has a random number source");
    format!("raptr{}", hex::encode(bytes))
}

/// The run's folder in the container: made by the run (as `nobody`, so only it can read
/// it), removed after.
fn run_folder() -> String {
    format!("/tmp/raptr-run.{}", token())
}

/// The sign-in file in the run's folder.
const SIGN_IN: &str = "sign-in";

/// `program` (with its arguments) as `nobody` in a new folder `folder`, writing its pid
/// there: MariaDB, MySQL and PostgreSQL read the sign-in file from stdin's first lines (up to
/// an empty one), Valkey its password from the first line.
fn wrapped(engine: DbEngine, folder: &str, program: Vec<String>) -> Vec<String> {
    let sign_in = match engine {
        DbEngine::Valkey => {
            "IFS= read -r REDISCLI_AUTH || exit 2; export REDISCLI_AUTH".to_string()
        }
        // Signed in by the script itself; its config and history in the run's folder.
        DbEngine::Mongodb => "export HOME=\"$d\"".to_string(),
        _ => format!(
            "while IFS= read -r l && [ -n \"$l\" ]; do printf '%s\\n' \"$l\"; done > \"$d/{SIGN_IN}\""
        ),
    };
    let mut cmd = vec![
        "sh".to_string(),
        "-c".to_string(),
        format!(
            "d=$1; shift; umask 077 && mkdir \"$d\" && echo $$ > \"$d/pid\" || exit 2; \
             {sign_in}; exec \"$@\""
        ),
        "raptr".to_string(),
        folder.to_string(),
    ];
    cmd.extend(program);
    cmd
}

/// What the client reads first: its sign-in file (MariaDB, PostgreSQL) and an empty
/// line, or its password (Valkey).
fn sign_in(t: &Target) -> String {
    match t.host.engine {
        DbEngine::Valkey => format!("{}\n", t.password),
        DbEngine::Mongodb => format!(
            "db.getSiblingDB({}).auth({}, {});\n",
            engines::js_str(&t.database.name),
            engines::js_str(&t.user),
            engines::js_str(&t.password)
        ),
        engine => format!(
            "{}\n",
            engines::user_options(engine, &t.user, &t.password).trim_end()
        ),
    }
}

/// The client in the container, signed in as the target's user over TCP with the
/// sign-in file in `folder`. PostgreSQL's `commands` are its `-c` arguments.
fn client(
    t: &Target,
    read_only: bool,
    app_name: &str,
    folder: &str,
    commands: &[String],
) -> Vec<String> {
    let port = engines::spec(t.host.engine).port.to_string();
    let file = format!("{folder}/{SIGN_IN}");
    let program = match t.host.engine {
        DbEngine::Mariadb | DbEngine::Mysql => [
            vec![
                // Only this file (it must come first): nothing else the container has.
                format!("--defaults-file={file}"),
                "--protocol=tcp".into(),
                "--host=127.0.0.1".into(),
                format!("--port={port}"),
                format!("--user={}", t.user),
                format!("--database={}", t.database.name),
                "--default-character-set=utf8mb4".into(),
                "--xml".into(),
                "--binary-as-hex".into(),
            ],
            // Nothing that reaches the container's files or a shell.
            engines::sandbox_args(t.host.engine),
            vec![
                "--local-infile=0".into(),
                // Each result as soon as it's there (the connection's id first), its
                // rows as they come, never all of them held by the client.
                "--unbuffered".into(),
                "--quick".into(),
            ],
        ]
        .concat(),
        DbEngine::Postgres => {
            let mut info = format!(
                "host=127.0.0.1 port={port} user={} dbname={} application_name={} \
                 client_encoding=UTF8 passfile={}",
                conninfo(&t.user),
                conninfo(&t.database.name),
                conninfo(app_name),
                conninfo(&file),
            );
            if read_only {
                info.push_str(" options='-c default_transaction_read_only=on'");
            }
            let mut args = vec![
                info,
                "--no-psqlrc".into(),
                "--csv".into(),
                "--quiet".into(),
                "--set=ON_ERROR_STOP=1".into(),
                // Rows a hundred at a time, never all of them held by the client.
                format!("--set=FETCH_COUNT={PG_FETCH}"),
            ];
            for c in commands {
                args.push("-c".into());
                args.push(c.clone());
            }
            args
        }
        DbEngine::Valkey => vec![
            "--no-auth-warning".to_string(),
            "--user".into(),
            t.user.clone(),
            "--json".into(),
        ],
        DbEngine::Mongodb => {
            let uri = format!("mongodb://127.0.0.1:{port}/{}", t.database.name);
            engines::mongosh_command(&uri)[3..].to_vec()
        }
    };
    let name = match t.host.engine {
        DbEngine::Mariadb | DbEngine::Mysql => engines::client(t.host.engine),
        DbEngine::Postgres => "psql",
        DbEngine::Valkey => "valkey-cli",
        DbEngine::Mongodb => "mongosh",
    };
    let mut cmd = vec![name.to_string()];
    cmd.extend(program);
    wrapped(t.host.engine, folder, cmd)
}

fn conninfo(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// Where a client's output goes as it comes: a [`std::io::Write`] that can say it has
/// had enough (then the client is left) and the connection's id it read.
trait Sink: std::io::Write + Send {
    fn stop(&self) -> Option<Stop>;
    fn connection(&self) -> Option<u64> {
        None
    }
}

/// Output kept whole up to [`OUTPUT_MAX`] (Valkey's replies); past it, the command is
/// left.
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

impl Sink for Capped {
    fn stop(&self) -> Option<Stop> {
        self.over.then_some(Stop::TooMuch)
    }
}

/// An SQL client's output, read as it comes into a [`Collector`].
enum Reader {
    Mariadb(MariadbReader),
    Postgres(PsqlReader),
}

struct Streamed {
    reader: Reader,
    collector: Collector,
}

impl std::io::Write for Streamed {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match &mut self.reader {
            Reader::Mariadb(r) => r.feed(buf, &mut self.collector),
            Reader::Postgres(r) => r.feed(buf, &mut self.collector),
        }
        match self.collector.stop {
            Some(_) => Err(std::io::Error::other("enough output")),
            None => Ok(buf.len()),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Sink for Streamed {
    fn stop(&self) -> Option<Stop> {
        self.collector.stop
    }

    fn connection(&self) -> Option<u64> {
        self.collector.connection
    }
}

/// How a run ended.
pub(crate) struct Ran {
    pub stderr: String,
    pub ok: bool,
    /// Stopped for taking too long.
    pub timed_out: bool,
    /// Its output stopped being taken, and why.
    pub stop: Option<Stop>,
}

impl Ran {
    /// The client was left running.
    fn left(&self) -> bool {
        self.timed_out || self.stop.is_some()
    }
}

/// Runs the client (`cmd`, from [`client`] with `folder`) with its sign-in and then
/// `script` on stdin, within `limit`, its output into `sink`. Its folder goes after; a
/// client that was left is ended by [`clean_up`] once `end` (ending its connection, by
/// the id the sink read) is done.
async fn run_client<F, Fut>(
    t: &Target,
    cmd: &[String],
    folder: &str,
    script: &str,
    limit: Duration,
    sink: &mut dyn Sink,
    end: F,
) -> Result<Ran>
where
    F: FnOnce(Option<u64>) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let docker = docker::connect().await?;
    let mut input = sign_in(t).into_bytes();
    if !matches!(t.host.engine, DbEngine::Valkey | DbEngine::Mongodb) {
        input.push(b'\n');
    }
    input.extend_from_slice(script.as_bytes());
    let ran = tokio::time::timeout(
        limit,
        db::exec_as(
            &docker,
            &t.container,
            Some(engines::UNPRIVILEGED_USER),
            cmd,
            Input::Bytes(&input),
            Output::Writer(&mut *sink),
        ),
    )
    .await;
    let stop = sink.stop();
    let (ok, stderr, timed_out) = match ran {
        Ok(Ok(out)) => (out.ok(), out.stderr, false),
        Ok(Err(_)) if stop.is_some() => (false, String::new(), false),
        Ok(Err(e)) => {
            clean_up(&docker, &t.container, folder, true).await;
            return Err(e);
        }
        Err(_) => (false, String::new(), true),
    };
    let ran = Ran {
        stderr: crate::databases::host::hidden(&stderr, &[&t.password]),
        ok,
        timed_out,
        stop,
    };
    if ran.left() {
        end(sink.connection()).await;
    }
    clean_up(&docker, &t.container, folder, ran.left()).await;
    Ok(ran)
}

/// Removes a run's folder (as `nobody`, whose it is), first ending its client when it
/// was left (`kill`).
async fn clean_up(docker: &bollard::Docker, container: &str, folder: &str, kill: bool) {
    let cmd = vec![
        "sh".to_string(),
        "-c".to_string(),
        "if [ \"$2\" = kill ] && [ -f \"$1/pid\" ]; then kill -9 \"$(cat \"$1/pid\")\" \
         2>/dev/null; fi; rm -rf \"$1\""
            .to_string(),
        "raptr".to_string(),
        folder.to_string(),
        if kill { "kill" } else { "keep" }.to_string(),
    ];
    let done = db::exec_as(
        docker,
        container,
        Some(engines::UNPRIVILEGED_USER),
        &cmd,
        Input::None,
        Output::Keep,
    )
    .await;
    if let Err(e) = done {
        tracing::debug!("couldn't clean up after a query: {e}");
    }
}

/// Every statement that finished, in order; with an error, why the next one failed.
pub(crate) struct SqlRun {
    pub statements: Vec<StatementOut>,
    pub error: Option<String>,
    /// Output stopped before the client was done: a value too long to read, or the
    /// page asked for was there.
    pub stop: Option<Stop>,
    /// The engine refused the user's password.
    pub refused_sign_in: bool,
}

/// Runs `statements` as the target's user, read-only unless `write`, each within
/// `timeout`, keeping what `keep` says of their results. A read-only user that can't
/// sign in (its own SQL changed its password) gets its saved password and rights back,
/// and it runs again.
pub(crate) async fn sql(
    inner: &Inner,
    t: &Target,
    statements: &[String],
    write: bool,
    timeout: Duration,
    keep: Keep,
) -> Result<SqlRun> {
    let ran = sql_once(inner, t, statements, write, timeout, keep).await?;
    if ran.refused_sign_in && t.user != t.database.user {
        super::readers::restore(inner, &t.host, Some(&t.database.id)).await?;
        return sql_once(inner, t, statements, write, timeout, keep).await;
    }
    Ok(ran)
}

async fn sql_once(
    inner: &Inner,
    t: &Target,
    statements: &[String],
    write: bool,
    timeout: Duration,
    keep: Keep,
) -> Result<SqlRun> {
    let mark = token();
    let null = token();
    let app_name = token();
    let folder = run_folder();
    let read_only = !write;
    let secs = timeout.as_secs().max(1);
    let mut script = String::new();
    let mut commands = Vec::new();
    match t.host.engine {
        DbEngine::Mariadb | DbEngine::Mysql => {
            script.push_str("SELECT CONNECTION_ID() AS raptr_connection;\n");
            if t.host.engine == DbEngine::Mysql {
                let ms = secs * 1000;
                script.push_str(&format!("SET SESSION max_execution_time = {ms};\n"));
            } else {
                script.push_str(&format!("SET SESSION max_statement_time = {secs};\n"));
            }
            if read_only {
                script
                    .push_str("SET SESSION TRANSACTION READ ONLY;\nSTART TRANSACTION READ ONLY;\n");
            }
            // A statement with a `;` in it (a procedure's body) gets a delimiter of its
            // own: one none of the SQL holds.
            let delimiter = loop {
                let d = short_token();
                if statements.iter().all(|s| !s.contains(&d)) {
                    break d;
                }
            };
            for s in statements {
                script.push_str(&mariadb_statement(s, &delimiter));
                script.push_str(&format!(
                    "SELECT '{mark}' AS raptr_mark, ROW_COUNT() AS raptr_rows;\n"
                ));
            }
            if read_only {
                script.push_str("ROLLBACK;\n");
            }
        }
        DbEngine::Postgres => {
            pg_fits(statements)?;
            let marked = format!("\\echo '{mark}' :ROW_COUNT");
            commands.push(format!("\\pset null '{null}'"));
            // The backend's pid first, to end it by if it's left.
            commands.push("SELECT pg_backend_pid() AS raptr_backend".into());
            commands.push(marked.clone());
            commands.push(format!("SET statement_timeout = {}", secs * 1000));
            if read_only {
                // A first query takes the transaction's snapshot: after it, it can't be
                // made writable.
                commands.extend(
                    ["BEGIN READ ONLY", "\\o /dev/null", "SELECT 1", "\\o"].map(String::from),
                );
            }
            for s in statements {
                commands.push(s.clone());
                commands.push(marked.clone());
            }
            if read_only {
                commands.push("ROLLBACK".into());
            }
        }
        DbEngine::Valkey => {
            return Err(Error::InvalidState(
                "Valkey has no SQL: browse its keys instead.".into(),
            ));
        }
        DbEngine::Mongodb => {
            return Err(Error::InvalidState(
                "MongoDB has no SQL: look for documents with a find instead.".into(),
            ));
        }
    }
    let cmd = client(t, read_only, &app_name, &folder, &commands);
    let reader = match t.host.engine {
        DbEngine::Mariadb | DbEngine::Mysql => Reader::Mariadb(MariadbReader::new(&mark)),
        _ => Reader::Postgres(PsqlReader::new(&mark, &null)),
    };
    let mut sink = Streamed {
        reader,
        collector: Collector::new(keep),
    };
    // Left running: its connection ends now, by the id it printed first.
    let app_ref = &app_name;
    let end = move |connection: Option<u64>| async move {
        end_connection(inner, t, connection, app_ref).await;
    };
    let ran = run_client(t, &cmd, &folder, &script, timeout + GRACE, &mut sink, end).await?;
    let done = sink.collector.statements.len();
    let statements = sink
        .collector
        .into_statements(ran.stop == Some(Stop::Enough));
    let error = if ran.timed_out {
        Some(timed_out(done, secs))
    } else if ran.stop.is_some() || ran.ok {
        None
    } else {
        Some(engine_error(
            t.host.engine,
            &ran.stderr,
            done,
            secs,
            read_only,
        ))
    };
    let refused_sign_in = !ran.ok
        && (ran.stderr.contains("ERROR 1045")
            || ran.stderr.contains("password authentication failed"));
    Ok(SqlRun {
        statements,
        error,
        stop: ran.stop,
        refused_sign_in,
    })
}

/// A statement as the mariadb client reads it: ended by `;` on a line of its own, or,
/// when it holds a `;` (a procedure's, function's or trigger's body), by `delimiter`
/// for it alone, as a `DELIMITER` line sets.
fn mariadb_statement(statement: &str, delimiter: &str) -> String {
    if statement.contains(';') {
        format!("DELIMITER {delimiter}\n{statement}\n{delimiter}\nDELIMITER ;\n")
    } else {
        format!("{statement}\n;\n")
    }
}

/// PostgreSQL's statements go to `psql` as `-c` arguments: none may start with `\`
/// (it would be taken as `psql`'s own command), hold a NUL, or be too long for one.
fn pg_fits(statements: &[String]) -> Result<()> {
    let mut all = 0;
    for (n, s) in statements.iter().enumerate() {
        let n = n + 1;
        if s.trim_start().starts_with('\\') {
            return Err(Error::InvalidState(format!(
                "Statement {n} is a command of the psql client, which isn't run here."
            )));
        }
        if s.contains('\0') {
            return Err(Error::InvalidState(format!(
                "Statement {n} holds a NUL character, which PostgreSQL text can't."
            )));
        }
        if s.len() > PG_STATEMENT_MAX {
            return Err(Error::InvalidState(format!(
                "Statement {n} is too long to run here ({} KB; at most {} KB). Import it as a \
                 file instead.",
                s.len() / 1024,
                PG_STATEMENT_MAX / 1024
            )));
        }
        all += s.len();
    }
    if all > PG_SQL_MAX {
        return Err(Error::InvalidState(format!(
            "That's too much SQL to run here at once (at most {} KB). Import it as a file \
             instead.",
            PG_SQL_MAX / 1024
        )));
    }
    Ok(())
}

fn timed_out(done: usize, secs: u64) -> String {
    format!(
        "Statement {} ran longer than {secs} seconds, so it was stopped.",
        done + 1
    )
}

/// The engine's error, without the client's line numbers, saying which statement.
fn engine_error(engine: DbEngine, stderr: &str, done: usize, secs: u64, read_only: bool) -> String {
    let line = stderr
        .lines()
        .find(|l| l.contains("ERROR"))
        .unwrap_or(stderr)
        .trim();
    let text = match engine {
        DbEngine::Mariadb | DbEngine::Mysql => {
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
    if text.contains("max_statement_time")
        || text.contains("maximum statement execution time")
        || text.contains("statement timeout")
    {
        return timed_out(done, secs);
    }
    let text = if text.is_empty() {
        "The database refused it.".to_string()
    } else {
        text
    };
    // Refused by the read-only transaction, or by the read-only user's rights.
    let refused = text.contains("READ ONLY transaction")
        || text.contains("read-only transaction")
        || (read_only && (text.contains("denied") || text.contains("must be owner")));
    format!(
        "Statement {}: {text}{}",
        done + 1,
        if refused {
            ". The query is read-only: allow changes to run it."
        } else {
            ""
        }
    )
}

/// Ends a connection the client left (it took too long, or printed too much).
async fn end_connection(inner: &Inner, t: &Target, connection: Option<u64>, app_name: &str) {
    let sql = match (t.host.engine, connection) {
        (DbEngine::Mariadb | DbEngine::Mysql, Some(id)) => format!("KILL CONNECTION {id};\n"),
        // Without its id: every connection of the user that's running (never others').
        (DbEngine::Mariadb | DbEngine::Mysql, None) => format!(
            "SELECT CONCAT('KILL CONNECTION ', id, ';') FROM information_schema.PROCESSLIST \
             WHERE USER = {} AND COMMAND = 'Query';\n",
            engines::quote_str(&t.user)
        ),
        // By its pid (and user, so never another's), else by the name it signed in with.
        (DbEngine::Postgres, Some(pid)) => format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE pid = {pid} AND \
             usename = {};\n",
            engines::pg_str(&t.user)
        ),
        (DbEngine::Postgres, None) => format!(
            "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE application_name = {} \
             AND usename = {};\n",
            engines::pg_str(app_name),
            engines::pg_str(&t.user)
        ),
        (DbEngine::Valkey | DbEngine::Mongodb, _) => return,
    };
    let ended = host::admin_sql(inner, &t.host, &sql, &[]).await;
    if let (true, None, Ok(kills)) = (t.host.engine.mysql_like(), connection, &ended)
        && !kills.trim().is_empty()
    {
        host::admin_kills(inner, &t.host, kills).await;
    }
    if let Err(e) = ended {
        tracing::warn!("couldn't end a query that ran too long: {e}");
    }
}

/// What a MongoDB script printed for Raptr: the JSON after its mark.
pub(crate) enum Answer {
    Value(serde_json::Value),
    /// The script threw (MongoDB refused something): why.
    Refused(String),
}

/// Runs `body` (JavaScript Raptr wrote, every value in it a JSON string) in `mongosh` as
/// the target's user, within `limit`. The body prints its answer as `mark` and JSON on
/// one line ([`mongo_print`]); what it throws comes back as [`Answer::Refused`]. Left
/// running (too long, too much), its operations are ended by the admin, found by `mark`
/// (finds and aggregations carry it as their comment). A read-only user that can't sign
/// in gets its saved password and rights back, and it runs again.
pub(crate) async fn mongo(
    inner: &Inner,
    t: &Target,
    body: &str,
    mark: &str,
    limit: Duration,
) -> Result<Answer> {
    let ran = mongo_once(inner, t, body, mark, limit).await?;
    if matches!(&ran, Err(e) if e.contains("Authentication failed")) && t.user != t.database.user {
        super::readers::restore(inner, &t.host, Some(&t.database.id)).await?;
        return answer(t, mongo_once(inner, t, body, mark, limit).await?);
    }
    answer(t, ran)
}

fn answer(t: &Target, ran: std::result::Result<Answer, String>) -> Result<Answer> {
    ran.map_err(|e| Error::Other(format!("{} refused: {e}", t.host.name)))
}

/// JavaScript that prints `value` (a JavaScript expression) as Raptr's answer.
pub(crate) fn mongo_print(mark: &str, value: &str) -> String {
    format!(
        "print({} + JSON.stringify({value}));\n",
        engines::js_str(mark)
    )
}

async fn mongo_once(
    inner: &Inner,
    t: &Target,
    body: &str,
    mark: &str,
    limit: Duration,
) -> Result<std::result::Result<Answer, String>> {
    let folder = run_folder();
    let cmd = client(t, true, "", &folder, &[]);
    let refused = format!("{mark}!");
    let script = format!(
        "try {{\n{body}}} catch (e) {{\n  print({} + JSON.stringify(String((e && e.message) || e)));\n}}\n",
        engines::js_str(&refused)
    );
    let end = move |_: Option<u64>| async move {
        let js = format!(
            "db.getSiblingDB(\"admin\").aggregate([{{ $currentOp: {{ allUsers: true }} }}, \
             {{ $match: {{ \"command.comment\": {} }} }}]).forEach(function (op) {{ db.killOp(op.opid); }});\n",
            engines::js_str(mark)
        );
        if let Err(e) = host::admin_sql(inner, &t.host, &js, &[]).await {
            tracing::warn!("couldn't end a find that ran too long: {e}");
        }
    };
    let mut capped = Capped {
        out: Vec::new(),
        over: false,
    };
    let ran = run_client(t, &cmd, &folder, &script, limit + GRACE, &mut capped, end).await?;
    if ran.timed_out {
        return Ok(Err(format!(
            "it ran longer than {} seconds, so it was stopped",
            limit.as_secs()
        )));
    }
    if ran.stop.is_some() {
        return Ok(Err("the answer was too long to show".into()));
    }
    let text = String::from_utf8_lossy(&capped.out);
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix(&refused) {
            let why: String = serde_json::from_str(rest).unwrap_or_else(|_| rest.to_string());
            return Ok(Ok(Answer::Refused(why)));
        }
        if let Some(rest) = line.strip_prefix(mark) {
            let value = serde_json::from_str(rest).map_err(|e| {
                Error::Other(format!(
                    "{} gave an answer Raptr can't read: {e}",
                    t.host.name
                ))
            })?;
            return Ok(Ok(Answer::Value(value)));
        }
    }
    let why = ran
        .stderr
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("it stopped without an answer")
        .trim()
        .to_string();
    Ok(Err(why))
}

/// Runs Valkey commands (one per line, arguments quoted with
/// [`output::valkey_quote`]) as the target's user; a reply per command.
pub(crate) async fn valkey(t: &Target, commands: &[String]) -> Result<Vec<output::Reply>> {
    let folder = run_folder();
    let cmd = client(t, true, "", &folder, &[]);
    let script: String = commands.iter().map(|c| format!("{c}\n")).collect();
    let mut out = Capped {
        out: Vec::new(),
        over: false,
    };
    let ran = run_client(t, &cmd, &folder, &script, SHORT, &mut out, |_| async {}).await?;
    if ran.timed_out {
        return Err(Error::Other(format!(
            "{} didn't answer within {} seconds.",
            t.host.name,
            SHORT.as_secs()
        )));
    }
    if ran.stop.is_some() {
        return Err(Error::Other("The answer was too long to show.".into()));
    }
    let replies = output::valkey_replies(&out.out);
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
            false,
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
            false,
        );
        assert_eq!(e, "Statement 1: relation \"nope\" does not exist");
        let e = engine_error(
            DbEngine::Postgres,
            "psql:<stdin>:9: ERROR:  canceling statement due to statement timeout",
            2,
            5,
            false,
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
            false,
        );
        assert!(e.contains("longer than 5 seconds"));
    }

    #[test]
    fn mariadb_bodies_with_semicolons_get_a_delimiter_of_their_own() {
        assert_eq!(mariadb_statement("SELECT 1", "raptrx"), "SELECT 1\n;\n");
        // The client keeps 15 characters of a delimiter.
        assert!(short_token().len() <= 15);
        assert_eq!(
            mariadb_statement("CREATE PROCEDURE p() BEGIN SELECT 1; END", "raptrx"),
            "DELIMITER raptrx\nCREATE PROCEDURE p() BEGIN SELECT 1; END\nraptrx\nDELIMITER ;\n"
        );
    }

    #[test]
    fn read_only_users_refusals_say_the_query_is_read_only() {
        let e = engine_error(
            DbEngine::Mariadb,
            "ERROR 1142 (42000) at line 6: DELETE command denied to user 'a_ro'@'%' for table `a`.`t`",
            0,
            30,
            true,
        );
        assert!(e.contains("The query is read-only"), "{e}");
        let e = engine_error(
            DbEngine::Postgres,
            "ERROR:  permission denied for table t",
            0,
            30,
            true,
        );
        assert!(e.contains("The query is read-only"), "{e}");
        // Allowed to write, a refusal is just that.
        let e = engine_error(
            DbEngine::Postgres,
            "ERROR:  permission denied for table t",
            0,
            30,
            false,
        );
        assert!(!e.contains("read-only"), "{e}");
    }

    #[test]
    fn postgres_statements_are_arguments_psql_never_reads_as_a_script() {
        assert!(pg_fits(&["SELECT 1".into(), "SELECT $€$ ' $€$ \\! id #'".into()]).is_ok());
        for bad in ["\\! id", "  \\copy t to '/tmp/x'", "SELECT 1\0"] {
            assert!(pg_fits(&[bad.into()]).is_err(), "{bad}");
        }
        assert!(pg_fits(&["x".repeat(PG_STATEMENT_MAX + 1)]).is_err());
        let many: Vec<String> = (0..11).map(|_| "x".repeat(PG_STATEMENT_MAX)).collect();
        assert!(pg_fits(&many).is_err());
    }

    fn target(engine: DbEngine) -> Target {
        Target {
            host: DbHost {
                id: "pg".into(),
                name: "PostgreSQL".into(),
                engine,
                version: "17".into(),
                port: 15432,
                ..DbHost::test()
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
            _busy: None,
        }
    }

    #[test]
    fn clients_run_as_nobody_and_never_take_the_password_as_an_argument() {
        let commands = ["SELECT 1".to_string()];
        for engine in [DbEngine::Mariadb, DbEngine::Postgres, DbEngine::Valkey] {
            let t = target(engine);
            let cmd = client(&t, true, "app", "/tmp/raptr-run.x", &commands);
            assert!(cmd.iter().all(|a| !a.contains("Secret123")), "{cmd:?}");
            assert_eq!(cmd[..2], ["sh", "-c"]);
            assert!(cmd[2].contains("umask 077 && mkdir"), "{cmd:?}");
            assert!(cmd[2].ends_with("exec \"$@\""), "{cmd:?}");
            assert_eq!(cmd[4], "/tmp/raptr-run.x");
            assert!(cmd.iter().any(|a| a.contains("a_ro")));
            // The sign-in it reads first: the user's file and an empty line, or the
            // password.
            let first = sign_in(&t);
            assert!(first.contains("Secret123") && first.ends_with('\n'));
            assert!(!first.trim_end().contains("\n\n"));
        }
        let pg = client(
            &target(DbEngine::Postgres),
            true,
            "app",
            "/tmp/r",
            &commands,
        );
        assert_eq!(pg[5], "psql");
        assert!(pg[6].contains("default_transaction_read_only=on"), "{pg:?}");
        assert!(pg[6].contains("user='a_ro' dbname='a'"));
        assert!(pg[6].contains("passfile='/tmp/r/sign-in'"));
        // Each command its own -c, never stdin.
        assert_eq!(pg[pg.len() - 2..], ["-c", "SELECT 1"]);
        let maria = client(&target(DbEngine::Mariadb), false, "", "/tmp/r", &[]);
        assert_eq!(maria[5], "mariadb");
        assert_eq!(maria[6], "--defaults-file=/tmp/r/sign-in");
        assert!(maria.contains(&"--sandbox".to_string()));
        assert!(maria.contains(&"--local-infile=0".to_string()));
        // Rows stream through the clients, never held whole.
        assert!(maria.contains(&"--quick".to_string()));
        assert!(pg.contains(&"--set=FETCH_COUNT=100".to_string()));
        assert!(sign_in(&target(DbEngine::Mariadb)).starts_with("[client]\nuser=a_ro\n"));
    }
}

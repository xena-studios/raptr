//! The [`crate::Core`] methods for databases: what the app, the CLI and the AI tools
//! call. They hold a host's lock for anything that changes it, emit
//! [`crate::Event::DatabasesChanged`] after every change, and log to the activity of
//! each linked server where it concerns one.

use std::future::Future;
use std::sync::Arc;

use super::dumps::{self, backup_id, password_key};
use super::host::{self, admin_key};
use super::{
    Connection, Database, DbEngine, DbHost, HostState, Link, checked_name, engines, secrets,
    updates, versions,
};
use crate::model::BackendKind;
use crate::runtime::docker;
use crate::server::Inner;
use crate::storage::activity::{self, Kind};
use crate::storage::backup::{self, BackupInfo};
use crate::{Core, Error, Event, Result};

/// A host as the app shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct HostView {
    pub host: DbHost,
    pub state: HostState,
    pub last_error: Option<String>,
    pub databases: usize,
    /// Its volume's size, when the engine says (it may be slow or unknown).
    pub size_bytes: Option<u64>,
}

/// What a host can update to.
#[derive(Debug, Clone, PartialEq)]
pub struct HostUpdates {
    /// The release it runs: "11.4.14" (its line when the table doesn't have its image).
    pub running: String,
    /// A newer release of its line, updated in place.
    pub patch: Option<String>,
    /// Newer lines ("11.8"), each a major move.
    pub majors: Vec<String>,
    /// The version it had before a major move and until when it's kept (RFC 3339).
    pub go_back: Option<(String, String)>,
    pub progress: Option<updates::Progress>,
}

/// A database as the app shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct DatabaseView {
    pub database: Database,
    pub engine: DbEngine,
    pub host_name: String,
    pub links: Vec<Link>,
    pub size_bytes: Option<u64>,
}

/// Start, stop or restart a host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostAction {
    Start,
    Stop,
    Restart,
}

/// How `server` (or, without one, this computer) reaches a database: a container server
/// by the host's name on its network, anything else on 127.0.0.1.
pub(crate) fn connection(inner: &Inner, id: &str, server: Option<&str>) -> Result<Connection> {
    let state = inner.dbs.snapshot();
    let database = state.database(id).ok_or_else(|| no_database(id))?;
    let h = state.host(&database.host).ok_or_else(|| no_database(id))?;
    let in_container = match server {
        Some(s) => inner.config(s)?.backend == BackendKind::Docker,
        None => false,
    };
    let (address, port) = if in_container {
        (host::alias(&h.id), engines::spec(h.engine).port)
    } else {
        ("127.0.0.1".to_string(), h.port)
    };
    Ok(Connection {
        host: address,
        port,
        database: database.name.clone(),
        user: database.user.clone(),
        password: secrets::require(&inner.paths, &password_key(id))?,
    })
}

/// A server links at most this many databases.
const MAX_LINKS: usize = 10;
/// Longest label. Names and users are the engine's (`EngineSpec::max_name`).
const MAX_LABEL: usize = 32;

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn no_database(id: &str) -> Error {
    Error::InvalidState(format!("There's no database {id}."))
}

/// Nothing to show while a host starts for something other than a server.
fn quiet(line: String) {
    tracing::debug!("{line}");
}

/// A database's name: `<server>_<label>` from a server, else the label. Letters, digits
/// and `_`, starting with a letter, at most `max` (the engine's).
pub(crate) fn database_name(server: Option<&str>, label: &str, max: usize) -> Result<String> {
    let raw = match server {
        Some(s) => format!("{s}_{label}"),
        None => label.to_string(),
    };
    let mut name: String = raw
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if !name.starts_with(|c: char| c.is_ascii_lowercase()) {
        name.insert_str(0, "db_");
    }
    name.truncate(max);
    let name = checked_name(&name, max)?;
    if super::reserved_name(&name) {
        return Err(Error::InvalidState(format!(
            "\"{name}\" is a name the database engines keep for themselves. Choose another."
        )));
    }
    Ok(name)
}

/// The user for database `name`: the same, cut to `max` (the engine's) and given a
/// number when another database in the host already has it.
pub(crate) fn unique_user(name: &str, taken: &[&str], max: usize) -> String {
    let base: String = name.chars().take(max).collect();
    if !taken.contains(&base.as_str()) {
        return base;
    }
    (2..)
        .map(|n| {
            let suffix = format!("_{n}");
            let cut: String = base.chars().take(max - suffix.len()).collect();
            format!("{cut}{suffix}")
        })
        .find(|u| !taken.contains(&u.as_str()))
        .expect("some number is free")
}

/// The label a server knows a database by, unless given: its name without the server's
/// prefix.
pub(crate) fn default_label(name: &str, server: &str) -> String {
    let prefix = format!(
        "{}_",
        server
            .to_lowercase()
            .replace(|c: char| !c.is_ascii_alphanumeric(), "_")
    );
    let label = name.strip_prefix(&prefix).unwrap_or(name);
    label.chars().take(MAX_LABEL).collect()
}

/// Checks that `server` can link one more database as `label`.
pub(crate) fn check_link(
    state: &super::store::DbState,
    database: &str,
    server: &str,
    label: &str,
) -> Result<()> {
    let links = state.links_of(server);
    if let Some(l) = links.iter().find(|l| l.database == database) {
        return Err(Error::InvalidState(format!(
            "{server} already uses this database, as {}.",
            l.label
        )));
    }
    if links.iter().any(|l| l.label == label) {
        return Err(Error::InvalidState(format!(
            "{server} already has a database called {label}. Choose another name."
        )));
    }
    if links.len() >= MAX_LINKS {
        return Err(Error::InvalidState(format!(
            "{server} already uses {MAX_LINKS} databases, the most a server can."
        )));
    }
    Ok(())
}

fn log(inner: &Inner, server: &str, event: &str, subject: &str, text: String) {
    inner.log(
        server,
        activity::Event::new(Kind::Settings, text)
            .event(event)
            .subject(subject),
    );
}

/// Logs to each server linked to `database`.
fn log_linked(inner: &Inner, database: &str, event: &str, subject: &str, text: &str) {
    for l in inner.dbs.snapshot().servers_of(database) {
        log(inner, &l.server, event, subject, text.to_string());
    }
}

/// The servers linked to `database`.
fn servers_using(inner: &Inner, database: &str) -> Vec<String> {
    inner
        .dbs
        .snapshot()
        .servers_of(database)
        .iter()
        .map(|l| l.server.clone())
        .collect()
}

/// Holds the host's lock and starts it, for work inside it; `release` after.
async fn running(
    inner: &Arc<Inner>,
    id: &str,
) -> Result<(tokio::sync::OwnedMutexGuard<()>, DbHost)> {
    let lock = inner.dbs.host_lock(id);
    let guard = lock.lock_owned().await;
    host::start_locked(inner, id, &quiet).await?;
    Ok((guard, host::host(inner, id)?))
}

/// Makes a host. Its id is `base` (default: the engine's id, `mariadb`), with a number
/// when that's taken. `version` is a line ("11.8") or one of its releases; by default
/// the newest release of the engine's first line.
pub(crate) async fn create_host(
    inner: &Arc<Inner>,
    name: Option<String>,
    engine: DbEngine,
    memory_mb: Option<u32>,
    base: Option<String>,
    version: Option<&str>,
) -> Result<DbHost> {
    inner.dbs.check()?;
    dumps::ensure_schedule(inner);
    let spec = engines::spec(engine);
    let (line, release) = versions::pick(engine, version).map_err(Error::InvalidState)?;
    let memory_mb = checked_memory(engine, memory_mb.unwrap_or(spec.default_memory_mb))?;
    let name = name
        .map(|n| n.trim().chars().take(60).collect::<String>())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| engine.name().to_string());
    let paths = inner.paths.clone();
    let made = inner.dbs.modify(&paths, |s| {
        let base = base.as_deref().unwrap_or(engine.id());
        // Not an id a deleted host's backups are still kept under.
        let id = (1..)
            .map(|n| {
                if n == 1 {
                    base.to_string()
                } else {
                    format!("{base}-{n}")
                }
            })
            .find(|id| s.host(id).is_none() && !paths.backups(&backup_id(id)).exists())
            .expect("some id is free");
        let taken: Vec<u16> = s.hosts.iter().map(|h| h.port).collect();
        let port =
            host::pick_port(spec.first_port, &taken, docker::db::port_free).ok_or_else(|| {
                Error::Other("Every port Raptr could give a database host is taken.".into())
            })?;
        let made = DbHost {
            id,
            name,
            engine,
            version: line.line.clone(),
            image: release.image.clone(),
            volume: None,
            previous: None,
            port,
            memory_mb,
            keep_running: false,
            volume_mark: None,
            setup_mark: None,
            data_gone: false,
            reach: super::reach::Reach::default(),
            tls_port: None,
            created: now(),
        };
        secrets::set(&paths, &admin_key(&made.id), &secrets::new_password())?;
        s.hosts.push(made.clone());
        Ok(made)
    })?;
    inner.emit(Event::DatabasesChanged);

    let (guard, started) = running(inner, &made.id).await?;
    // A first, empty dump, so a host whose data goes missing always has one to offer.
    let first = dumps::dump(inner, &started, true, Some("First backup".into())).await;
    drop(guard);
    host::release(inner, &made.id);
    first?;
    host::host(inner, &made.id)
}

fn checked_memory(engine: DbEngine, memory_mb: u32) -> Result<u32> {
    let least = engines::spec(engine).min_memory_mb;
    if (least..=engines::MAX_MEMORY_MB).contains(&memory_mb) {
        Ok(memory_mb)
    } else {
        Err(Error::InvalidState(format!(
            "Give a {} host between {least} MB and {} GB of memory.",
            engine.name(),
            engines::MAX_MEMORY_MB / 1024
        )))
    }
}

/// Which host a new database goes in: `host_id` when given (of `engine`, when that's
/// given too), else the engine's first host, made the first time. Valkey has one
/// keyspace per host, so a Valkey database gets a host of its own (`valkey-<name>`),
/// or an empty Valkey host when given one.
async fn host_for(
    inner: &Arc<Inner>,
    host_id: Option<String>,
    engine: Option<DbEngine>,
    name: &str,
) -> Result<String> {
    if let Some(h) = host_id {
        let h = host::host(inner, &h)?;
        if let Some(e) = engine.filter(|e| *e != h.engine) {
            return Err(Error::InvalidState(format!(
                "{} is a {} host, not {}.",
                h.name,
                h.engine.name(),
                e.name()
            )));
        }
        let state = inner.dbs.snapshot();
        if h.engine == DbEngine::Valkey && state.databases.iter().any(|d| d.host == h.id) {
            return Err(Error::InvalidState(format!(
                "{} already holds a database, and a Valkey host holds one. Leave out the \
                 host, and Raptr makes one for the new database.",
                h.name
            )));
        }
        return Ok(h.id);
    }
    let engine = engine.unwrap_or(DbEngine::Mariadb);
    if engine == DbEngine::Valkey {
        let base = format!("valkey-{}", name.replace('_', "-"));
        let name = format!("Valkey {name}");
        return Ok(
            create_host(inner, Some(name), engine, None, Some(base), None)
                .await?
                .id,
        );
    }
    let first = inner
        .dbs
        .snapshot()
        .hosts
        .iter()
        .find(|h| h.engine == engine)
        .map(|h| h.id.clone());
    match first {
        Some(h) => Ok(h),
        None => Ok(create_host(inner, None, engine, None, None, None).await?.id),
    }
}

/// The engine of a host, or of the database host a new database would go in.
fn engine_for(inner: &Inner, host_id: Option<&str>, engine: Option<DbEngine>) -> Result<DbEngine> {
    match host_id {
        Some(h) => Ok(host::host(inner, h)?.engine),
        None => Ok(engine.unwrap_or(DbEngine::Mariadb)),
    }
}

pub(crate) async fn create_database(
    inner: &Arc<Inner>,
    host_id: Option<String>,
    engine: Option<DbEngine>,
    label: &str,
    server: Option<String>,
) -> Result<Database> {
    inner.dbs.check()?;
    let label = checked_name(label, MAX_LABEL)?;
    if let Some(s) = &server {
        inner.config(s)?;
        check_link(&inner.dbs.snapshot(), "", s, &label)?;
    }
    let engine_of_host = engine_for(inner, host_id.as_deref(), engine)?;
    let spec = engines::spec(engine_of_host);
    let name = database_name(server.as_deref(), &label, spec.max_name)?;
    if super::reserved_name_for(engine_of_host, &name) {
        return Err(Error::InvalidState(format!(
            "\"{name}\" is a name the database engines keep for themselves ({} does). \
             Choose another.",
            engine_of_host.name()
        )));
    }
    let host_id = host_for(inner, host_id, engine, &name).await?;

    let (guard, host) = running(inner, &host_id).await?;
    let result = async {
        let state = inner.dbs.snapshot();
        if state
            .databases
            .iter()
            .any(|d| d.host == host.id && d.name == name)
        {
            return Err(Error::InvalidState(format!(
                "There's already a database called {name} in {}. Link it instead.",
                host.name
            )));
        }
        let users: Vec<&str> = state
            .databases
            .iter()
            .filter(|d| d.host == host.id)
            .map(|d| d.user.as_str())
            .collect();
        let database = Database {
            id: format!("{}/{name}", host.id),
            host: host.id.clone(),
            user: unique_user(&name, &users, engines::spec(host.engine).max_user),
            name: name.clone(),
            created: now(),
        };
        let password = secrets::new_password();
        secrets::set(&inner.paths, &password_key(&database.id), &password)?;
        let made = match engines::create_sql(host.engine, &database.name, &database.user, &password)
        {
            Some(sql) => host::admin_sql(inner, &host, &sql, &[&password])
                .await
                .map(|_| ()),
            None => {
                let users = [(database.user.clone(), password.clone())];
                host::restart_with(inner, &host, &users, &[]).await
            }
        };
        if let Err(e) = made {
            let _ = secrets::remove(&inner.paths, &password_key(&database.id));
            return Err(e);
        }
        inner.dbs.modify(&inner.paths, |s| {
            if let Some(server) = &server {
                check_link(s, &database.id, server, &label)?;
                s.links.push(Link {
                    database: database.id.clone(),
                    server: server.clone(),
                    label: label.clone(),
                    plugins: Vec::new(),
                });
            }
            s.databases.push(database.clone());
            Ok(())
        })?;
        Ok(database)
    }
    .await;
    let _ = host::refresh_sizes(inner, &host.id).await;
    drop(guard);
    host::release(inner, &host.id);
    inner.emit(Event::DatabasesChanged);
    let database = result?;
    if let Some(server) = &server {
        log(
            inner,
            server,
            "database_create",
            &database.name,
            format!(
                "Database {} made in {}, as {label}",
                database.name, host.name
            ),
        );
    }
    Ok(database)
}

async fn delete_database(inner: &Arc<Inner>, id: &str) -> Result<()> {
    let database = inner
        .dbs
        .snapshot()
        .database(id)
        .cloned()
        .ok_or_else(|| no_database(id))?;
    // A Valkey host is its one database's: they go together (its final backup kept).
    if host::host(inner, &database.host)?.engine == DbEngine::Valkey {
        return delete_host(inner, &database.host).await;
    }
    let lock = inner.dbs.host_lock(&database.host);
    let guard = lock.lock_owned().await;
    let users = servers_using(inner, id);
    host::require_stopped(&host::running_of(inner, &users), "delete it")?;
    host::start_locked(inner, &database.host, &quiet).await?;
    let host = host::host(inner, &database.host)?;
    let result = async {
        dumps::dump(
            inner,
            &host,
            false,
            Some(format!("Before deleting {}", database.name)),
        )
        .await?;
        let sql = engines::drop_sql(host.engine, &database.name, &database.user);
        host::admin_sql(inner, &host, &sql, &[]).await?;
        super::browse::readers::drop_with(inner, &host, &database).await;
        log_linked(
            inner,
            id,
            "database_delete",
            &database.name,
            &format!(
                "Database {} deleted (a backup of it was kept)",
                database.name
            ),
        );
        inner.dbs.modify(&inner.paths, |s| {
            s.databases.retain(|d| d.id != id);
            s.links.retain(|l| l.database != id);
            Ok(())
        })?;
        for server in &users {
            host::leave(inner, &host.id, server);
        }
        secrets::remove(&inner.paths, &password_key(id))
    }
    .await;
    let _ = host::refresh_sizes(inner, &host.id).await;
    drop(guard);
    host::release(inner, &host.id);
    inner.emit(Event::DatabasesChanged);
    result
}

async fn delete_host(inner: &Arc<Inner>, id: &str) -> Result<()> {
    let lock = inner.dbs.host_lock(id);
    let _one = lock.lock().await;
    let found = host::host(inner, id)?;
    host::require_stopped(
        &host::running_of(inner, &host::servers_of(inner, id)),
        "delete the host",
    )?;
    let gone = found.data_gone || inner.dbs.live(id).state == HostState::DataGone;
    // Its final backup, unless there's nothing to back up.
    if !gone && found.volume_mark.is_some() {
        // As it is: an update cut short isn't picked up for a host that's going.
        host::start_now(inner, id, &quiet, host::Setup::Normal)
            .await
            .map_err(|e| {
                Error::Other(format!(
                    "{} can't be deleted until its final backup is taken, and it didn't start: {e}",
                    found.name
                ))
            })?;
        dumps::dump(inner, &found, false, Some("Final backup".into())).await?;
    }
    match docker::connect().await {
        Ok(d) => host::remove_all(inner, &d, id).await?,
        // Nothing of it can be left running without an engine; its volume may stay.
        Err(e) if found.volume_mark.is_some() && !gone => {
            return Err(e);
        }
        Err(_) => {}
    }
    let state = inner.dbs.snapshot();
    let databases: Vec<Database> = state
        .databases
        .iter()
        .filter(|d| d.host == id)
        .cloned()
        .collect();
    for d in &databases {
        log_linked(
            inner,
            &d.id,
            "database_delete",
            &d.name,
            &format!("Database {} deleted with its host {}", d.name, found.name),
        );
    }
    inner.dbs.modify(&inner.paths, |s| {
        s.hosts.retain(|h| h.id != id);
        s.links
            .retain(|l| !databases.iter().any(|d| d.id == l.database));
        s.databases.retain(|d| d.host != id);
        s.readers
            .retain(|r| !databases.iter().any(|d| d.id == r.database));
        s.patches.retain(|p| p.host != id);
        Ok(())
    })?;
    for d in &databases {
        let _ = secrets::remove(&inner.paths, &password_key(&d.id));
        let _ = secrets::remove(&inner.paths, &super::browse::run::reader_key(&d.id));
    }
    let _ = secrets::remove(&inner.paths, &admin_key(id));
    activity::remove(&inner.paths, &super::alerts::activity_id(id));
    inner.dbs.set_live(id, HostState::Stopped, None);
    super::reach::forget(inner, id);
    inner.emit(Event::DatabasesChanged);
    Ok(())
}

async fn rotate(inner: &Arc<Inner>, id: &str) -> Result<()> {
    let database = inner
        .dbs
        .snapshot()
        .database(id)
        .cloned()
        .ok_or_else(|| no_database(id))?;
    let lock = inner.dbs.host_lock(&database.host);
    let guard = lock.lock_owned().await;
    // The change is immediate: servers using the old password would lose the database.
    host::require_stopped(
        &host::running_of(inner, &servers_using(inner, id)),
        "set a new password",
    )?;
    host::start_locked(inner, &database.host, &quiet).await?;
    let host = host::host(inner, &database.host)?;
    let result = set_password(inner, &host, &database).await;
    drop(guard);
    host::release(inner, &host.id);
    result?;
    host::connection_changed(inner, &host.id);
    log_linked(
        inner,
        id,
        "database_password",
        &database.name,
        &format!("New password for database {}", database.name),
    );
    inner.emit(Event::DatabasesChanged);
    Ok(())
}

/// Saves a new password, then sets it in the engine (tried twice: setting it again is
/// harmless). If that fails, the engine is asked which password is in effect, and the
/// saved one follows it. Valkey's goes in its users' file, read again at once and at
/// every start, so the saved one is always the one it gets.
async fn set_password(inner: &Inner, host: &DbHost, database: &Database) -> Result<()> {
    let key = password_key(&database.id);
    let old = secrets::get(&inner.paths, &key)?;
    let password = secrets::new_password();
    secrets::set(&inner.paths, &key, &password)?;
    let Some(sql) = engines::password_sql(host.engine, &database.user, &password) else {
        // Valkey: its users file again, read at once, signed in with the old password.
        let users = host::file_users(inner, host)?;
        let before: Vec<(String, String)> = match &old {
            Some(old) => users
                .iter()
                .map(|(u, p)| {
                    let p = if *u == database.user { old } else { p };
                    (u.clone(), p.clone())
                })
                .collect(),
            None => Vec::new(),
        };
        return host::reload_users(inner, host, &users, &before, "set a new password").await;
    };
    let mut set = host::admin_sql(inner, host, &sql, &[&password]).await;
    if set.is_err() {
        set = host::admin_sql(inner, host, &sql, &[&password]).await;
    }
    let Err(e) = set else {
        return Ok(());
    };
    let Some(check) = engines::password_is_sql(host.engine, &database.user, &password) else {
        return Err(Error::Other(format!(
            "Raptr couldn't tell whether the new password of {} was set ({e}). Choose New \
             password again.",
            database.name
        )));
    };
    match host::admin_sql(inner, host, &check, &[&password]).await {
        Ok(out) if out.trim() == "1" => Ok(()),
        Ok(_) => {
            match old {
                Some(old) => secrets::set(&inner.paths, &key, &old)?,
                None => secrets::remove(&inner.paths, &key)?,
            }
            Err(e)
        }
        Err(_) => Err(Error::Other(format!(
            "Raptr couldn't tell whether the new password of {} was set ({e}). Choose New \
             password again.",
            database.name
        ))),
    }
}

impl Core {
    /// Every host, in the order they were made, with its live state.
    /// Fails, saying why, while databases are off (`databases/state.json` can't be read).
    pub fn databases_available(&self) -> Result<()> {
        self.inner.dbs.check()
    }

    pub fn db_hosts(&self) -> Vec<HostView> {
        dumps::ensure_schedule(&self.inner);
        let state = self.inner.dbs.snapshot();
        state
            .hosts
            .iter()
            .map(|h| {
                let live = self.inner.dbs.live(&h.id);
                let sizes = host::sizes(&self.inner.paths, &h.id);
                let mine: Vec<&Database> =
                    state.databases.iter().filter(|d| d.host == h.id).collect();
                // Saved, so it shows from launch on.
                let (state, last_error) = if h.data_gone && live.state != HostState::DataGone {
                    let why = "its volume was lost or replaced";
                    (HostState::DataGone, Some(host::gone_message(h, why)))
                } else {
                    (live.state, live.last_error)
                };
                HostView {
                    host: h.clone(),
                    state,
                    last_error,
                    databases: mine.len(),
                    size_bytes: sizes.map(|s| mine.iter().filter_map(|d| s.get(&d.name)).sum()),
                }
            })
            .collect()
    }

    /// Makes a host: picks its id and port, pulls the image, makes its volume, network
    /// and container, starts it, sets it up (admin locked to the container) and takes a
    /// first, empty dump so lost data can be noticed. `name` defaults to the engine's
    /// name; `memory_mb` to the engine's default; `version` (a line like "11.8", or one
    /// of its tested releases) to the newest release of the engine's first line.
    pub fn create_db_host(
        &self,
        name: Option<String>,
        engine: DbEngine,
        memory_mb: Option<u32>,
        version: Option<String>,
    ) -> impl Future<Output = Result<DbHost>> + 'static {
        let inner = self.inner.clone();
        self.spawn(async move {
            create_host(&inner, name, engine, memory_mb, None, version.as_deref()).await
        })
    }

    /// What a host can update to: a newer patch of its version, and newer versions (major
    /// moves), with how its latest update went.
    pub fn db_host_updates(&self, id: &str) -> Result<HostUpdates> {
        let h = host::host(&self.inner, id)?;
        let options = updates::options(&h);
        Ok(HostUpdates {
            running: updates::running_version(&h),
            patch: options.patch.map(|r| r.version.clone()),
            majors: options.majors.iter().map(|(l, _)| l.line.clone()).collect(),
            go_back: h.previous.filter(|p| p.done).map(|p| (p.version, p.until)),
            progress: updates::progress(&self.inner, id),
        })
    }

    /// Starts updating a host in the background: to its newer patch release (`to` empty,
    /// or that release), or a major move to another line (`to`: "11.8"). Follow it with
    /// [`Core::db_host_updates`]' progress.
    pub fn update_db_host(&self, id: &str, to: Option<&str>) -> Result<updates::Progress> {
        updates::start(&self.inner, id, to)
    }

    /// After a major move, back to the version and volume it had (within 7 days): what
    /// was written since is backed up, then left behind.
    pub fn db_host_go_back(&self, id: &str) -> impl Future<Output = Result<String>> + 'static {
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move { updates::go_back(&inner, &id).await })
    }

    pub fn db_host_power(
        &self,
        id: &str,
        action: HostAction,
    ) -> impl Future<Output = Result<()>> + 'static {
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move {
            host::host(&inner, &id)?;
            let lock = inner.dbs.host_lock(&id);
            let _one = lock.lock().await;
            if matches!(action, HostAction::Stop | HostAction::Restart) {
                host::stop_locked(&inner, &id).await?;
            }
            if matches!(action, HostAction::Start | HostAction::Restart) {
                host::start_locked(&inner, &id, &quiet).await?;
            }
            Ok(())
        })
    }

    /// Memory (used from its next start) and "keep running".
    pub fn set_db_host_settings(
        &self,
        id: &str,
        memory_mb: Option<u32>,
        keep_running: Option<bool>,
    ) -> Result<()> {
        let engine = host::host(&self.inner, id)?.engine;
        let memory_mb = memory_mb.map(|m| checked_memory(engine, m)).transpose()?;
        self.inner.dbs.modify(&self.inner.paths, |s| {
            let h = s.hosts.iter_mut().find(|h| h.id == id).ok_or_else(|| {
                Error::InvalidState(format!("There's no database host called {id}."))
            })?;
            if let Some(m) = memory_mb {
                h.memory_mb = m;
            }
            if let Some(k) = keep_running {
                h.keep_running = k;
            }
            Ok(())
        })?;
        if keep_running == Some(false) {
            host::release(&self.inner, id);
        }
        self.inner.emit(Event::DatabasesChanged);
        Ok(())
    }

    /// Takes a final dump (kept 30 days), then removes the container, volume, network,
    /// its databases and their links. Linked servers lose them from their next start.
    pub fn delete_db_host(&self, id: &str) -> impl Future<Output = Result<()>> + 'static {
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move { delete_host(&inner, &id).await })
    }

    /// The host's recent log lines (the container's), newest last.
    pub fn db_host_logs(
        &self,
        id: &str,
        lines: usize,
    ) -> impl Future<Output = Result<Vec<String>>> + 'static {
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move {
            host::host(&inner, &id)?;
            let docker = docker::connect().await?;
            docker::db::logs(&docker, &host::docker_name(&inner.paths, &id), lines).await
        })
    }

    /// Every database, or a server's linked ones.
    pub fn databases(&self, server: Option<&str>) -> Vec<DatabaseView> {
        let state = self.inner.dbs.snapshot();
        state
            .databases
            .iter()
            .filter(|d| {
                server.is_none_or(|s| {
                    state
                        .links
                        .iter()
                        .any(|l| l.server == s && l.database == d.id)
                })
            })
            .filter_map(|d| {
                let h = state.host(&d.host)?;
                Some(DatabaseView {
                    database: d.clone(),
                    engine: h.engine,
                    host_name: h.name.clone(),
                    links: state.servers_of(&d.id).into_iter().cloned().collect(),
                    size_bytes: host::sizes(&self.inner.paths, &h.id)
                        .and_then(|s| s.get(&d.name).copied()),
                })
            })
            .collect()
    }

    /// Makes a database and its user in `host` (or the default MariaDB host, made the
    /// first time), and links it to `server` under `label` when given. Its name is
    /// `<server>_<label>` from a server, else `label`.
    pub fn create_database(
        &self,
        host: Option<String>,
        label: &str,
        server: Option<String>,
    ) -> impl Future<Output = Result<Database>> + 'static {
        self.create_database_with(None, host, label, server)
    }

    /// [`Core::create_database`] with an engine: without a host, the database goes in
    /// that engine's first host (made the first time), or for Valkey a host of its own
    /// (`valkey-<name>`). With a host, `engine` must be the host's.
    pub fn create_database_with(
        &self,
        engine: Option<DbEngine>,
        host: Option<String>,
        label: &str,
        server: Option<String>,
    ) -> impl Future<Output = Result<Database>> + 'static {
        let (inner, label) = (self.inner.clone(), label.to_string());
        self.spawn(async move { create_database(&inner, host, engine, &label, server).await })
    }

    /// Takes a dump of its host first, then drops the database and its user and its
    /// links. A Valkey database's host goes with it.
    pub fn delete_database(&self, id: &str) -> impl Future<Output = Result<()>> + 'static {
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move { delete_database(&inner, &id).await })
    }

    /// Links a database to a server under `label` (default: the database's name without
    /// the server's prefix). At most 10 per server; labels unique per server.
    pub fn link_database(&self, id: &str, server: &str, label: Option<&str>) -> Result<Link> {
        self.inner.config(server)?;
        let database = self
            .inner
            .dbs
            .snapshot()
            .database(id)
            .cloned()
            .ok_or_else(|| no_database(id))?;
        let label = match label {
            Some(l) => checked_name(l, MAX_LABEL)?,
            None => checked_name(&default_label(&database.name, server), MAX_LABEL)?,
        };
        let link = Link {
            database: id.to_string(),
            server: server.to_string(),
            label: label.clone(),
            plugins: Vec::new(),
        };
        self.inner.dbs.modify(&self.inner.paths, |s| {
            check_link(s, id, server, &label)?;
            s.links.push(link.clone());
            Ok(())
        })?;
        log(
            &self.inner,
            server,
            "database_link",
            &database.name,
            format!("Database {} linked as {label}", database.name),
        );
        self.inner.emit(Event::DatabasesChanged);
        Ok(link)
    }

    pub fn unlink_database(&self, id: &str, server: &str) -> Result<()> {
        let database = self
            .inner
            .dbs
            .snapshot()
            .database(id)
            .cloned()
            .ok_or_else(|| no_database(id))?;
        self.inner.dbs.modify(&self.inner.paths, |s| {
            let before = s.links.len();
            s.links
                .retain(|l| !(l.database == id && l.server == server));
            if s.links.len() == before {
                return Err(Error::InvalidState(format!(
                    "{server} doesn't use the database {id}."
                )));
            }
            Ok(())
        })?;
        host::leave(&self.inner, &database.host, server);
        if self.inner.config(server).is_ok() {
            log(
                &self.inner,
                server,
                "database_unlink",
                &database.name,
                format!("Database {} unlinked (it stays)", database.name),
            );
        }
        self.inner.emit(Event::DatabasesChanged);
        Ok(())
    }

    /// How to reach a database: for `server` (its host and port depend on how it runs),
    /// or from this computer.
    pub fn database_connection(&self, id: &str, server: Option<&str>) -> Result<Connection> {
        connection(&self.inner, id, server)
    }

    /// A new password for the database's user; linked servers get it at their next
    /// start, and plugin files Raptr wrote are rewritten.
    pub fn rotate_database_password(&self, id: &str) -> impl Future<Output = Result<()>> + 'static {
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move { rotate(&inner, &id).await })
    }

    /// The host's dumps, newest first.
    pub fn db_host_backups(&self, id: &str) -> Result<Vec<BackupInfo>> {
        host::host(&self.inner, id)?;
        Ok(backup::list(&self.inner.paths, &backup_id(id)))
    }

    pub fn backup_db_host(&self, id: &str) -> impl Future<Output = Result<BackupInfo>> + 'static {
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move {
            let (guard, h) = running(&inner, &id).await?;
            let made = dumps::dump(&inner, &h, false, None).await;
            drop(guard);
            host::release(&inner, &id);
            made
        })
    }

    /// Puts a dump back (after a safety dump of what's there now). Also how a host whose
    /// data is gone gets it back.
    pub fn restore_db_host(
        &self,
        id: &str,
        backup: &str,
    ) -> impl Future<Output = Result<()>> + 'static {
        let (inner, id, backup) = (self.inner.clone(), id.to_string(), backup.to_string());
        self.spawn(async move {
            host::host(&inner, &id)?;
            dumps::restore(&inner, &id, &backup).await
        })
    }

    /// The backups that hold a database, newest first: its host's own (`None`, the host's
    /// name) and its servers' (on this computer) with a dump of it, each with the
    /// server's id and name.
    pub fn database_backups(&self, id: &str) -> Result<Vec<(Option<String>, String, BackupInfo)>> {
        let state = self.inner.dbs.snapshot();
        let database = state.database(id).ok_or_else(|| no_database(id))?;
        let h = state.host(&database.host).ok_or_else(|| no_database(id))?;
        let mut found: Vec<(Option<String>, String, BackupInfo)> =
            backup::list(&self.inner.paths, &backup_id(&h.id))
                .into_iter()
                .map(|b| (None, h.name.clone(), b))
                .collect();
        for s in self.servers() {
            for b in backup::list(&self.inner.paths, &s.config.id) {
                if b.databases.iter().any(|d| d.id == id && d.file.is_some()) {
                    found.push((Some(s.config.id.clone()), s.config.name.clone(), b));
                }
            }
        }
        found.sort_by_key(|(_, _, b)| std::cmp::Reverse(b.created));
        Ok(found)
    }

    /// Puts one database back from one of its host's backups (`server` empty) or a
    /// server's (downloaded first when it's only at a destination). The servers using
    /// it must be stopped; its host is backed up first.
    pub fn restore_database(
        &self,
        id: &str,
        server: Option<String>,
        backup: &str,
    ) -> impl Future<Output = Result<()>> + 'static {
        let (inner, id, backup) = (self.inner.clone(), id.to_string(), backup.to_string());
        self.spawn(async move {
            let database = inner
                .dbs
                .snapshot()
                .database(&id)
                .cloned()
                .ok_or_else(|| no_database(&id))?;
            let from = match server {
                Some(server) => {
                    inner.config(&server)?;
                    crate::storage::backup::api::ensure_local(&inner, &server, &backup, None)
                        .await?;
                    dumps::DumpSource::Server { server, backup }
                }
                None => {
                    if !backup::list(&inner.paths, &backup_id(&database.host))
                        .iter()
                        .any(|b| b.name == backup)
                    {
                        return Err(Error::InvalidState(format!(
                            "{backup} isn't one of its host's backups."
                        )));
                    }
                    dumps::DumpSource::Host { backup }
                }
            };
            dumps::restore_database(&inner, &id, &from).await?;
            log_linked(
                &inner,
                &id,
                "database_restore",
                &database.name,
                &format!("Database {} restored from a backup", database.name),
            );
            Ok(())
        })
    }

    /// Starts importing a `.sql` / `.sql.gz` file into a database, as its own user. Its
    /// job's number, for [`crate::databases::jobs`].
    pub fn import_database(&self, id: &str, file: &str) -> Result<u64> {
        super::imports::start_import(&self.inner, id, file)
    }

    /// Starts exporting a database to a `.sql.gz` file (`to`: a folder, or a new file).
    pub fn export_database(&self, id: &str, to: &str) -> Result<u64> {
        super::imports::start_export(&self.inner, id, to)
    }

    /// For a host whose data is gone: keeps the volume that's there now as its data (the
    /// one it had, back after switching container engines; or another one chosen on
    /// purpose), and starts it.
    pub fn keep_db_host_data(&self, id: &str) -> impl Future<Output = Result<()>> + 'static {
        let (inner, id) = (self.inner.clone(), id.to_string());
        self.spawn(async move {
            let lock = inner.dbs.host_lock(&id);
            let _one = lock.lock().await;
            host::host(&inner, &id)?;
            host::start_with(&inner, &id, &quiet, host::Setup::Keep).await?;
            inner.emit(Event::DatabasesChanged);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_servers_and_labels() {
        assert_eq!(
            database_name(Some("survival"), "luckperms", 64).unwrap(),
            "survival_luckperms"
        );
        assert_eq!(
            database_name(Some("my-smp"), "lp", 64).unwrap(),
            "my_smp_lp"
        );
        assert_eq!(database_name(None, "shared", 64).unwrap(), "shared");
        assert_eq!(
            database_name(Some("2fort"), "lp", 64).unwrap(),
            "db_2fort_lp"
        );
        let long = database_name(Some(&"s".repeat(60)), "luckperms", 64).unwrap();
        assert_eq!(long.len(), 64);
        let pg = engines::spec(DbEngine::Postgres).max_name;
        let long = database_name(Some(&"s".repeat(60)), "luckperms", pg).unwrap();
        assert_eq!(long.len(), 63);
        // The engines' own names are never a database's.
        for label in [
            "mysql",
            "Postgres",
            "template1",
            "information-schema",
            "pg_x",
        ] {
            let e = database_name(None, label, 64).unwrap_err().to_string();
            assert!(e.contains("keep for themselves"), "{label}: {e}");
        }
        assert!(database_name(Some("pg"), "lp", 64).is_err());
        assert_eq!(
            database_name(Some("survival"), "mysql", 64).unwrap(),
            "survival_mysql"
        );
    }

    #[test]
    fn users_are_cut_and_made_unique() {
        let name = "a_very_long_server_name_for_testing_luckperms";
        let first = unique_user(name, &[], 32);
        assert_eq!(first.len(), 32);
        assert_eq!(first, &name[..32]);
        let second = unique_user(name, &[&first], 32);
        assert_eq!(second.len(), 32);
        assert!(second.ends_with("_2"));
        let third = unique_user(name, &[&first, &second], 32);
        assert!(third.ends_with("_3"));
        assert_eq!(unique_user("short", &[], 32), "short");
        assert_eq!(unique_user("short", &["short"], 32), "short_2");
        // PostgreSQL's users are their databases' names, whole.
        assert_eq!(unique_user(name, &[], 63), name);
    }

    #[test]
    fn labels_drop_the_server_prefix() {
        assert_eq!(default_label("survival_luckperms", "survival"), "luckperms");
        assert_eq!(default_label("my_smp_lp", "my-smp"), "lp");
        assert_eq!(default_label("shared", "survival"), "shared");
    }

    #[test]
    fn links_are_checked() {
        let mut state = super::super::store::DbState::default();
        for n in 0..MAX_LINKS {
            state.links.push(Link {
                database: format!("mariadb/d{n}"),
                server: "s".into(),
                label: format!("l{n}"),
                plugins: vec![],
            });
        }
        assert!(check_link(&state, "mariadb/x", "s", "new").is_err());
        state.links.pop();
        assert!(check_link(&state, "mariadb/x", "s", "new").is_ok());
        assert!(check_link(&state, "mariadb/x", "s", "l0").is_err());
        assert!(check_link(&state, "mariadb/d0", "s", "other").is_err());
        assert!(check_link(&state, "mariadb/d0", "t", "l0").is_ok());
    }
}

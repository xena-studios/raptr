//! A host's container: its volume (with a mark file to notice when it's gone, never
//! deleted unless Raptr just made it), a network per linked container server (shared with
//! that server alone, which reaches the host on it as `db-<id>`), port on 127.0.0.1
//! from Raptr's range (checked at every start, moved if taken), hardened like server
//! containers, 60 s to stop before a kill. The same for every engine: what differs is in
//! `engines`.
//!
//! The container, volume and network are all named `raptr-db-<scope>-<id>`, where the
//! scope is a short hash of the data folder, so two data folders (and tests) never use
//! each other's. They're labelled `raptr.db=<id>` and `raptr.data=<scope>`. The
//! container is made afresh at every start (so the port can move) and kept after a stop
//! (for its logs).
//!
//! What `servers` calls:
//! - `ensure_running(inner, host)`: start the container engine if it can and the host,
//!   and wait (up to 2 minutes) until it answers; a clear error if it can't.
//! - `release(inner, host)`: a linked server stopped; stop the host a few minutes later
//!   when no linked server runs and it isn't "keep running".

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bollard::Docker;
use sha2::{Digest as _, Sha256};

use super::{DbHost, HostState, engines, secrets};
use crate::runtime::docker;
use crate::runtime::docker::db::{self, DbContainer, Input, Output};
use crate::server::Inner;
use crate::storage::paths::Paths;
use crate::{Error, Event, Result, ServerState};

/// How long to wait for a host to answer after starting it.
const READY_TIMEOUT: Duration = Duration::from_secs(120);
/// How long after its last linked server stops a host stops.
const RELEASE_AFTER: Duration = Duration::from_secs(5 * 60);
/// How long a running host may take to answer before it's reported as failing.
const RUNNING_ANSWER_TIMEOUT: Duration = Duration::from_secs(30);
/// The most a whole start may take (pulling the image the first time included).
const START_LIMIT: Duration = Duration::from_secs(10 * 60);
/// The most one "do you answer?" check, and one admin command, may take.
const ANSWER_LIMIT: Duration = Duration::from_secs(10);
const ADMIN_LIMIT: Duration = Duration::from_secs(120);
/// How long to wait for a container engine Raptr started.
const ENGINE_TIMEOUT: Duration = Duration::from_secs(90);

/// A short, stable hash of the data folder: keeps each data folder's containers,
/// volumes and networks apart. A folder moved from an older default place keeps the
/// one it had (noted in `version.toml`).
pub fn scope(paths: &Paths) -> String {
    if let Some(kept) = crate::storage::version::docker_scope(paths.root()) {
        return kept;
    }
    let root = std::fs::canonicalize(paths.root()).unwrap_or_else(|_| paths.root().to_path_buf());
    hex::encode(&Sha256::digest(root.to_string_lossy().as_bytes())[..4])
}

/// The name of a host's container, volume and network.
pub fn docker_name(paths: &Paths, host: &str) -> String {
    format!("raptr-db-{}-{host}", scope(paths))
}

/// The volume holding a host's data: named like its container, or (after a major move)
/// its own.
pub fn volume_of(paths: &Paths, host: &DbHost) -> String {
    host.volume
        .clone()
        .unwrap_or_else(|| docker_name(paths, &host.id))
}

/// The image a host runs (pinned by digest).
pub(crate) fn image_of(host: &DbHost) -> String {
    if host.image.is_empty() {
        engines::spec(host.engine).image.to_string()
    } else {
        host.image.clone()
    }
}

/// The name container servers reach a host by, on its network.
pub fn alias(host: &str) -> String {
    format!("db-{host}")
}

pub(crate) fn labels(paths: &Paths, host: &str) -> HashMap<String, String> {
    HashMap::from([
        ("raptr.db".to_string(), host.to_string()),
        ("raptr.data".to_string(), scope(paths)),
    ])
}

/// The key its admin password is saved under.
pub(crate) fn admin_key(host: &str) -> String {
    format!("admin:{host}")
}

/// The first port from `first` that isn't `taken` (by other hosts) and is `free`.
pub(crate) fn pick_port(first: u16, taken: &[u16], free: impl Fn(u16) -> bool) -> Option<u16> {
    port_range(first).find(|p| !taken.contains(p) && free(*p))
}

/// The ports searched from `first`: up to 1000, stopping short of the next engine's
/// range (PostgreSQL's 15432+ would otherwise reach Valkey's 16379), so no two engines'
/// hosts are ever given ports from each other's ranges.
pub(crate) fn port_range(first: u16) -> std::ops::Range<u16> {
    let end = [
        super::DbEngine::Mariadb,
        super::DbEngine::Mysql,
        super::DbEngine::Postgres,
        super::DbEngine::Valkey,
        super::DbEngine::Mongodb,
    ]
    .into_iter()
    .map(|e| engines::spec(e).first_port)
    .chain([super::reach::first_tls_port()])
    .filter(|p| *p > first)
    .fold(first.saturating_add(1000), u16::min);
    first..end
}

fn unknown(host: &str) -> Error {
    Error::InvalidState(format!("There's no database host called {host}."))
}

pub(crate) fn host(inner: &Inner, id: &str) -> Result<DbHost> {
    inner
        .dbs
        .snapshot()
        .host(id)
        .cloned()
        .ok_or_else(|| unknown(id))
}

fn set_live(inner: &Inner, host: &str, state: HostState, error: Option<String>) {
    let before = inner.dbs.live(host).state;
    inner.dbs.set_live(host, state, error.clone());
    super::alerts::on_state(inner, host, before, state, error.as_deref());
    // Raptr listens for other computers only while the host runs.
    super::reach::sync(inner, host);
    inner.emit(Event::DbHostState {
        id: host.to_string(),
        state,
        error,
    });
    inner.emit(Event::DatabasesChanged);
}

// Starting and stopping with servers -------------------------------------------------

/// Starts `host` if it isn't running (and the container engine, where Raptr can start
/// it), and waits until it answers: up to 2 minutes, saying what it's waiting for in
/// `say`. An error says why in words a person can act on ("Docker isn't running, and
/// LuckPerms' database needs it").
pub(crate) async fn ensure_running(
    inner: &Arc<Inner>,
    host: &str,
    say: &(dyn Fn(String) + Send + Sync),
) -> Result<()> {
    let lock = inner.dbs.host_lock(host);
    let _one = lock.lock().await;
    start_locked(inner, host, say).await
}

/// A server linked to `host` stopped: stop the host a few minutes later if no linked
/// server is running by then and it isn't "keep running".
pub(crate) fn release(inner: &Arc<Inner>, host: &str) {
    let generation = bump(&inner.paths, host);
    let (inner, host) = (inner.clone(), host.to_string());
    inner.rt.clone().spawn(async move {
        tokio::time::sleep(RELEASE_AFTER).await;
        if current(&inner.paths, &host) != generation || !unused(&inner, &host) {
            return;
        }
        let lock = inner.dbs.host_lock(&host);
        let _one = lock.lock().await;
        // A start may have come in while waiting for the lock.
        if current(&inner.paths, &host) == generation && unused(&inner, &host) {
            let _ = stop_locked(&inner, &host).await;
        }
    });
}

/// The network one container server shares with `host` and nothing else, so servers
/// linked to the same host can't reach each other through it.
pub(crate) fn network_of(inner: &Inner, host: &str, server: &str) -> String {
    format!("{}-{server}", docker_name(&inner.paths, host))
}

/// The servers linked to one of `host`'s databases, each once.
pub(crate) fn servers_of(inner: &Inner, host: &str) -> Vec<String> {
    let state = inner.dbs.snapshot();
    let mut servers: Vec<String> = Vec::new();
    for l in &state.links {
        if state.database(&l.database).is_some_and(|d| d.host == host)
            && !servers.contains(&l.server)
        {
            servers.push(l.server.clone());
        }
    }
    servers
}

/// Of `servers`, those running (or starting or stopping), for "stop them first".
pub(crate) fn running_of(inner: &Inner, servers: &[String]) -> Vec<String> {
    servers
        .iter()
        .filter(|s| {
            inner
                .state(s)
                .is_ok_and(|st| st.can_kill() || st == ServerState::Installing)
        })
        .map(|s| inner.config(s).map_or_else(|_| s.clone(), |c| c.name))
        .collect()
}

/// An error naming the running servers that use the database, when there are any:
/// "Stop Survival and Lobby first, then restore the backup."
pub(crate) fn require_stopped(running: &[String], then: &str) -> Result<()> {
    let names = match running {
        [] => return Ok(()),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    Err(Error::InvalidState(format!(
        "Stop {names} first (they use this database), then {then}."
    )))
}

/// Makes the network `server` (in a container) reaches the running `host` on, with the
/// host on it as `db-<host>`. Its name, for the server's container to join.
pub(crate) async fn join(inner: &Inner, host: &str, server: &str) -> Result<String> {
    let docker = docker::connect().await?;
    let network = network_of(inner, host, server);
    let mut labels = labels(&inner.paths, host);
    labels.insert("raptr.server".into(), server.to_string());
    db::ensure_network(&docker, &network, &labels).await?;
    db::connect(
        &docker,
        &network,
        &docker_name(&inner.paths, host),
        &alias(host),
    )
    .await?;
    Ok(network)
}

/// Puts the host's new container on the networks of its linked container servers that
/// have one already (made by [`join`] at their start).
async fn join_pairs(inner: &Inner, docker: &Docker, host: &str) {
    let name = docker_name(&inner.paths, host);
    for server in servers_of(inner, host) {
        let network = network_of(inner, host, &server);
        if db::network_exists(docker, &network).await
            && let Err(e) = db::connect(docker, &network, &name, &alias(host)).await
        {
            tracing::warn!("{e}");
        }
    }
}

/// `server` no longer uses any database in `host`: their shared network goes (in the
/// background; nothing to do without a container engine).
pub(crate) fn leave(inner: &Arc<Inner>, host: &str, server: &str) {
    if servers_of(inner, host).iter().any(|s| s == server) {
        return;
    }
    let network = network_of(inner, host, server);
    inner.rt.spawn(async move {
        if let Ok(docker) = docker::connect().await {
            db::remove_network(&docker, &network).await;
        }
    });
}

/// The host's port or password changed: what holds them (plugin files Raptr wrote)
/// needs rewriting. Servers read them afresh at their next start.
pub(crate) fn connection_changed(inner: &Arc<Inner>, host: &str) {
    let databases: Vec<String> = inner
        .dbs
        .snapshot()
        .databases
        .iter()
        .filter(|d| d.host == host)
        .map(|d| d.id.clone())
        .collect();
    for db in databases {
        let rewritten = super::plugins::rewrite(inner, &db, |server| {
            super::api::connection(inner, &db, Some(server))
        });
        if let Err(e) = rewritten {
            tracing::warn!("couldn't update plugin settings for the database {db}: {e}");
        }
    }
    crate::server::blueprint_databases::refill(inner, host);
}

/// Pending stops per host (by container name, so per data folder): a start or a newer
/// release makes an older pending stop do nothing.
static GENERATIONS: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);

fn bump(paths: &Paths, host: &str) -> u64 {
    let mut map = GENERATIONS.lock().unwrap_or_else(|e| e.into_inner());
    let n = map
        .get_or_insert_with(HashMap::new)
        .entry(docker_name(paths, host))
        .or_insert(0);
    *n += 1;
    *n
}

fn current(paths: &Paths, host: &str) -> u64 {
    GENERATIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(&docker_name(paths, host)).copied())
        .unwrap_or(0)
}

/// Work in a host that doesn't hold its lock (the browser's queries), per host (by
/// container name): while any runs, the host isn't stopped for being unused.
static BUSY: Mutex<Option<HashMap<String, usize>>> = Mutex::new(None);

/// Marks the host busy until dropped (see [`BUSY`]).
pub(crate) struct Busy(String);

impl Busy {
    pub(crate) fn new(paths: &Paths, host: &str) -> Busy {
        let key = docker_name(paths, host);
        *BUSY
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .entry(key.clone())
            .or_insert(0) += 1;
        Busy(key)
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        let mut map = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(map) = map.as_mut()
            && let Some(n) = map.get_mut(&self.0)
        {
            *n = n.saturating_sub(1);
            if *n == 0 {
                map.remove(&self.0);
            }
        }
    }
}

fn busy(paths: &Paths, host: &str) -> bool {
    BUSY.lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|m| m.get(&docker_name(paths, host)).is_some_and(|n| *n > 0))
}

/// Whether the host may stop: it runs, isn't "keep running", isn't open to other
/// computers, has no browser query running, and no server linked to one of its
/// databases is starting or running.
fn unused(inner: &Inner, host: &str) -> bool {
    let state = inner.dbs.snapshot();
    let Some(h) = state.host(host) else {
        return false;
    };
    if h.keep_running
        || h.reach.is_open()
        || busy(&inner.paths, host)
        || inner.dbs.live(host).state != HostState::Running
    {
        return false;
    }
    !state.links.iter().any(|l| {
        state.database(&l.database).is_some_and(|d| d.host == host)
            && inner
                .state(&l.server)
                .is_ok_and(|s| matches!(s, ServerState::Starting | ServerState::Running))
    })
}

// The container engine ----------------------------------------------------------------

/// Connects to the container engine, starting it first where Raptr knows how (OrbStack,
/// Docker Desktop). The error says what's wrong and what to do.
async fn connect(name: &str, say: &(dyn Fn(String) + Send + Sync)) -> Result<Docker> {
    if let Ok(d) = docker::connect().await {
        return Ok(d);
    }
    let needs = |e: Error| {
        Error::Other(format!(
            "No container engine is running, and the database host {name} needs one. {e}"
        ))
    };
    let Some(app) = start_engine().await else {
        return Err(needs(docker::connect().await.err().unwrap_or_else(|| {
            Error::Other("Start your container engine and try again.".into())
        })));
    };
    say(format!("Starting {app} for {name}…"));
    let deadline = Instant::now() + ENGINE_TIMEOUT;
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        match docker::connect().await {
            Ok(d) => return Ok(d),
            Err(e) if Instant::now() > deadline => {
                return Err(needs(Error::Other(format!(
                    "Raptr started {app}, but it didn't answer within {} seconds. {e}",
                    ENGINE_TIMEOUT.as_secs()
                ))));
            }
            Err(_) => {}
        }
    }
}

/// Starts an installed container engine app; its name when it could. Bounded: a command
/// that hangs is given up on.
async fn start_engine() -> Option<&'static str> {
    use tokio::process::Command;
    let run = |program: &'static str, args: &'static [&'static str]| async move {
        let child = Command::new(program).args(args).kill_on_drop(true).status();
        matches!(
            tokio::time::timeout(Duration::from_secs(60), child).await,
            Ok(Ok(status)) if status.success()
        )
    };
    if cfg!(target_os = "macos") {
        if std::path::Path::new("/Applications/OrbStack.app").exists() {
            if run("orb", &["start"]).await || run("open", &["-a", "OrbStack"]).await {
                return Some("OrbStack");
            }
        } else if std::path::Path::new("/Applications/Docker.app").exists()
            && run("open", &["-a", "Docker"]).await
        {
            return Some("Docker Desktop");
        }
    } else if cfg!(windows) {
        let exe = std::env::var_os("ProgramFiles")
            .map(std::path::PathBuf::from)?
            .join("Docker/Docker/Docker Desktop.exe");
        if exe.exists() && Command::new(&exe).spawn().is_ok() {
            return Some("Docker Desktop");
        }
    }
    None
}

// Start and stop ------------------------------------------------------------------------

/// How a start may treat the host's volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Setup {
    /// Its own volume, or a first setup into a new one.
    Normal,
    /// Its data is gone and a backup is going in: a new volume may be set up, but only
    /// where none is (never over one that's there).
    Fresh,
    /// The volume there now is to be kept as the host's data, whatever its mark.
    Keep,
}

/// [`ensure_running`] for a caller holding the host's lock.
pub(crate) async fn start_locked(
    inner: &Arc<Inner>,
    id: &str,
    say: &(dyn Fn(String) + Send + Sync),
) -> Result<()> {
    start_with(inner, id, say, Setup::Normal).await
}

/// [`start_locked`], treating the volume as `setup` says. Bounded as a whole. A patch
/// update that was cut short is picked up first, so the host never runs an image that
/// wasn't checked (not for a volume set up afresh, which no image has run on).
pub(crate) async fn start_with(
    inner: &Arc<Inner>,
    id: &str,
    say: &(dyn Fn(String) + Send + Sync),
    setup: Setup,
) -> Result<()> {
    if setup != Setup::Fresh && super::updates::cut_short(inner, id) {
        let name = host(inner, id).map_or_else(|_| id.to_string(), |h| h.name);
        say(format!("Finishing an update of {name} that was cut short…"));
        super::updates::resume_patch(inner, id).await?;
    }
    start_now(inner, id, say, setup).await
}

/// [`start_with`] without looking for an update cut short: for the update itself, a
/// restore (which puts the backup from before it in) and a host's final backup.
pub(crate) async fn start_now(
    inner: &Arc<Inner>,
    id: &str,
    say: &(dyn Fn(String) + Send + Sync),
    setup: Setup,
) -> Result<()> {
    match tokio::time::timeout(START_LIMIT, start_inner(inner, id, say, setup)).await {
        Ok(result) => result,
        Err(_) => {
            let e = Error::Other(format!(
                "{id} didn't come up within {} minutes. See its logs, and try again.",
                START_LIMIT.as_secs() / 60
            ));
            set_live(inner, id, HostState::Failed, Some(e.to_string()));
            Err(e)
        }
    }
}

async fn start_inner(
    inner: &Arc<Inner>,
    id: &str,
    say: &(dyn Fn(String) + Send + Sync),
    setup: Setup,
) -> Result<()> {
    bump(&inner.paths, id);
    let host = host(inner, id)?;
    let docker = match connect(&host.name, say).await {
        Ok(d) => d,
        Err(e) => {
            set_live(inner, id, HostState::NoEngine, Some(e.to_string()));
            return Err(e);
        }
    };
    let name = docker_name(&inner.paths, id);
    if setup == Setup::Normal && docker::is_running(&docker, &name).await {
        // Already running: give it time to answer, but never replace it for not answering.
        let users = file_users(inner, &host)?;
        let auth = auth_of(&users);
        let ready =
            wait_until_ready(&docker, &host, &name, say, RUNNING_ANSWER_TIMEOUT, auth).await;
        return match ready {
            Ok(()) => {
                let tls = db::label_of(&docker, &name, super::reach::TLS_LABEL).await;
                inner.dbs.set_tls(id, tls.is_some());
                if host.data_gone {
                    set_data_gone(inner, id, false)?;
                }
                if inner.dbs.live(id).state != HostState::Running {
                    set_live(inner, id, HostState::Running, None);
                }
                Ok(())
            }
            Err(e) => {
                let e = Error::Other(format!(
                    "{e} It's running but not answering: restart it, or see its logs."
                ));
                set_live(inner, id, HostState::Failed, Some(e.to_string()));
                Err(e)
            }
        };
    }
    set_live(inner, id, HostState::Starting, None);
    match start_container(inner, &docker, &host, say, setup).await {
        Ok(()) => {
            set_live(inner, id, HostState::Running, None);
            let _ = refresh_sizes(inner, id).await;
            Ok(())
        }
        Err(e) => {
            if inner.dbs.live(id).state != HostState::DataGone {
                set_live(inner, id, HostState::Failed, Some(e.to_string()));
            }
            Err(e)
        }
    }
}

fn set_data_gone(inner: &Inner, id: &str, gone: bool) -> Result<()> {
    inner.dbs.modify(&inner.paths, |s| {
        if let Some(h) = s.hosts.iter_mut().find(|h| h.id == id) {
            h.data_gone = gone;
        }
        Ok(())
    })
}

/// The users a host's engine reads from a file Raptr writes (Valkey's), with their
/// passwords: its databases'. Empty for the other engines.
pub(crate) fn file_users(inner: &Inner, host: &DbHost) -> Result<Vec<(String, String)>> {
    if !engines::users_in_file(host.engine) {
        return Ok(Vec::new());
    }
    let state = inner.dbs.snapshot();
    let mut users = Vec::new();
    for d in state.databases.iter().filter(|d| d.host == host.id) {
        let password = secrets::require(&inner.paths, &super::dumps::password_key(&d.id))?;
        users.push((d.user.clone(), password));
    }
    Ok(users)
}

/// Who Raptr's own commands sign in as, where the engine has no admin (Valkey: its
/// database's user, when it has one).
fn auth_of(users: &[(String, String)]) -> Option<(&str, &str)> {
    users.first().map(|(u, p)| (u.as_str(), p.as_str()))
}

/// What a host whose data is gone says.
pub(crate) fn gone_message(host: &DbHost, why: &str) -> String {
    format!(
        "The data of {} is gone: {why}. Restore its newest backup to get it back.",
        host.name
    )
}

/// Marks the host's data gone (saved) and stops it from starting. Removes only the
/// container just made to look at the volume; the volume stays as it is.
async fn data_gone(inner: &Inner, docker: &Docker, host: &DbHost, why: &str) -> Error {
    docker::remove(docker, &docker_name(&inner.paths, &host.id)).await;
    let message = gone_message(host, why);
    if let Err(e) = set_data_gone(inner, &host.id, true) {
        tracing::warn!("couldn't save that {}'s data is gone: {e}", host.id);
    }
    set_live(inner, &host.id, HostState::DataGone, Some(message.clone()));
    Error::InvalidState(message)
}

/// What the volume there now holds, read through a container made (not started) on it.
async fn volume_holds(
    docker: &Docker,
    name: &str,
    spec: &engines::EngineSpec,
) -> Result<(Option<String>, bool)> {
    let data_dir = spec.data_dir;
    let mark = db::read_file(docker, name, &format!("{data_dir}/{}", engines::MARK_FILE))
        .await?
        .map(|f| String::from_utf8_lossy(&f).trim().to_string());
    // A small file every data folder of the engine has.
    let data = db::read_file(docker, name, &format!("{data_dir}/{}", spec.data_file))
        .await?
        .is_some();
    Ok((mark, data))
}

#[allow(clippy::too_many_lines)]
async fn start_container(
    inner: &Arc<Inner>,
    docker: &Docker,
    host: &DbHost,
    say: &(dyn Fn(String) + Send + Sync),
    setup: Setup,
) -> Result<()> {
    let paths = &inner.paths;
    let spec = engines::spec(host.engine);
    let name = docker_name(paths, &host.id);
    let volume = volume_of(paths, host);
    let image = image_of(host);
    let labels = labels(paths, &host.id);
    let exists = db::volume_exists(docker, &volume).await?;
    if setup == Setup::Keep && !exists {
        return Err(Error::InvalidState(format!(
            "There's no volume of {} to keep. Restore a backup instead.",
            host.name
        )));
    }

    // Lost data is found before anything is pulled or made.
    if host.volume_mark.is_some() && !exists && setup != Setup::Fresh {
        return Err(data_gone(
            inner,
            docker,
            host,
            "the container engine no longer has its volume (it was reset, or another engine \
             is in use)",
        )
        .await);
    }
    let password = secrets::require(paths, &admin_key(&host.id))?;
    docker::ensure_image(docker, &image, None, docker::Pull::IfMissing, say).await?;
    db::ensure_network(docker, &name, &labels).await?;
    // The old container goes first: it holds the volume, and its port. (It isn't running:
    // a running one is never replaced.)
    docker::remove(docker, &name).await;
    let mut port = checked_port(inner, host, say, &[])?;

    // Set up afresh only in a volume this attempt makes, or one Raptr's own unfinished
    // setup made; never over one that may hold data.
    let mut made_now = false;
    if !exists {
        db::create_volume(docker, &volume, &labels).await?;
        made_now = true;
    }
    // TLS once the host has its CA (it was opened to other computers): a new
    // certificate at every start, offered to every client, required by none.
    let tls = super::reach::StartTls::for_start(inner, host)?;
    let mut cmd = engines::server_args(host.engine, host.memory_mb);
    let mut container_labels = labels.clone();
    if tls.is_some() {
        cmd.extend(engines::tls_args(host.engine));
        container_labels.insert(super::reach::TLS_LABEL.into(), "1".into());
    }
    let make = |init: bool, port: u16, tls_port: Option<u16>| DbContainer {
        name: name.clone(),
        image: image.clone(),
        labels: container_labels.clone(),
        env: engines::env(host.engine, init),
        cmd: engines::container_cmd(host.engine, cmd.clone()),
        volume: volume.clone(),
        data_dir: spec.data_dir.to_string(),
        network: name.clone(),
        alias: alias(&host.id),
        port: spec.port,
        host_port: port,
        extra_ports: tls_port
            .map(|p| vec![(engines::VALKEY_TLS_PORT, p)])
            .unwrap_or_default(),
        memory_mb: u64::from(host.memory_mb),
        stop_timeout_secs: i64::from(spec.stop_timeout_secs),
    };
    let mut init = made_now;
    if !made_now {
        // Look at what's in it through a container that doesn't start.
        db::create(docker, &make(false, port, None)).await?;
        let (mark, data) = volume_holds(docker, &name, &spec).await?;
        let unfinished = mark.is_some() && mark == host.setup_mark;
        match (&host.volume_mark, setup) {
            (_, Setup::Keep) if mark.is_some() || data => {
                // Kept as it is: its mark (or a new one) becomes the host's below.
            }
            (Some(want), _) if mark.as_ref() == Some(want) => {}
            (Some(_), _) => {
                return Err(data_gone(
                    inner,
                    docker,
                    host,
                    &format!(
                        "its volume was replaced by an empty or different one. If that's the \
                         data it had, choose Keep it; to restore a backup instead, remove the \
                         volume first (docker volume rm {volume})"
                    ),
                )
                .await);
            }
            (None, _) if unfinished && !data => {
                // Raptr's own setup that never got going: nothing in it to keep.
                docker::remove(docker, &name).await;
                db::remove_volume(docker, &volume).await?;
                db::create_volume(docker, &volume, &labels).await?;
                made_now = true;
                init = true;
            }
            (None, _) if mark.is_none() && !data => init = true,
            (None, _) => {
                docker::remove(docker, &name).await;
                return Err(Error::InvalidState(format!(
                    "A volume called {volume} is already there and holds data Raptr didn't set \
                     up for {}. Choose Keep it to use it as this host's data, or remove it \
                     (docker volume rm {volume}) to set the host up afresh.",
                    host.name
                )));
            }
        }
    }

    let result = async {
        let mark = if init || (setup == Setup::Keep && !made_now) {
            Some(new_mark())
        } else {
            None
        };
        if init {
            // Remembered first, so a setup cut short can be told from data later.
            let m = mark.clone();
            inner.dbs.modify(paths, |s| {
                if let Some(h) = s.hosts.iter_mut().find(|h| h.id == host.id) {
                    h.setup_mark = m;
                }
                Ok(())
            })?;
        }
        if let Some(mark) = &mark {
            // Into the volume, through a container that doesn't start.
            db::create(docker, &make(false, port, None)).await?;
            db::put_files(
                docker,
                &name,
                spec.data_dir,
                None,
                &[(engines::MARK_FILE, mark.as_bytes(), 0o644)],
            )
            .await?;
        }
        let secret_files = engines::secret_files(host.engine, &password, init);
        let secret_files: Vec<(&str, &[u8], u32)> = secret_files
            .iter()
            .map(|(f, content)| (*f, content.as_bytes(), 0o600))
            .collect();
        let users = file_users(inner, host)?;
        let readers = super::browse::readers::file_readers(inner, host)?;
        let config_files = engines::config_files(host.engine, &users, &readers);
        let secrets_dir = engines::SECRETS_DIR.trim_start_matches('/');
        let (parent, sub) = secrets_dir.rsplit_once('/').unwrap_or(("", secrets_dir));
        let mut tried = Vec::new();
        let mut tried_tls = Vec::new();
        loop {
            // Valkey's TLS has a port of its own, on 127.0.0.1 too.
            let tls_port = match &tls {
                Some(_) if host.engine == super::DbEngine::Valkey => {
                    let mut avoid = tried_tls.clone();
                    avoid.push(port);
                    Some(super::reach::tls_port(inner, host, &avoid)?)
                }
                _ => None,
            };
            db::create(docker, &make(init, port, tls_port)).await?;
            if let Some(tls) = &tls {
                let files = tls.files_for(host.engine);
                let files: Vec<(&str, &[u8], u32)> =
                    files.iter().map(|(f, b, m)| (*f, &b[..], *m)).collect();
                db::put_owned_files(docker, &name, engines::TLS_DIR, engines::ENGINE_UID, &files)
                    .await?;
            }
            if !secret_files.is_empty() {
                db::put_files(
                    docker,
                    &name,
                    &format!("/{parent}"),
                    Some(sub),
                    &secret_files,
                )
                .await?;
            }
            put_config(docker, &name, &config_files).await?;
            join_pairs(inner, docker, &host.id).await;
            match db::start(docker, &name).await {
                Ok(()) => break,
                // Taken between the check and the start (another program, or another
                // host starting at the same moment): another port.
                Err(e) if tried.len() < 3 && port_clash(&e) => {
                    docker::remove(docker, &name).await;
                    tried.push(port);
                    tried_tls.extend(tls_port);
                    port = checked_port(inner, host, say, &tried)?;
                }
                Err(e) => return Err(e),
            }
        }
        wait_until_ready(docker, host, &name, say, READY_TIMEOUT, auth_of(&users)).await?;
        inner.dbs.set_tls(&host.id, tls.is_some());
        // Only now is the volume the host's.
        inner.dbs.modify(paths, |s| {
            if let Some(h) = s.hosts.iter_mut().find(|h| h.id == host.id) {
                if let Some(mark) = mark {
                    h.volume_mark = Some(mark);
                }
                h.setup_mark = None;
                h.data_gone = false;
            }
            Ok(())
        })
    }
    .await;
    if result.is_err() && made_now {
        // Made in this attempt and never set up: nothing in it to keep.
        docker::remove(docker, &name).await;
        let _ = db::remove_volume(docker, &volume).await;
        let _ = inner.dbs.modify(paths, |s| {
            if let Some(h) = s.hosts.iter_mut().find(|h| h.id == host.id) {
                h.setup_mark = None;
            }
            Ok(())
        });
    }
    result
}

/// Puts the engine's settings files ([`engines::config_files`]) in the container.
async fn put_config(docker: &Docker, name: &str, files: &[(&str, String)]) -> Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    let files: Vec<(&str, &[u8], u32)> = files
        .iter()
        .map(|(f, content)| (*f, content.as_bytes(), 0o644))
        .collect();
    db::put_files(docker, name, engines::CONFIG_DIR, None, &files).await
}

/// For what an engine reads only as it starts (Valkey's users, a dump put back): stops
/// the running host, puts its settings for `users` and `data` (into its data folder) in
/// its container, starts it again and waits until it answers. The caller holds its lock.
pub(crate) async fn restart_with(
    inner: &Inner,
    host: &DbHost,
    users: &[(String, String)],
    data: &[(&str, &[u8])],
) -> Result<()> {
    let docker = docker::connect().await?;
    let name = docker_name(&inner.paths, &host.id);
    let spec = engines::spec(host.engine);
    db::stop(&docker, &name, spec.stop_timeout_secs).await?;
    let readers = super::browse::readers::file_readers(inner, host)?;
    put_config(
        &docker,
        &name,
        &engines::config_files(host.engine, users, &readers),
    )
    .await?;
    if !data.is_empty() {
        let files: Vec<(&str, &[u8], u32)> = data.iter().map(|(f, b)| (*f, *b, 0o644)).collect();
        db::put_files(&docker, &name, spec.data_dir, None, &files).await?;
    }
    db::start(&docker, &name).await?;
    wait_until_ready(&docker, host, &name, &|_| {}, READY_TIMEOUT, auth_of(users)).await
}

/// Puts the host's users file (Valkey's) in its running container for `users` and its
/// read-only users, and has it read the file again at once (`ACL LOAD`), so nothing
/// restarts and the file is what its next start reads. A host started before its users
/// could do that restarts instead, which needs the servers using it stopped (`then`:
/// what that's for). Raptr signs in as `before` (the users as the running host knows
/// them). The caller holds its lock and has started it.
pub(crate) async fn reload_users(
    inner: &Inner,
    host: &DbHost,
    users: &[(String, String)],
    before: &[(String, String)],
    then: &str,
) -> Result<()> {
    let docker = docker::connect().await?;
    let name = docker_name(&inner.paths, &host.id);
    let readers = super::browse::readers::file_readers(inner, host)?;
    put_config(
        &docker,
        &name,
        &engines::config_files(host.engine, users, &readers),
    )
    .await?;
    match admin_sql_as(inner, host, "ACL LOAD\n", &[], before).await {
        Ok(_) => Ok(()),
        // Users from before they could (`NOPERM`), or none to sign in as yet.
        Err(e) if e.to_string().contains("NOPERM") || before.is_empty() => {
            require_stopped(&running_of(inner, &servers_of(inner, &host.id)), then)?;
            restart_with(inner, host, users, &[]).await
        }
        Err(e) => Err(e),
    }
}

fn new_mark() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("the system has a random number source");
    hex::encode(bytes)
}

/// The host's port if it's still free, else the next free one (saved, and plugins'
/// settings rewritten).
fn checked_port(
    inner: &Arc<Inner>,
    host: &DbHost,
    say: &(dyn Fn(String) + Send + Sync),
    avoid: &[u16],
) -> Result<u16> {
    let state = inner.dbs.snapshot();
    let current = state.host(&host.id).map_or(host.port, |h| h.port);
    let host = &DbHost {
        port: current,
        ..host.clone()
    };
    let mut others: Vec<u16> = state
        .hosts
        .iter()
        .filter(|h| h.id != host.id)
        .map(|h| h.port)
        .collect();
    others.extend_from_slice(avoid);
    if !others.contains(&host.port) && db::port_free(host.port) {
        return Ok(host.port);
    }
    let mut taken = others;
    taken.push(host.port);
    let first = engines::spec(host.engine).first_port;
    let port = pick_port(first, &taken, db::port_free).ok_or_else(|| {
        Error::Other(format!(
            "Port {} for {} is taken, and so is every port Raptr could move it to.",
            host.port, host.name
        ))
    })?;
    inner.dbs.modify(&inner.paths, |s| {
        if let Some(h) = s.hosts.iter_mut().find(|h| h.id == host.id) {
            h.port = port;
        }
        Ok(())
    })?;
    let message = format!(
        "Port {} is in use by another program, so {} moved to port {port}.",
        host.port, host.name
    );
    tracing::info!("{message}");
    say(message);
    connection_changed(inner, &host.id);
    inner.emit(Event::DatabasesChanged);
    Ok(port)
}

/// Whether starting failed because its port was taken meanwhile.
fn port_clash(e: &Error) -> bool {
    let text = e.to_string();
    text.contains("port is already allocated") || text.contains("address already in use")
}

/// Whether the host takes connections (not just the setup's private start).
pub(crate) async fn answers(
    docker: &Docker,
    name: &str,
    engine: super::DbEngine,
    auth: Option<(&str, &str)>,
) -> bool {
    let input = engines::admin_input(engine, auth, engines::ready_sql(engine));
    db::exec_within(
        ANSWER_LIMIT,
        docker,
        name,
        &engines::admin_command(engine),
        Input::Bytes(input.as_bytes()),
        Output::Keep,
    )
    .await
    .is_ok_and(|out| out.ok() && engines::is_ready(engine, auth.is_some(), &out.stdout_text()))
}

/// Waits up to `limit` for the host to answer, asking again every second.
async fn wait_until_ready(
    docker: &Docker,
    host: &DbHost,
    name: &str,
    say: &(dyn Fn(String) + Send + Sync),
    limit: Duration,
    auth: Option<(&str, &str)>,
) -> Result<()> {
    let started = Instant::now();
    let mut said = false;
    loop {
        match db::status(docker, name).await {
            Some((true, _)) => {
                if answers(docker, name, host.engine, auth).await {
                    return Ok(());
                }
            }
            // Docker is restarting it after a crash: keep waiting.
            Some((false, true)) => {}
            _ => return Err(stopped_error(docker, host, name, "while starting").await),
        }
        if started.elapsed() > limit {
            return Err(Error::Other(format!(
                "{} didn't answer within {} seconds.",
                host.name,
                limit.as_secs()
            )));
        }
        if !said && started.elapsed() > Duration::from_secs(3) {
            say(format!("Waiting for {} to answer…", host.name));
            said = true;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// "MariaDB stopped while starting: <its last error line>".
async fn stopped_error(docker: &Docker, host: &DbHost, name: &str, when: &str) -> Error {
    let lines = db::logs(docker, name, 30).await.unwrap_or_default();
    let errors: Vec<&String> = lines
        .iter()
        .filter(|l| l.contains("[ERROR]") || l.contains("error"))
        .collect();
    let last = errors
        .last()
        .copied()
        .or(lines.last())
        .map(|l| format!(": {l}"));
    Error::Other(format!(
        "{} stopped {when}{}",
        host.name,
        last.unwrap_or_default()
    ))
}

/// Stops `host`; the caller holds its lock. A host whose data is gone stays so.
pub(crate) async fn stop_locked(inner: &Arc<Inner>, id: &str) -> Result<()> {
    bump(&inner.paths, id);
    let docker = docker::connect().await?;
    let name = docker_name(&inner.paths, id);
    let gone = inner.dbs.live(id).state == HostState::DataGone
        || host(inner, id).is_ok_and(|h| h.data_gone);
    if docker::is_running(&docker, &name).await {
        set_live(inner, id, HostState::Stopping, None);
        let timeout = host(inner, id).map_or(60, |h| engines::spec(h.engine).stop_timeout_secs);
        if let Err(e) = db::stop(&docker, &name, timeout).await {
            set_live(inner, id, HostState::Failed, Some(e.to_string()));
            return Err(e);
        }
    }
    if !gone {
        set_live(inner, id, HostState::Stopped, None);
    }
    Ok(())
}

// Running SQL ----------------------------------------------------------------------------

/// Runs `sql` (Valkey: commands) as the admin in the running host; its output. `hide`
/// are passwords in the SQL, never repeated in an error.
pub(crate) async fn admin_sql(
    inner: &Inner,
    host: &DbHost,
    sql: &str,
    hide: &[&str],
) -> Result<String> {
    let users = file_users(inner, host)?;
    admin_sql_as(inner, host, sql, hide, &users).await
}

/// Runs the `KILL`s MariaDB's or MySQL's SQL printed (one a line), every one even when
/// an earlier connection has closed meanwhile (`Unknown thread id`): the client's
/// `--force` goes on past errors. Whatever's left is said in the log only.
pub(crate) async fn admin_kills(inner: &Inner, host: &DbHost, kills: &str) {
    if kills.trim().is_empty() {
        return;
    }
    let run = async {
        let docker = docker::connect().await?;
        let name = docker_name(&inner.paths, &host.id);
        let mut cmd = engines::admin_command(host.engine);
        cmd.push("--force".into());
        db::exec_within(
            ADMIN_LIMIT,
            &docker,
            &name,
            &cmd,
            Input::Bytes(kills.as_bytes()),
            Output::Keep,
        )
        .await
    };
    match run.await {
        Ok(out) if out.ok() || out.stderr.contains("1094") => {}
        Ok(out) => tracing::debug!("ending connections: {}", out.stderr.trim()),
        Err(e) => tracing::debug!("ending connections: {e}"),
    }
}

/// [`admin_sql`], signed in (Valkey) as the first of `users` rather than as the host's
/// users are saved now (a password that's being changed).
async fn admin_sql_as(
    inner: &Inner,
    host: &DbHost,
    sql: &str,
    hide: &[&str],
    users: &[(String, String)],
) -> Result<String> {
    let docker = docker::connect().await?;
    let name = docker_name(&inner.paths, &host.id);
    let auth = auth_of(users);
    let mut hide = hide.to_vec();
    hide.extend(auth.map(|(_, p)| p));
    let input = engines::admin_input(host.engine, auth, sql);
    let out = db::exec_within(
        ADMIN_LIMIT,
        &docker,
        &name,
        &engines::admin_command(host.engine),
        Input::Bytes(input.as_bytes()),
        Output::Keep,
    )
    .await?;
    let refused = |text: &str| {
        Error::Other(format!(
            "{} refused: {}",
            host.name,
            hidden(text.trim(), &hide)
        ))
    };
    if !out.ok() {
        return Err(refused(&out.stderr));
    }
    engines::admin_output(host.engine, auth.is_some(), &out.stdout_text()).map_err(|e| refused(&e))
}

/// `text` with each of `secrets` replaced.
pub(crate) fn hidden(text: &str, secrets: &[&str]) -> String {
    secrets
        .iter()
        .filter(|s| !s.is_empty())
        .fold(text.to_string(), |t, s| t.replace(s, "‹password hidden›"))
}

// Sizes --------------------------------------------------------------------------------

/// Each host's databases' sizes from the last time they were asked, so listing never
/// waits on the container engine. By container name.
static SIZES: Mutex<Option<HashMap<String, HashMap<String, u64>>>> = Mutex::new(None);

/// The sizes of a host's databases, as last seen.
pub(crate) fn sizes(paths: &Paths, host: &str) -> Option<HashMap<String, u64>> {
    SIZES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()?
        .get(&docker_name(paths, host))
        .cloned()
}

/// Asks the running host for its databases' sizes.
pub(crate) async fn refresh_sizes(inner: &Inner, id: &str) -> Result<()> {
    let host = host(inner, id)?;
    let state = inner.dbs.snapshot();
    let names: Vec<&str> = state
        .databases
        .iter()
        .filter(|d| d.host == id)
        .map(|d| d.name.as_str())
        .collect();
    let sizes = if names.is_empty() {
        HashMap::new()
    } else {
        let output = admin_sql(inner, &host, engines::sizes_sql(host.engine), &[]).await?;
        engines::parse_sizes(host.engine, &output, &names)
            .into_iter()
            .collect()
    };
    let before = SIZES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(docker_name(&inner.paths, id), sizes.clone());
    // Asked again and again while someone watches: tell only of a change.
    if before.as_ref() != Some(&sizes) {
        inner.emit(Event::DatabasesChanged);
    }
    Ok(())
}

/// Removes the host's container, volumes (with one kept for "Go back") and network.
pub(crate) async fn remove_all(inner: &Inner, docker: &Docker, id: &str) -> Result<()> {
    let name = docker_name(&inner.paths, id);
    docker::remove(docker, &name).await;
    if let Ok(h) = host(inner, id) {
        db::remove_volume(docker, &volume_of(&inner.paths, &h)).await?;
        if let Some(p) = &h.previous {
            let old = p.volume.clone().unwrap_or_else(|| name.clone());
            db::remove_volume(docker, &old).await?;
        }
    }
    db::remove_volume(docker, &name).await?;
    // Its own network and those it shares with servers.
    for network in db::networks_of(docker, &labels(&inner.paths, id)).await {
        db::remove_network(docker, &network).await;
    }
    db::remove_network(docker, &name).await;
    SIZES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .remove(&name);
    super::metrics::forget(inner, id);
    super::alerts::forget(inner, id);
    Ok(())
}

// At launch, and while running -----------------------------------------------------

/// At launch: each host's state as the container engine has it (without starting the
/// engine), and a stop scheduled for running hosts no server needs.
pub(crate) async fn reconcile(inner: &Arc<Inner>) {
    super::updates::finish_cut_short(inner).await;
    let state = inner.dbs.snapshot();
    let docker = docker::connect().await.ok();
    for h in &state.hosts {
        if h.data_gone {
            let why = "its volume was lost or replaced";
            inner
                .dbs
                .set_live(&h.id, HostState::DataGone, Some(gone_message(h, why)));
            continue;
        }
        let Some(docker) = &docker else { continue };
        let name = docker_name(&inner.paths, &h.id);
        if db::status(docker, &name)
            .await
            .is_some_and(|(running, _)| running)
        {
            let tls = db::label_of(docker, &name, super::reach::TLS_LABEL).await;
            inner.dbs.set_tls(&h.id, tls.is_some());
            inner.dbs.set_live(&h.id, HostState::Running, None);
            release(inner, &h.id);
        }
        super::reach::sync(inner, &h.id);
    }
    inner.emit(Event::DatabasesChanged);
}

/// Notices a host that stopped by itself (and that Docker gave up restarting).
pub(crate) async fn check_alive(inner: &Arc<Inner>) {
    let state = inner.dbs.snapshot();
    let mut docker = None;
    for h in &state.hosts {
        if inner.dbs.live(&h.id).state != HostState::Running {
            continue;
        }
        if docker.is_none() {
            docker = docker::connect().await.ok();
        }
        let Some(d) = &docker else {
            set_live(
                inner,
                &h.id,
                HostState::NoEngine,
                Some("The container engine stopped.".into()),
            );
            continue;
        };
        let name = docker_name(&inner.paths, &h.id);
        match db::status(d, &name).await {
            Some((true, _) | (false, true)) => {}
            _ => {
                // Not while a start or stop has it.
                let lock = inner.dbs.host_lock(&h.id);
                let Ok(_one) = lock.try_lock() else { continue };
                if inner.dbs.live(&h.id).state == HostState::Running {
                    let e = stopped_error(d, h, &name, "by itself").await;
                    set_live(inner, &h.id, HostState::Failed, Some(e.to_string()));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_in_use_are_never_stopped_for_being_unused() {
        let dir = tempfile::tempdir().unwrap();
        let core = crate::Core::new(Paths::at(dir.path().to_path_buf())).unwrap();
        let inner = &core.inner;
        inner
            .dbs
            .modify(&inner.paths, |s| {
                s.hosts.push(DbHost::test());
                Ok(())
            })
            .unwrap();
        // Stopped: nothing to stop.
        assert!(!unused(inner, "mariadb"));
        inner.dbs.set_live("mariadb", HostState::Running, None);
        assert!(unused(inner, "mariadb"));
        // A browser query is running in it.
        let busy = Busy::new(&inner.paths, "mariadb");
        let again = Busy::new(&inner.paths, "mariadb");
        assert!(!unused(inner, "mariadb"));
        drop(busy);
        assert!(!unused(inner, "mariadb"));
        drop(again);
        assert!(unused(inner, "mariadb"));
        // Open to other computers.
        inner
            .dbs
            .modify(&inner.paths, |s| {
                s.hosts[0].reach.mode = crate::databases::reach::ReachMode::Lan;
                s.hosts[0].reach.port = 33306;
                Ok(())
            })
            .unwrap();
        assert!(!unused(inner, "mariadb"));
    }

    #[test]
    fn ports_skip_what_is_taken() {
        assert_eq!(pick_port(13306, &[], |_| true), Some(13306));
        assert_eq!(pick_port(13306, &[13306, 13307], |_| true), Some(13308));
        assert_eq!(pick_port(13306, &[13307], |p| p != 13306), Some(13308));
        assert_eq!(pick_port(13306, &[], |_| false), None);
        // Never into the next engine's range.
        assert_eq!(port_range(15432), 15432..16379);
        assert_eq!(port_range(13306), 13306..14306);
        assert_eq!(port_range(19017), 19017..20017);
    }

    #[test]
    fn names_are_kept_apart_per_data_folder() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let (pa, pb) = (
            Paths::at(a.path().to_path_buf()),
            Paths::at(b.path().to_path_buf()),
        );
        assert_eq!(scope(&pa), scope(&pa));
        assert_ne!(scope(&pa), scope(&pb));
        assert_eq!(scope(&pa).len(), 8);
        assert_eq!(
            docker_name(&pa, "mariadb"),
            format!("raptr-db-{}-mariadb", scope(&pa))
        );
        assert_eq!(alias("mariadb-2"), "db-mariadb-2");
        assert!(require_stopped(&[], "x").is_ok());
        let e = require_stopped(&["A".into(), "B".into(), "C".into()], "restore the backup")
            .unwrap_err()
            .to_string();
        assert_eq!(
            e,
            "Stop A, B and C first (they use this database), then restore the backup."
        );
    }

    #[test]
    fn passwords_are_hidden_in_errors() {
        assert_eq!(
            hidden("near 'IDENTIFIED BY 'abc123'' at line 1", &["abc123"]),
            "near 'IDENTIFIED BY '‹password hidden›'' at line 1"
        );
    }
}

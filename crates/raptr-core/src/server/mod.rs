//! The engine's handle, [`Core`], and everything it does to a server: create, configure,
//! install, start and stop, with the state machine and the events the UI listens to.

mod addons;
pub mod blueprint;
pub(crate) mod blueprint_databases;
mod blueprint_git;
mod blueprint_version;
mod config;
mod create;
pub mod diagnose;
pub mod doctor;
pub mod export;
mod files;
pub mod game_mods;
pub mod game_worlds;
mod idle;
pub mod import;
mod install;
mod lifecycle;
pub(crate) use lifecycle::FROM_A_FILE;
pub mod memory;
mod network;
mod players;
mod presets;
mod state;
pub mod tools;
pub mod update;
pub mod worlds;

pub use worlds::Worlds;

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tokio::runtime::Runtime;

use crate::catalog::recipe::{self, Recipe};
use crate::model::{Players, Stats};
use crate::runtime::supervisor::{self, ProcessHandle};
use crate::runtime::{docker, stats};
use crate::storage::paths::Paths;
use crate::storage::store;
use crate::{Error, Event, Result, ServerConfig, ServerInfo, ServerState, USER_AGENT};

use install::find_orphan_containers;

pub(crate) use config::change_line;
pub use idle::STOP_WHEN_EMPTY_CHOICES;
pub(crate) use install::ensure_java;

/// The handle to Raptr's engine. Cheap to clone.
#[derive(Clone)]
pub struct Core {
    pub(crate) inner: Arc<Inner>,
    runtime: Arc<Runtime>,
    events: async_channel::Receiver<Event>,
}

/// What a spawned core task can return, so a panicked task can be reported as a value.
pub trait TaskOutput: Send + 'static {
    fn failed(error: Error) -> Self;
}

impl<T: Send + 'static> TaskOutput for Result<T> {
    fn failed(error: Error) -> Self {
        Err(error)
    }
}

impl TaskOutput for () {
    fn failed(error: Error) -> Self {
        tracing::error!("{error}");
    }
}

impl<T: Send + 'static> TaskOutput for Vec<T> {
    fn failed(error: Error) -> Self {
        tracing::error!("{error}");
        Vec::new()
    }
}

impl<T: Send + 'static> TaskOutput for Option<T> {
    fn failed(error: Error) -> Self {
        tracing::error!("{error}");
        None
    }
}

/// Past this many waiting events, console lines and stats are dropped (the UI has
/// stopped listening or is far behind).
const MAX_QUEUED_LOSSY: usize = 20_000;
/// The most events that wait at all. Past it, nobody is reading the stream (the desktop
/// app listens through the control server's tap instead), so new ones are dropped and
/// memory stays bounded. The room above [`MAX_QUEUED_LOSSY`] keeps state changes for a
/// reader that's only behind.
const MAX_QUEUED: usize = MAX_QUEUED_LOSSY + 2_000;

pub(crate) struct Inner {
    /// For spawning from any thread, including the UI's.
    pub(crate) rt: tokio::runtime::Handle,
    pub paths: Paths,
    pub http: reqwest::Client,
    recipes: std::sync::RwLock<Vec<Recipe>>,
    events: async_channel::Sender<Event>,
    /// Sees every event first (the control API's console buffers).
    tap: std::sync::RwLock<Option<EventTap>>,
    servers: Mutex<HashMap<String, Entry>>,
    /// Held while a server's settings are read, changed and saved (see
    /// [`Inner::modify_config`]), so two changes at once can't lose one another.
    config_lock: Mutex<()>,
    /// Each server's recent console, for the crash explainer.
    recent: Mutex<HashMap<String, diagnose::Recent>>,
    pub playit: crate::integrations::playit::Playit,
    /// Keeps the computer awake while servers run.
    pub awake: crate::runtime::awake::KeepAwake,
    /// Wakes the stats loop when a server's state changes (it waits while none runs).
    pub stats_wake: tokio::sync::Notify,
    /// Database hosts, databases and links (decision 0010).
    pub(crate) dbs: crate::databases::store::Dbs,
    /// This `Inner`, for starting background work from `&self` (schedules set off by a
    /// state change).
    me: std::sync::Weak<Inner>,
    /// Set once this core owns the data folder ([`Core::start_owner_jobs`]).
    owner: std::sync::atomic::AtomicBool,
    /// Moving servers to another storage folder (Settings → Storage).
    pub(crate) mover: crate::storage::location::Mover,
    /// Linked servers whose blueprint's repo couldn't be read when last looked at, and why.
    repo_problems: Mutex<std::collections::BTreeMap<String, String>>,
    /// Held while a linked server's secrets are made or changed.
    blueprint_secrets: Mutex<()>,
}

/// What the control API's permission checks need to know about a server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Access {
    /// Its sidebar group (group grants follow it).
    pub group: Option<String>,
    /// Kill, delete, restores, version changes and the like are for `protected` callers.
    pub protected: bool,
    /// It runs on the computer itself, not in a container.
    pub native: bool,
}

/// Why the data folder's lock wasn't taken.
#[derive(Debug)]
pub(crate) enum LockError {
    /// Another process holds it.
    Held,
    /// It can't be taken here, saying why.
    Failed(String),
}

/// The data folder's lock, held by its owner (see [`Core::lock_data_folder`]), and by
/// anything else that takes `owner.lock` for a moment. Unlocked when dropped, not just
/// closed: a child process this one is starting at that moment (between its fork and its
/// exec) holds a copy of the file for a while, and closing ours alone would leave the
/// lock held through that copy, so the next take, here or in another Raptr, would find
/// it "already held".
pub(crate) struct FolderLock(std::fs::File);

impl FolderLock {
    /// Locks `file` if nothing else holds it; `None` while something does.
    pub(crate) fn take(file: std::fs::File) -> Result<Option<FolderLock>, std::io::Error> {
        match file.try_lock() {
            Ok(()) => Ok(Some(FolderLock(file))),
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            Err(std::fs::TryLockError::Error(e)) => Err(e),
        }
    }
}

impl Drop for FolderLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Inner {
    /// Whether this core owns the data folder (see [`Core::start_owner_jobs`]).
    pub(crate) fn is_owner(&self) -> bool {
        self.owner.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// A second listener for the core's events, called on the emitting thread: keep it quick.
pub type EventTap = Arc<dyn Fn(&Event) + Send + Sync>;

struct Entry {
    config: ServerConfig,
    state: ServerState,
    last_error: Option<String>,
    process: Option<ProcessHandle>,
    /// A long job that blocks starting: "Backing up…", "Restoring a backup…".
    busy: Option<String>,
    /// When recent crashes happened, so auto-restart can give up on a crash loop.
    crashes: VecDeque<Instant>,
    stats: Option<Stats>,
    players: Option<Players>,
    java_hint: Option<u32>,
    /// Why it last crashed or failed to install, until the next start.
    diagnosis: Option<Arc<diagnose::Diagnosis>>,
    /// A process or container from an earlier run of Raptr may still be running.
    leftover: bool,
    /// The install that runs (or is about to), so Stop and Kill can cancel it. Taken
    /// in the same step that sets `Installing` ([`Inner::claim_install`]), so a cancel
    /// is never lost before the task exists.
    install_task: Option<futures_util::future::AbortHandle>,
    /// Since when it's had no players, for "stop when empty".
    empty_since: Option<Instant>,
    /// Since when it's had no players, by the clock, for "when empty" schedules. Kept
    /// whether or not "stop when empty" is on; cleared when someone joins or it stops.
    empty_at: Option<chrono::DateTime<chrono::Local>>,
    /// Who asked for the coming start or stop, for the activity log.
    power_note: Option<state::PowerNote>,
    /// Its `raptr.toml` couldn't be read at launch: shown, but never saved over.
    broken: bool,
}

impl Entry {
    fn new(config: ServerConfig, state: ServerState, last_error: Option<String>) -> Self {
        Self {
            config,
            state,
            last_error,
            process: None,
            busy: None,
            crashes: VecDeque::new(),
            stats: None,
            players: None,
            java_hint: None,
            diagnosis: None,
            leftover: false,
            install_task: None,
            empty_since: None,
            empty_at: None,
            power_note: None,
            broken: false,
        }
    }
}

/// Why saved settings can't run with their egg: a way of running it doesn't have, or
/// values its variables refuse. `None` when they fit.
pub(crate) fn settings_problem(recipe: &Recipe, config: &crate::ServerConfig) -> Option<String> {
    if !recipe.supports(config.backend) {
        return Some(format!(
            "This server's settings say it runs {}, which {} can't. Change it in Settings.",
            config.backend.label().to_lowercase(),
            recipe.name
        ));
    }
    recipe.check_values(&config.values).err().map(|e| {
        format!(
            "This server's settings don't fit {} ({e}). Fix them in Settings.",
            recipe.name
        )
    })
}

impl Core {
    /// Loads recipes and saved servers from `paths` and starts the background runtime.
    pub fn new(paths: Paths) -> Result<Self> {
        crate::storage::backup::install_tls_provider();
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            // Everything Raptr downloads comes over https; a redirect can't drop to http.
            .https_only(true)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30))
            .build()?;
        Self::with_http(paths, http)
    }

    /// [`Self::new`] with a given HTTP client (tests use one that can't reach anything).
    pub(crate) fn with_http(paths: Paths, http: reqwest::Client) -> Result<Self> {
        paths.ensure_root()?;
        if let Some(from) = crate::storage::paths::take_moved_from() {
            tracing::info!(
                "moved the data folder from {} to {} (its new default place)",
                from.display(),
                paths.root().display()
            );
        }
        // Before anything is read: a newer folder is refused, an older one updated.
        crate::storage::version::prepare(&paths)?;
        crate::storage::location::recover(&paths)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("raptr-core")
            .enable_all()
            .build()
            .map_err(Error::io("start runtime", paths.root()))?;
        let recipes = recipe::load_all(&paths.eggs());

        let mut servers = HashMap::new();
        let (configs, broken) = store::load_all_or_broken(&paths)?;
        // Shown, so they don't just vanish from the list; nothing saves over their file.
        for (id, why) in broken {
            let mut config: ServerConfig =
                serde_json::from_value(serde_json::json!({ "name": id, "recipe": "" }))
                    .expect("the smallest settings parse");
            config.id = id;
            let message = format!(
                "Its settings ({}) can't be read ({why}). Fix or replace that file and \
                 open Raptr again, or delete the server.",
                store::CONFIG_FILE
            );
            let mut entry = Entry::new(config, ServerState::InstallFailed, Some(message));
            entry.broken = true;
            servers.insert(entry.config.id.clone(), entry);
        }
        for config in configs {
            let mut leftover = false;
            let (state, last_error) = if !recipes.iter().any(|r| r.id == config.recipe) {
                (
                    ServerState::InstallFailed,
                    Some(format!(
                        "This server uses a recipe that isn't installed ({}).",
                        config.recipe
                    )),
                )
            } else if let Some(problem) = recipes
                .iter()
                .find(|r| r.id == config.recipe)
                .and_then(|r| settings_problem(r, &config))
            {
                // Settings that don't fit the egg (edited by hand, or by what the server
                // runs) never reach a start.
                tracing::warn!("{}: {problem}", config.id);
                (ServerState::InstallFailed, Some(problem))
            } else if let Some(pending) = &config.install_pending {
                (ServerState::InstallFailed, Some(pending.message()))
            } else if config.installed.is_none() {
                (
                    ServerState::InstallFailed,
                    Some("The install didn't finish. Try installing again.".to_string()),
                )
            } else if let Some(pid) = supervisor::leftover_process(
                &paths.server(&config.id),
                recipes.iter().find(|r| r.id == config.recipe),
            ) {
                leftover = true;
                (
                    ServerState::Crashed,
                    Some(format!(
                        "Raptr closed while this server was running, and its process \
                         (PID {pid}) may still be running. End it before starting the server again."
                    )),
                )
            } else if let Some(message) =
                crate::storage::backup::restore_cut_short(&paths, &config.id)
            {
                (ServerState::Crashed, Some(message))
            } else {
                (ServerState::Offline, None)
            };
            let mut entry = Entry::new(config, state, last_error);
            entry.leftover = leftover;
            servers.insert(entry.config.id.clone(), entry);
        }

        let (tx, rx) = async_channel::bounded(MAX_QUEUED);
        let dbs = crate::databases::store::Dbs::load(&paths)?;
        let app_settings = crate::storage::settings::load(&paths);
        let keep_awake = app_settings.keep_awake;
        crate::runtime::docker::engine::set_preferred(
            app_settings
                .container_engine
                .as_deref()
                .and_then(crate::runtime::docker::engine::EngineKind::from_id),
        );
        let inner = Arc::new_cyclic(|me| Inner {
            me: me.clone(),
            owner: Default::default(),
            awake: crate::runtime::awake::KeepAwake::new(keep_awake),
            stats_wake: tokio::sync::Notify::new(),
            dbs,
            playit: crate::integrations::playit::Playit::new(
                runtime.handle().clone(),
                paths.clone(),
                http.clone(),
                tx.clone(),
            ),
            rt: runtime.handle().clone(),
            paths,
            http,
            recipes: std::sync::RwLock::new(recipes),
            events: tx,
            tap: Default::default(),
            servers: Mutex::new(servers),
            config_lock: Mutex::new(()),
            recent: Default::default(),
            mover: Default::default(),
            repo_problems: Default::default(),
            blueprint_secrets: Default::default(),
        });
        runtime.spawn(stats::run(inner.clone()));
        runtime.spawn(find_orphan_containers(inner.clone()));
        Ok(Self {
            inner,
            runtime: Arc::new(runtime),
            events: rx,
        })
    }

    /// Takes the data folder's lock (`<data>/owner.lock`), held until the returned value
    /// is dropped. [`LockError::Held`] while another process holds it. A lock that can't
    /// be taken at all (a network file system without locks) isn't ownership either:
    /// two Raptrs on one folder would run every server twice.
    pub(crate) fn lock_data_folder(&self) -> Result<FolderLock, LockError> {
        let path = self.inner.paths.root().join("owner.lock");
        let _ = std::fs::create_dir_all(self.inner.paths.root());
        let cant = |e: std::io::Error| {
            LockError::Failed(format!(
                "Raptr couldn't lock its data folder ({}: {e}). A folder on a network drive \
                 may not support that: keep the data folder on this computer's own disk \
                 (RAPTR_HOME picks another place).",
                path.display()
            ))
        };
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(cant)?;
        match FolderLock::take(file) {
            Ok(Some(lock)) => Ok(lock),
            Ok(None) => Err(LockError::Held),
            Err(e) => Err(cant(e)),
        }
    }

    /// Starts what only the data folder's owner runs: schedules and emptying the trash,
    /// blueprint watching, database hosts' launch check and daily dumps, the playit.gg
    /// agent, and clearing what an earlier run left in `tmp/`. `control::Server::start`
    /// calls it once it owns the folder; a CLI command's own core never does, so it can't
    /// undo or delete what the owner is doing. Later calls do nothing.
    pub fn start_owner_jobs(&self) {
        use std::sync::atomic::Ordering;
        if self.inner.owner.swap(true, Ordering::SeqCst) {
            return;
        }
        remove_stale_staging(&self.inner.paths);
        self.inner.playit.take_ownership();
        let inner = &self.inner;
        self.runtime
            .spawn(crate::schedules::scheduler(inner.clone()));
        self.runtime.spawn(blueprint::watcher(inner.clone()));
        self.runtime.spawn(blueprint::dev_watcher(inner.clone()));
        // Router forwards left from a Raptr that didn't get to take them away.
        if lock(&inner.servers).values().any(|e| e.config.upnp) {
            self.runtime
                .spawn(crate::integrations::network::clean_stale());
        }
        // Database hosts' daily dumps (it does nothing while there are none).
        let _guard = self.runtime.enter();
        crate::databases::dumps::ensure_schedule(inner);
    }

    /// The event stream. Every event goes to exactly one receiver, so the app should
    /// have a single listener. Events wait for it up to a bound, then are dropped.
    pub fn events(&self) -> async_channel::Receiver<Event> {
        self.events.clone()
    }

    /// Sets (or clears) a second listener that sees every event, including console
    /// lines and Raptr's own messages.
    pub fn set_event_tap(&self, tap: Option<EventTap>) {
        *self.inner.tap.write().unwrap() = tap;
    }

    pub fn paths(&self) -> &Paths {
        &self.inner.paths
    }

    /// The container engine in use and its version.
    pub fn docker_info(&self) -> impl Future<Output = Result<docker::DockerInfo>> + 'static {
        self.spawn(docker::info())
    }

    /// Every container engine that answers here, for Settings → Containers.
    pub fn container_engines(&self) -> impl Future<Output = Vec<docker::engine::Engine>> + 'static {
        let found = self.runtime.spawn(docker::engine::running());
        async move { found.await.unwrap_or_default() }
    }

    /// Whether a container engine is running, installed but stopped, or not installed
    /// (see [`docker::DockerStatus::problem`] for what to tell the user).
    pub fn docker_status(&self) -> impl Future<Output = docker::DockerStatus> + 'static {
        let status = self.runtime.spawn(docker::docker_status());
        async move { status.await.unwrap_or(docker::DockerStatus::NotRunning) }
    }

    /// Runs `future` on the core's runtime and waits for it from any executor. If the
    /// task panics, the waiter gets an error value instead of a panic of its own.
    pub fn spawn<T: TaskOutput>(
        &self,
        future: impl Future<Output = T> + Send + 'static,
    ) -> impl Future<Output = T> + 'static {
        let handle = self
            .runtime
            .spawn(crate::storage::activity::keep_actor(future));
        async move {
            handle.await.unwrap_or_else(|e| {
                T::failed(Error::Other(format!("a background task failed: {e}")))
            })
        }
    }

    /// The core's runtime, for long-lived tasks that shouldn't carry a request's actor.
    pub(crate) fn runtime_handle(&self) -> tokio::runtime::Handle {
        self.runtime.handle().clone()
    }

    /// Blocks the current thread on `future`. For the CLI; never call it from the UI thread.
    pub fn block_on<T>(&self, future: impl Future<Output = T>) -> T {
        self.runtime.block_on(future)
    }

    pub fn servers(&self) -> Vec<ServerInfo> {
        let servers = lock(&self.inner.servers);
        let mut list: Vec<ServerInfo> = servers.values().map(Entry::info).collect();
        list.sort_by_key(|s| s.config.name.to_lowercase());
        list
    }

    /// What permission checks need to know about a server, without copying the rest.
    pub(crate) fn access_of(&self, id: &str) -> Option<Access> {
        lock(&self.inner.servers).get(id).map(|e| Access {
            group: e.config.group.clone(),
            protected: e.config.protected,
            native: e.config.backend == crate::model::BackendKind::Native,
        })
    }

    pub fn server(&self, id: &str) -> Option<ServerInfo> {
        lock(&self.inner.servers).get(id).map(Entry::info)
    }

    /// Text to paste into a bug report ("Copy report"): versions, OS, settings, servers,
    /// the end of the log and the last crash. Holds no passwords: server values and the
    /// webhook aren't included, and secret-looking values and the home folder are hidden.
    pub fn diagnostics(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        let _ = writeln!(out, "Raptr {}", env!("CARGO_PKG_VERSION"));
        let _ = writeln!(
            out,
            "OS: {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        let _ = writeln!(out, "Data folder: {}", self.inner.paths.root().display());
        let _ = writeln!(out, "{}", crate::crash::settings_summary(&self.settings()));
        let javas: Vec<String> = std::fs::read_dir(self.inner.paths.java_runtimes())
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "Java runtimes: {}",
            if javas.is_empty() {
                "none".into()
            } else {
                javas.join(", ")
            }
        );
        let _ = writeln!(out, "\nServers:");
        for s in self.servers() {
            let _ = writeln!(
                out,
                "  {} | {} {} | {:?} | {}{}",
                s.config.id,
                s.config.recipe,
                s.config.version,
                s.config.backend,
                s.state.label(),
                s.last_error.map(|e| format!(" | {e}")).unwrap_or_default()
            );
        }
        let logs = self.inner.paths.logs();
        let newest = std::fs::read_dir(&logs).ok().and_then(|d| {
            d.flatten()
                .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        });
        if let Some(log) = newest
            && let Ok(text) = std::fs::read_to_string(log.path())
        {
            let lines: Vec<&str> = text.lines().collect();
            let _ = writeln!(
                out,
                "\nLast log lines ({}):",
                log.file_name().to_string_lossy()
            );
            for line in &lines[lines.len().saturating_sub(200)..] {
                let _ = writeln!(out, "  {line}");
            }
        }
        if let Some(crash) = crate::crash::latest(&self.inner.paths)
            && let Ok(text) = std::fs::read_to_string(&crash)
        {
            let _ = writeln!(out, "\nLast crash ({}):\n{text}", crash.display());
        }
        crate::crash::redact(&out)
    }

    /// Servers with a process right now.
    pub fn running_count(&self) -> usize {
        self.servers().iter().filter(|s| s.state.can_kill()).count()
    }

    /// Stops every running server, cancels installs, and waits up to `timeout` for them
    /// to exit and for backups, restores and updates to finish, killing whatever is
    /// left. Call before quitting.
    pub fn shutdown(&self, timeout: Duration) {
        let working = |s: &ServerInfo| {
            s.state.can_kill() || s.state == ServerState::Installing || s.busy.is_some()
        };
        for s in self.servers() {
            // Stop also cancels an install.
            if s.state.can_kill() || s.state == ServerState::Installing {
                let _ = self.stop(&s.config.id);
            }
        }
        let deadline = std::time::Instant::now() + timeout;
        while std::time::Instant::now() < deadline && self.servers().iter().any(working) {
            std::thread::sleep(Duration::from_millis(100));
        }
        // Checked again: a job may have started its server meanwhile.
        for s in self.servers() {
            if s.state.can_kill() || s.state == ServerState::Installing {
                let _ = self.kill(&s.config.id);
            }
            if let Some(busy) = &s.busy {
                tracing::warn!("quitting before {} finished: {busy}", s.config.id);
            }
        }
        self.inner.playit.shutdown();
        self.inner.awake.release();
        // The router forwards this Raptr made go too (a stopped server's are being taken
        // away already, in the background, which quitting would cut short).
        let rt = self.inner.rt.clone();
        let _ = std::thread::spawn(move || {
            rt.block_on(crate::integrations::network::unforward_all(
                Duration::from_secs(3),
            ))
        })
        .join();
        // Give killed processes a moment to be reaped.
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < deadline && self.running_count() > 0 {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Entry {
    fn info(&self) -> ServerInfo {
        ServerInfo {
            config: self.config.clone(),
            state: self.state,
            last_error: self.last_error.clone(),
            busy: self.busy.clone(),
            stats: self.stats,
            players: self.players.clone(),
            java_hint: self.java_hint,
            diagnosis: self.diagnosis.clone(),
        }
    }
}

/// At startup: removes unpacked imports, world uploads, backups' and database hosts'
/// dumps and blueprint defaults (`tmp/import-<pid>…`, `tmp/world-upload-<pid>-…`,
/// `tmp/backup-<pid>-…`, `tmp/db-<pid>-…`, `tmp/defaults-<pid>-…`) left behind when Raptr
/// quit or an install was stopped. In the servers' folders, a restore that never got to
/// change anything and half-finished downloads from a URL go too (in the background).
/// Ones whose process still runs (another Raptr on the same data folder) are kept.
/// Half-unpacked downloads (`tmp/java-*-extract`, `runtimes/java/.java-*-extract`,
/// `tmp/extract-*`), half-finished downloads and uploads (`*.part`) and staged uploads
/// (`tmp/staged-*`) go too.
fn remove_stale_staging(paths: &Paths) {
    for entry in std::fs::read_dir(paths.java_runtimes())
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(".java-") && name.ends_with("-extract") {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    let Ok(entries) = std::fs::read_dir(paths.temp()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        if (name.starts_with("java-") && name.ends_with("-extract"))
            || name.starts_with("extract-")
            || name.starts_with("staged-")
            || name.ends_with(".part")
        {
            let _ = if is_dir {
                std::fs::remove_dir_all(entry.path())
            } else {
                std::fs::remove_file(entry.path())
            };
            continue;
        }
        let Some(rest) = ["import-", "world-upload-", "backup-", "db-", "defaults-"]
            .iter()
            .find_map(|prefix| name.strip_prefix(prefix))
        else {
            continue;
        };
        let pid = rest.split('-').next().and_then(|p| p.parse::<u32>().ok());
        if pid.is_some_and(process_exists) {
            continue;
        }
        if is_dir {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    // A restore that stopped before it changed anything (nothing restores yet: this
    // runs before the engine takes requests).
    let folders: Vec<std::path::PathBuf> = std::fs::read_dir(paths.servers())
        .map(|entries| entries.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    for folder in &folders {
        let _ = std::fs::remove_dir_all(folder.join(crate::storage::backup::RESTORE_STAGING));
    }
    let _ = std::thread::Builder::new()
        .name("raptr-cleanup".into())
        .spawn(move || remove_stale_downloads(&folders));
}

/// `.raptr-download-<time>-<pid>` files in the servers' folders whose process is gone
/// (a download from a URL cut short).
fn remove_stale_downloads(folders: &[std::path::PathBuf]) {
    for folder in folders {
        for entry in walkdir::WalkDir::new(folder)
            .min_depth(1)
            .max_depth(8)
            .into_iter()
            .flatten()
        {
            let name = entry.file_name().to_string_lossy();
            let Some(rest) = name.strip_prefix(".raptr-download-") else {
                continue;
            };
            let pid = rest.rsplit('-').next().and_then(|p| p.parse::<u32>().ok());
            if entry.file_type().is_file() && !pid.is_some_and(process_exists) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

fn process_exists(pid: u32) -> bool {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    if pid == std::process::id() {
        return true;
    }
    let pid = Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing(),
    );
    system.process(pid).is_some()
}

/// The players a new Minecraft server starts with on its whitelist, added while it
/// installs: `allow` may join, and `operators` may join and are operators too (usually
/// the owner).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FirstPlayers {
    pub allow: Vec<String>,
    pub operators: Vec<String>,
}

impl FirstPlayers {
    pub fn is_empty(&self) -> bool {
        self.allow.is_empty() && self.operators.is_empty()
    }
}

/// Locks `mutex`, even if a thread panicked while holding it: the engine's maps stay
/// usable rather than every later call panicking too.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs file work on tokio's blocking pool, so big copies never hold up the runtime.
pub(super) async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| Error::Other(format!("file task failed: {e}")))?
}

#[cfg(test)]
mod tests;

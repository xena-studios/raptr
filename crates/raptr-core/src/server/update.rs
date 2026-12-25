//! Safe updates of the server software (not of Raptr): "is a newer build of this game
//! version out?", checked at most every few hours, and the update job that backs up,
//! installs it, starts the server and puts the old build back when it doesn't run.
//!
//! Only newer builds of the same game version are installed (Paper build 123 → 130,
//! Fabric loader 0.17.9 → 0.17.12, Forge/NeoForge for the same Minecraft, Bedrock). A
//! newer game version is only reported: worlds and add-ons may not survive the move,
//! so that stays a "Change version" the user makes.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::catalog::providers;
use crate::runtime::steam;
use crate::schedules::{self, Schedule};
use crate::storage::activity::Kind;
use crate::storage::backup;
use crate::{Error, Event, PendingInstall, Result, ServerConfig, ServerState};

use super::{Core, Inner, blocking, install::install, lock};

/// How long a check's answer is kept before the providers are asked again.
pub const CHECK_EVERY: Duration = Duration::from_secs(4 * 60 * 60);
/// How long the new build must keep running before the update counts as done.
pub const WATCH: Duration = Duration::from_secs(60);
/// How long a start may take to reach Running.
pub(super) const START_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// How long a whole check may take (it's a few requests).
const CHECK_TIMEOUT: Duration = Duration::from_secs(60);

/// What a check found.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ServerUpdate {
    /// The installed build: "build 123", "loader 0.17.9". `None` when the server has no
    /// builds (vanilla, Terraria, Steam).
    pub build: Option<String>,
    /// A newer build of the same game version, which [`Core::safe_update`] installs.
    pub new_build: Option<String>,
    /// A newer game version. Never installed automatically: change it under Version.
    pub new_version: Option<String>,
}

impl ServerUpdate {
    /// "build 123 → 130", "loader 0.17.9 → 0.17.12", when there's a newer build.
    pub fn build_change(&self) -> Option<String> {
        let to = self.new_build.as_deref()?;
        let Some(from) = self.build.as_deref() else {
            return Some(to.to_string());
        };
        Some(match (from.rsplit_once(' '), to.rsplit_once(' ')) {
            (Some((kind, a)), Some((same, b))) if kind == same => format!("{kind} {a} → {b}"),
            _ => format!("{from} → {to}"),
        })
    }
}

/// How an update ended.
#[derive(Debug, Clone, PartialEq)]
pub enum UpdateOutcome {
    /// No newer build of this version.
    UpToDate,
    Updated {
        to: String,
    },
    /// The new build didn't reach Running, or crashed soon after: the backup made
    /// before it was put back.
    RolledBack {
        to: String,
        reason: String,
    },
    /// Stopped or killed during the update: the old build was put back.
    Cancelled,
    /// Raptr has no builds to compare for this kind of server (Steam games, most eggs):
    /// what it said instead of "up to date".
    CantCheck {
        why: String,
    },
}

impl UpdateOutcome {
    pub fn message(&self) -> String {
        match self {
            UpdateOutcome::UpToDate => "It's up to date.".into(),
            UpdateOutcome::Updated { to } => format!("Updated to {to}."),
            UpdateOutcome::RolledBack { reason, .. } => {
                format!("Update failed, rolled back. {reason}")
            }
            UpdateOutcome::Cancelled => "Update cancelled; the old build was put back.".into(),
            UpdateOutcome::CantCheck { why } => why.clone(),
        }
    }
}

/// Changes a server's files the way a new build would, in place of the download. For
/// tests (see [`Core::safe_update_with`]).
pub type InstallFn = Box<dyn FnOnce(&Path) -> Result<()> + Send>;

pub(super) enum Installer {
    Download,
    Custom(InstallFn),
}

/// Why the new build was given up on.
pub(super) enum Fail {
    /// Stopped or killed by the user.
    Cancelled,
    Broken(String),
}

// Checking --------------------------------------------------------------------------

struct Cached {
    at: Instant,
    /// What the answer was for: a change of type, version or build asks again.
    key: String,
    update: ServerUpdate,
}

static CACHE: Mutex<Option<HashMap<(PathBuf, String), Cached>>> = Mutex::new(None);

fn cache_key(config: &ServerConfig) -> String {
    let build = config.installed.as_ref().and_then(|i| i.build.as_deref());
    format!(
        "{}|{}|{build:?}|{:?}",
        config.recipe, config.version, config.loader_version
    )
}

fn cached(inner: &Inner, id: &str, key: &str) -> Option<(Instant, ServerUpdate)> {
    let cache = CACHE.lock().unwrap();
    let entry = cache
        .as_ref()?
        .get(&(inner.paths.root().to_path_buf(), id.to_string()))?;
    (entry.key == key).then(|| (entry.at, entry.update.clone()))
}

async fn check(inner: &Arc<Inner>, id: &str, force: bool) -> Result<ServerUpdate> {
    let config = inner.config(id)?;
    let key = cache_key(&config);
    let previous = cached(inner, id, &key);
    if let Some((at, update)) = &previous
        && !force
        && at.elapsed() < CHECK_EVERY
    {
        return Ok(update.clone());
    }
    let recipe = inner
        .recipe(&config.recipe)
        .ok_or_else(|| Error::InvalidState("This server's recipe isn't installed.".into()))?;
    let build = config.installed.as_ref().and_then(|i| i.build.clone());
    let mut update = ServerUpdate {
        build: build.clone(),
        ..Default::default()
    };
    // Steam games: the installed build against Steam's newest on the same branch.
    if let Some(app) = recipe.steam_app(&config.values)
        && config.installed.is_some()
    {
        let folder = inner.paths.server(id);
        let Some(installed) = steam::installed_build(&folder, app.app_id) else {
            return Ok(update);
        };
        update.build = Some(format!("build {installed}"));
        match steam::latest_build(&inner.http, app.app_id, app.beta.as_deref()).await {
            Ok(latest) => {
                update.new_build = (latest > installed).then(|| format!("build {latest}"));
            }
            Err(e) => {
                tracing::debug!("update check for {id}: {e}");
                return previous.map(|(_, u)| u).ok_or(e);
            }
        }
        remember(inner, id, key, &update);
        return Ok(update);
    }
    if !recipe.provider.has_versions() || config.installed.is_none() {
        return Ok(update);
    }
    // A loader pinned by a modpack belongs to the modpack: its builds aren't offered.
    let pinned = config.loader_version.is_some() || config.modpack.is_some();
    let latest = async {
        match &build {
            Some(_) if !pinned => {
                providers::resolve(&inner.http, recipe.provider, &config.version, None)
                    .await
                    .map(|r| r.build)
            }
            _ => Ok(None),
        }
    };
    let versions = providers::versions(&inner.http, recipe.provider);
    let (latest, versions) =
        tokio::time::timeout(CHECK_TIMEOUT, async { tokio::join!(latest, versions) })
            .await
            .map_err(|_| Error::Other("the update check timed out".into()))?;
    // Offline (or the provider is down): the last answer, if any, is still the best one.
    let versions = match versions {
        Ok(versions) => versions,
        Err(e) if !matches!(latest, Ok(Some(_))) => {
            tracing::debug!("update check for {id}: {e}");
            return previous.map(|(_, u)| u).ok_or(e);
        }
        Err(_) => Vec::new(),
    };
    if let (Some(installed), Ok(Some(latest))) = (&build, latest) {
        update.new_build = providers::newer_build(installed, &latest).then_some(latest);
    }
    update.new_version = providers::newer_version(&config.version, &versions);
    remember(inner, id, key, &update);
    Ok(update)
}

/// Keeps a check's answer for [`CHECK_EVERY`].
fn remember(inner: &Arc<Inner>, id: &str, key: String, update: &ServerUpdate) {
    CACHE
        .lock()
        .unwrap()
        .get_or_insert_with(HashMap::new)
        .insert(
            (inner.paths.root().to_path_buf(), id.to_string()),
            Cached {
                at: Instant::now(),
                key,
                update: update.clone(),
            },
        );
}

// The update job --------------------------------------------------------------------

/// Finds the newest build and installs it safely. For the "Update server (safe)"
/// schedule step and [`Core::safe_update`].
pub(crate) async fn run(inner: &Arc<Inner>, id: &str, watch: Duration) -> Result<UpdateOutcome> {
    if let Some(why) = cant_check(inner, id) {
        inner.say(id, why.clone());
        return Ok(UpdateOutcome::CantCheck { why });
    }
    let update = check(inner, id, true).await?;
    let Some(to) = update.new_build else {
        let mut text = "No newer build is out; it's up to date.".to_string();
        if let Some(version) = update.new_version {
            text.push_str(&format!(
                " Version {version} is out: change to it under Settings → Version."
            ));
        }
        inner.say(id, text);
        return Ok(UpdateOutcome::UpToDate);
    };
    safe_update(inner, id, to, Installer::Download, watch).await
}

/// Why Raptr can't tell whether this server is up to date, when it can't: it has no
/// builds to compare (Steam games, most eggs). Never claim "up to date" for those.
fn cant_check(inner: &Arc<Inner>, id: &str) -> Option<String> {
    let config = inner.config(id).ok()?;
    let recipe = inner.recipe(&config.recipe)?;
    if recipe.provider.has_versions() || recipe.steam_app(&config.values).is_some() {
        return None;
    }
    let steam = recipe.steam.is_some() || recipe.uses_steamcmd();
    Some(if steam {
        format!(
            "Raptr can't check {} for updates yet. Steam games download their updates \
             when they start, if their auto update setting is on, or when reinstalled.",
            recipe.name
        )
    } else {
        format!(
            "Raptr can't check {} for updates: it has no versions to compare. \
             Reinstall it to get the newest.",
            recipe.name
        )
    })
}

async fn safe_update(
    inner: &Arc<Inner>,
    id: &str,
    to: String,
    installer: Installer,
    watch: Duration,
) -> Result<UpdateOutcome> {
    let state = inner.state(id)?;
    if matches!(state, ServerState::Installing | ServerState::InstallFailed) {
        return Err(Error::InvalidState(
            "Install the server before updating it.".into(),
        ));
    }
    inner.check_no_leftover(id)?;
    // One busy state for the whole job: nothing else can start, restore or delete it.
    inner.set_busy(id, Some(format!("Updating to {to}…")))?;
    let result = update_claimed(inner, id, &to, installer, watch).await;
    let _ = inner.set_busy(id, None);
    if let Err(e) = &result {
        inner.say(id, format!("Update failed: {e}"));
        inner.log(
            id,
            crate::storage::activity::Event::new(
                Kind::Install,
                format!("Update to {to} failed: {e}"),
            )
            .event("update_failed")
            .subject(to.as_str()),
        );
    }
    result
}

async fn update_claimed(
    inner: &Arc<Inner>,
    id: &str,
    to: &str,
    installer: Installer,
    watch: Duration,
) -> Result<UpdateOutcome> {
    let before = inner.config(id)?;
    let from = before
        .installed
        .as_ref()
        .and_then(|i| i.build.clone())
        .unwrap_or_else(|| "the current build".into());
    let was_running = inner.state(id)?.can_stop();
    inner.say(id, format!("Updating from {from} to {to}…"));
    inner.log(
        id,
        crate::storage::activity::Event::new(
            Kind::Install,
            format!("Updating from {from} to {to}"),
        )
        .event("updating")
        .subject(to),
    );

    if was_running {
        let announce = inner
            .recipe(&before.recipe)
            .is_some_and(|r| r.announce_line("").is_some());
        if announce && inner.state(id)? == ServerState::Running {
            let _ = inner.announce(id, "The server restarts in 10 seconds to update.");
            tokio::time::sleep(Duration::from_secs(10)).await;
        }
        stop_and_wait(inner, id).await?;
    }

    inner.say(id, "Backing up before the update…".into());
    let saved =
        backup::run_backup_labeled(inner, id, true, Some(format!("Before update to {to}"))).await;
    inner.emit(Event::BackupsChanged { id: id.into() });
    let saved = match saved {
        Ok(saved) => saved,
        Err(e) => {
            // Nothing changed yet: just bring it back the way it was.
            if was_running {
                let _ = start_and_wait(inner, id).await;
            }
            return Err(e);
        }
    };

    let verdict = match install_new(inner, id, to, installer).await {
        Ok(()) => start_and_watch(inner, id, watch).await,
        Err(fail) => Err(fail),
    };
    match verdict {
        Ok(()) => {
            inner.modify_config(id, |config| {
                config.install_pending = None;
                Ok(())
            })?;
            if !was_running {
                inner.say(
                    id,
                    "The new build runs. Stopping it again, as it was before.".into(),
                );
                stop_and_wait(inner, id).await?;
            }
            inner.say(id, format!("Updated to {to}."));
            inner.log(
                id,
                crate::storage::activity::Event::new(Kind::Install, format!("Updated to {to}"))
                    .event("update")
                    .subject(to)
                    .detail(format!("Build: {from} → {to}")),
            );
            Ok(UpdateOutcome::Updated { to: to.into() })
        }
        Err(fail) => rollback(inner, id, &before, &saved.name, to, fail, was_running).await,
    }
}

/// Installs the new build, showing Installing like any install. Stop and Kill cancel it.
pub(super) async fn install_new(
    inner: &Arc<Inner>,
    id: &str,
    to: &str,
    installer: Installer,
) -> std::result::Result<(), Fail> {
    // Installing and the way to cancel it are set together: a Stop or Kill from now on
    // always reaches the install, even before its task exists.
    let registration = {
        let mut servers = lock(&inner.servers);
        let entry = servers
            .get_mut(id)
            .ok_or_else(|| Fail::Broken("The server was deleted.".into()))?;
        entry.state = ServerState::Installing;
        entry.last_error = None;
        super::state::claim_install_of(entry).expect("it's installing")
    };
    inner.emit_state(id);
    inner
        .modify_config(id, |config| {
            config.install_pending = Some(PendingInstall {
                to: to.to_string(),
                update: true,
            });
            Ok(())
        })
        .map_err(|e| Fail::Broken(format!("Couldn't save its settings: {e}")))?;
    inner.say(id, format!("Installing {to}…"));
    let task = {
        let rt = inner.rt.clone();
        let (inner, id, to) = (inner.clone(), id.to_string(), to.to_string());
        let work = async move {
            match installer {
                Installer::Download => install(&inner, &id, &Default::default()).await,
                Installer::Custom(change) => {
                    let folder = inner.paths.server(&id);
                    blocking(move || change(&folder)).await?;
                    inner.modify_config(&id, |config| {
                        config.installed.get_or_insert_with(Default::default).build = Some(to);
                        Ok(())
                    })?;
                    inner.set_state(&id, ServerState::Offline, None);
                    Ok(())
                }
            }
        };
        // Cancelled before it started: it never runs.
        rt.spawn(futures_util::future::Abortable::new(work, registration))
    };
    let result = task.await;
    if let Some(entry) = lock(&inner.servers).get_mut(id) {
        entry.install_task = None;
    }
    match result {
        Ok(Ok(Ok(()))) => Ok(()),
        Ok(Ok(Err(e))) => {
            inner.set_state(id, ServerState::InstallFailed, Some(e.to_string()));
            Err(Fail::Broken(format!("Couldn't install it: {e}")))
        }
        // Stop or Kill cancelled the install.
        Ok(Err(futures_util::future::Aborted)) | Err(_) => Err(Fail::Cancelled),
    }
}

/// Starts the new build and watches it: it must reach Running, then keep running for
/// `watch`.
pub(super) async fn start_and_watch(
    inner: &Arc<Inner>,
    id: &str,
    watch: Duration,
) -> std::result::Result<(), Fail> {
    inner
        .start_for_job(id)
        .map_err(|e| Fail::Broken(format!("It didn't start: {e}")))?;
    wait_running(inner, id, START_TIMEOUT).await?;
    inner.say(
        id,
        format!(
            "The new build is running. Watching it for {} seconds…",
            watch.as_secs()
        ),
    );
    let began = Instant::now();
    while began.elapsed() < watch {
        match inner.state(id).map_err(|e| Fail::Broken(e.to_string()))? {
            ServerState::Running => {}
            ServerState::Crashed => {
                return Err(crashed(inner, id, "It crashed soon after starting"));
            }
            ServerState::Stopping => return Err(Fail::Cancelled),
            _ => {
                return Err(Fail::Broken(
                    "It stopped by itself soon after starting.".into(),
                ));
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Ok(())
}

/// Waits for Running after a start. Stopping means the user stopped or killed it.
async fn wait_running(
    inner: &Arc<Inner>,
    id: &str,
    timeout: Duration,
) -> std::result::Result<(), Fail> {
    let began = Instant::now();
    loop {
        match inner.state(id).map_err(|e| Fail::Broken(e.to_string()))? {
            ServerState::Running => return Ok(()),
            ServerState::Starting => {}
            ServerState::Crashed => return Err(crashed(inner, id, "It crashed while starting")),
            ServerState::Stopping => return Err(Fail::Cancelled),
            _ => return Err(Fail::Broken("It stopped by itself while starting.".into())),
        }
        if began.elapsed() > timeout {
            return Err(Fail::Broken(format!(
                "It wasn't running after {} minutes.",
                timeout.as_secs() / 60
            )));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// "It crashed while starting: <why>", with the crash's own explanation when there is one.
fn crashed(inner: &Inner, id: &str, what: &str) -> Fail {
    let why = lock(&inner.servers)
        .get(id)
        .and_then(|e| e.last_error.clone());
    Fail::Broken(match why {
        Some(why) => format!("{what}: {why}"),
        None => format!("{what}."),
    })
}

/// Puts back every file from the backup made before an update.
pub(super) async fn restore_before(inner: &Arc<Inner>, id: &str, backup_name: &str) -> Result<()> {
    let (paths, id, name) = (inner.paths.clone(), id.to_string(), backup_name.to_string());
    let folder = inner.paths.server(&id);
    let skip = inner.backup_skip(&id);
    blocking(move || backup::restore_all(&paths, &id, &name, &folder, &skip))
        .await
        .map_err(|e| {
            Error::Other(format!(
                "rolling back failed too ({e}). Restore the newest \"Before update\" backup \
                 from the Backups tab."
            ))
        })
}

/// Puts the backup made before the update back, with the old install record, and
/// starts the old build again if the server was running (unless the user cancelled).
async fn rollback(
    inner: &Arc<Inner>,
    id: &str,
    before: &ServerConfig,
    backup_name: &str,
    to: &str,
    fail: Fail,
    was_running: bool,
) -> Result<UpdateOutcome> {
    match &fail {
        Fail::Broken(reason) => inner.say(
            id,
            format!("The new build didn't work. {reason} Rolling back…"),
        ),
        Fail::Cancelled => inner.say(id, "Update cancelled. Putting the old build back…".into()),
    }
    stop_and_wait(inner, id).await?;
    restore_before(inner, id, backup_name).await?;
    // Steam can't install an older build: the game stays new, its saves go back.
    let steam_build = inner.recipe(&before.recipe).and_then(|r| {
        let app = r.steam_app(&before.values)?;
        steam::installed_build(&inner.paths.server(id), app.app_id)
    });
    inner.modify_config(id, |config| {
        config.installed = before.installed.clone();
        if let (Some(build), Some(installed)) = (steam_build, config.installed.as_mut()) {
            installed.build = Some(format!("build {build}"));
        }
        config.install_pending = None;
        Ok(())
    })?;
    let reason_note = steam_build.map(|_| {
        " Steam can't put the older build back, so the game stays updated; its saves and \
         settings were put back."
    });
    if inner.state(id)? != ServerState::Offline {
        inner.set_state(id, ServerState::Offline, None);
    }
    let outcome = match fail {
        Fail::Cancelled => {
            inner.log(
                id,
                crate::storage::activity::Event::new(
                    Kind::Install,
                    format!("Update to {to} cancelled; the old build was put back"),
                )
                .event("update_cancelled")
                .subject(to),
            );
            UpdateOutcome::Cancelled
        }
        Fail::Broken(reason) => {
            let reason = format!("{reason}{}", reason_note.unwrap_or_default());
            inner.log(
                id,
                crate::storage::activity::Event::new(
                    Kind::Install,
                    format!("Update to {to} failed, rolled back: {reason}"),
                )
                .event("update_failed")
                .subject(to),
            );
            if was_running && let Err(e) = start_and_wait(inner, id).await {
                inner.say(id, format!("The old build didn't start either: {e}"));
            }
            UpdateOutcome::RolledBack {
                to: to.into(),
                reason,
            }
        }
    };
    inner.say(id, outcome.message());
    Ok(outcome)
}

pub(super) async fn start_and_wait(inner: &Arc<Inner>, id: &str) -> Result<()> {
    inner.start_for_job(id)?;
    wait_running(inner, id, START_TIMEOUT)
        .await
        .map_err(|fail| match fail {
            Fail::Cancelled => Error::InvalidState("It was stopped.".into()),
            Fail::Broken(reason) => Error::InvalidState(reason),
        })
}

/// Stops the server (killing it if it hangs) and waits until it has exited.
pub(super) async fn stop_and_wait(inner: &Arc<Inner>, id: &str) -> Result<()> {
    if inner.state(id)?.can_stop() {
        inner.stop(id)?;
    }
    let began = Instant::now();
    let timeout = inner.stop_of(id).1;
    let mut killed = false;
    loop {
        if !matches!(
            inner.state(id)?,
            ServerState::Starting | ServerState::Running | ServerState::Stopping
        ) {
            return Ok(());
        }
        if began.elapsed() > timeout + Duration::from_secs(10) {
            if killed {
                return Err(Error::InvalidState("The server didn't stop.".into()));
            }
            if let Some(process) = inner.process(id) {
                process.kill.notify_one();
            }
            killed = true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

// The public calls ------------------------------------------------------------------

impl Core {
    /// Whether a newer build of the server's game version is out (and a newer game
    /// version, reported only). Asks the server type's provider at most every
    /// [`CHECK_EVERY`] unless `force`; offline, the last answer comes back, else an error.
    pub fn check_server_update(
        &self,
        id: &str,
        force: bool,
    ) -> impl Future<Output = Result<ServerUpdate>> + 'static {
        let inner = self.inner.clone();
        let id = id.to_string();
        self.spawn(async move { check(&inner, &id, force).await })
    }

    /// The last check's answer, if it's for what's installed now. Never asks anyone.
    pub fn cached_server_update(&self, id: &str) -> Option<ServerUpdate> {
        let config = self.inner.config(id).ok()?;
        cached(&self.inner, id, &cache_key(&config)).map(|(_, u)| u)
    }

    /// Updates the server to the newest build of its game version, safely: warns
    /// players and stops it, backs up ("Before update to build 130"), installs, starts
    /// it and watches it for a minute. If it doesn't reach Running or crashes, the
    /// backup is put back and the old build started again. A server that was stopped
    /// is stopped again afterwards. Holds the server's busy state; Stop or Kill cancel
    /// it (the old build is put back). Runs whether or not the result is awaited.
    pub fn safe_update(&self, id: &str) -> impl Future<Output = Result<UpdateOutcome>> + 'static {
        let inner = self.inner.clone();
        let id = id.to_string();
        self.spawn(async move { run(&inner, &id, WATCH).await })
    }

    /// [`Self::safe_update`] to `to` with `install` changing the files in place of the
    /// download, and a shorter watch. For tests.
    #[doc(hidden)]
    pub fn safe_update_with(
        &self,
        id: &str,
        to: &str,
        install: InstallFn,
        watch: Duration,
    ) -> impl Future<Output = Result<UpdateOutcome>> + 'static {
        let inner = self.inner.clone();
        let (id, to) = (id.to_string(), to.to_string());
        self.spawn(
            async move { safe_update(&inner, &id, to, Installer::Custom(install), watch).await },
        )
    }

    /// Whether the server has an "Automatic update" schedule.
    pub fn auto_update(&self, id: &str) -> bool {
        self.inner
            .config(id)
            .is_ok_and(|c| c.schedules.iter().any(Schedule::is_update))
    }

    /// Adds the nightly "Automatic update" schedule, or removes every update schedule.
    pub fn set_auto_update(&self, id: &str, on: bool) -> Result<()> {
        let schedules = self.schedules(id)?;
        if on {
            if !schedules.iter().any(Schedule::is_update) {
                self.add_schedule(id, schedules::automatic_update())?;
            }
        } else {
            for s in schedules.iter().filter(|s| s.is_update()) {
                self.delete_schedule(id, &s.id)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_changes_read_short() {
        let update = |build: Option<&str>, new: &str| ServerUpdate {
            build: build.map(str::to_string),
            new_build: Some(new.into()),
            new_version: None,
        };
        assert_eq!(
            update(Some("build 123"), "build 130")
                .build_change()
                .as_deref(),
            Some("build 123 → 130")
        );
        assert_eq!(
            update(None, "build 130").build_change().as_deref(),
            Some("build 130")
        );
        assert_eq!(ServerUpdate::default().build_change(), None);
    }
}

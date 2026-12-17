//! Start, stop, restart, kill and delete: the public calls on [`Core`] and the
//! `Inner` side that checks the state machine and talks to the supervisor.

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::model::BackendKind;
use crate::runtime::docker;
use crate::runtime::supervisor::{self, ProcessHandle};
use crate::storage::{activity, trash};
use crate::{ConsoleLine, Error, Event, LineSource, PendingInstall, Result, ServerState};

use super::install::{Extras, install};
use super::{Core, Inner, blocking, lock};
use crate::catalog::recipe::{DEFAULT_STOP_TIMEOUT, StopSignal};

impl Core {
    /// Starts every server marked to start with the app. The app calls this once; the
    /// CLI doesn't, so running a CLI command never starts servers by surprise.
    /// Servers an app update stopped start again too.
    pub fn start_autostart_servers(&self) {
        let resume = crate::integrations::updates::take_resume(&self.inner.paths);
        for server in self.servers() {
            let wanted = server.config.autostart || resume.contains(&server.config.id);
            if wanted && server.state.can_start() {
                let _ = activity::acting_as_sync(activity::Actor::Auto, || {
                    self.start(&server.config.id)
                });
            }
        }
    }

    /// Stops the server gracefully, then starts it again.
    pub fn restart(&self, id: &str) -> Result<()> {
        self.inner.restart(id)
    }

    /// Installs (or repairs) a server that isn't running.
    pub fn reinstall(&self, id: &str) -> Result<()> {
        self.inner.begin_install(id)?;
        self.spawn_install(id);
        Ok(())
    }

    /// Runs the install of a server already in the `Installing` state.
    pub(super) fn spawn_install(&self, id: &str) {
        self.spawn_install_with(id, Extras::default());
    }

    /// [`Self::spawn_install`], copying in an imported server or adding a preset's add-ons.
    pub(super) fn spawn_install_with(&self, id: &str, extras: Extras) {
        let inner = self.inner.clone();
        let id = id.to_string();
        // Stop or Kill since it was marked Installing: it doesn't run.
        let Some(registration) = inner.claim_install(&id) else {
            return;
        };
        let marked = inner.modify_config(&id, |config| {
            config.install_pending = Some(PendingInstall {
                to: config.version.clone(),
                update: false,
            });
            Ok(())
        });
        if let Err(e) = marked {
            tracing::warn!("couldn't note the install in the server's settings: {e}");
        }
        // Cancelled from now on, before or while it runs: it stops.
        self.runtime.spawn(futures_util::future::Abortable::new(
            activity::keep_actor(async move {
                if let Err(e) = install(&inner, &id, &extras).await {
                    inner.say(&id, format!("Install failed: {e}"));
                    inner.set_state(&id, ServerState::InstallFailed, Some(e.to_string()));
                    inner.diagnose(&id, None);
                }
            }),
            registration,
        ));
    }

    /// Whether an earlier run of Raptr left this server's process (or Docker
    /// container) running. Such a server is shown as crashed and can't start until
    /// [`Self::end_leftover`] ends it.
    pub fn has_leftover(&self, id: &str) -> bool {
        lock(&self.inner.servers)
            .get(id)
            .is_some_and(|e| e.leftover)
    }

    /// Ends the process or container an earlier run left behind, then marks the server
    /// offline so it can start again.
    pub fn end_leftover(&self, id: &str) -> impl Future<Output = Result<()>> + 'static {
        let inner = self.inner.clone();
        let id = id.to_string();
        self.spawn(async move {
            let (backend, recipe) = {
                let servers = lock(&inner.servers);
                let entry = servers
                    .get(&id)
                    .ok_or_else(|| Error::UnknownServer(id.clone()))?;
                if !entry.leftover {
                    return Err(Error::InvalidState(
                        "Nothing was left running by an earlier run.".into(),
                    ));
                }
                (entry.config.backend, entry.config.recipe.clone())
            };
            match backend {
                BackendKind::Native => {
                    let folder = inner.paths.server(&id);
                    let recipe = inner.recipe(&recipe);
                    blocking(move || supervisor::end_leftover_process(&folder, recipe.as_ref()))
                        .await?;
                }
                BackendKind::Docker => {
                    let docker = docker::connect().await?;
                    docker::remove(&docker, &format!("raptr-{id}")).await;
                }
            }
            if let Some(entry) = lock(&inner.servers).get_mut(&id) {
                entry.leftover = false;
            }
            inner.say(&id, "Ended what an earlier run left running.".into());
            inner.set_state(&id, ServerState::Offline, None);
            Ok(())
        })
    }

    /// Deletes a stopped server and its whole folder, worlds included.
    pub fn delete(&self, id: &str) -> impl Future<Output = Result<()>> + 'static {
        let inner = self.inner.clone();
        let id = id.to_string();
        self.spawn(async move {
            // The check and the claim are one step, so nothing can start meanwhile.
            inner.claim_stopped(&id, "Deleting…", "Stop the server first.")?;
            let folder = inner.paths.server(&id);
            if let Err(e) = tokio::fs::remove_dir_all(&folder).await {
                let _ = inner.set_busy(&id, None);
                return Err(Error::io("delete", &folder)(e));
            }
            let _ = tokio::fs::remove_dir_all(inner.paths.blueprint(&id)).await;
            crate::storage::store::remove_record(&inner.paths, &id);
            // Its trash goes with it; backups stay.
            let (paths, trashed) = (inner.paths.clone(), id.clone());
            let _ = blocking(move || trash::empty(&paths, &trashed)).await;
            crate::storage::activity::remove(&inner.paths, &id);
            lock(&inner.servers).remove(&id);
            // Not shared any more, and its tunnel isn't handed to a new server.
            crate::integrations::playit::forget(&inner, &id);
            // Its links go; the databases stay, for another server or a restore.
            match crate::databases::servers::forget_server(&inner, &id) {
                Ok(true) => inner.emit(Event::DatabasesChanged),
                Ok(false) => {}
                Err(e) => tracing::warn!("couldn't remove {id}'s database links: {e}"),
            }
            inner.emit(Event::ServerDeleted { id: id.clone() });
            inner.emit(Event::ServersChanged);
            Ok(())
        })
    }

    /// Starts a server. A linked server due a sync syncs first, in the background.
    pub fn start(&self, id: &str) -> Result<()> {
        if super::blueprint::due(&self.inner, id) {
            self.inner.check_not_busy(id)?;
            if self.inner.state(id)?.can_stop() {
                return Err(Error::InvalidState("It's already running.".into()));
            }
            let (inner, id) = (self.inner.clone(), id.to_string());
            self.inner
                .rt
                .spawn(super::blueprint::sync_then_start(inner, id));
            return Ok(());
        }
        self.inner.start(id)?;
        if super::blueprint::once_waiting(&self.inner, id) {
            self.inner.rt.spawn(super::blueprint::once_after_start(
                self.inner.clone(),
                id.to_string(),
            ));
        }
        Ok(())
    }

    /// Says yes to starting a server that came from a file (see
    /// [`ServerConfig::ask_before_start`](crate::ServerConfig)), so it can start.
    pub fn allow_start(&self, id: &str) -> Result<()> {
        self.inner.modify_config(id, |c| {
            c.ask_before_start = false;
            Ok(())
        })
    }

    /// Starts the server once without getting its linked databases ready: for when a
    /// database host won't start and the server should run anyway.
    pub fn start_without_databases(&self, id: &str) -> Result<()> {
        self.inner.start_as(id, false, false)
    }

    /// Sends the stop command, and kills the server if it hasn't exited in time.
    pub fn stop(&self, id: &str) -> Result<()> {
        self.inner.stop(id)
    }

    /// Ends the process and everything it started, right away. Unsaved changes are lost.
    pub fn kill(&self, id: &str) -> Result<()> {
        if self.inner.cancel_install(id) {
            return Ok(());
        }
        let mut servers = lock(&self.inner.servers);
        let entry = servers
            .get_mut(id)
            .ok_or_else(|| Error::UnknownServer(id.into()))?;
        if let Some(process) = &entry.process {
            // The user ended it on purpose: that's a stop, not a crash.
            let changed = entry.state != ServerState::Stopping;
            entry.state = ServerState::Stopping;
            process.kill.notify_one();
            drop(servers);
            self.inner.note_power(id, Some("kill"));
            if changed {
                self.inner.emit_state(id);
            }
        } else if entry.state == ServerState::Starting {
            // No process yet (downloading Java or the image): like stop, the
            // supervisor sees Stopping and doesn't start it.
            entry.state = ServerState::Stopping;
            drop(servers);
            self.inner.emit_state(id);
        }
        Ok(())
    }

    /// Types `command` into the server's console.
    pub fn send_command(&self, id: &str, command: &str) -> Result<()> {
        self.inner.send_command(id, command)
    }
}

/// Why a server that came from a file waits for a yes before its first start.
pub(crate) const FROM_A_FILE: &str =
    "This server came from a file. Starting it runs its programs on your computer.";

impl Inner {
    pub fn start(self: &Arc<Self>, id: &str) -> Result<()> {
        self.start_as(id, false, true)
    }

    /// Starts the server as a step of a job that holds its busy state (a safe update).
    pub(crate) fn start_for_job(self: &Arc<Self>, id: &str) -> Result<()> {
        self.start_as(id, true, true)
    }

    fn start_as(self: &Arc<Self>, id: &str, job: bool, databases: bool) -> Result<()> {
        {
            let mut servers = lock(&self.servers);
            let entry = servers
                .get_mut(id)
                .ok_or_else(|| Error::UnknownServer(id.into()))?;
            if let Some(busy) = entry.busy.as_ref().filter(|_| !job) {
                return Err(Error::InvalidState(format!("Wait until it's done: {busy}")));
            }
            if entry.leftover {
                return Err(Error::InvalidState(super::state::LEFTOVER.into()));
            }
            if entry.config.ask_before_start {
                return Err(Error::InvalidState(FROM_A_FILE.into()));
            }
            if !entry.state.can_start() {
                return Err(Error::InvalidState(format!(
                    "Can't start a server that is {}.",
                    entry.state.label().to_lowercase()
                )));
            }
            entry.state = ServerState::Starting;
            entry.last_error = None;
        }
        // Started as it is: a restore cut short isn't mentioned again.
        let _ = std::fs::remove_file(
            self.paths
                .server(id)
                .join(crate::storage::backup::RESTORING),
        );
        self.note_power(id, None);
        self.clear_diagnosis(id);
        self.emit(Event::StateChanged {
            id: id.into(),
            state: ServerState::Starting,
            error: None,
        });
        self.rt
            .spawn(supervisor::run(self.clone(), id.to_string(), databases));
        Ok(())
    }

    pub fn restart(self: &Arc<Self>, id: &str) -> Result<()> {
        // Like start: a job holding the server (a safe update watching it) owns its state.
        self.check_not_busy(id)?;
        if !self.state(id)?.can_stop() {
            return Err(Error::InvalidState("The server isn't running.".into()));
        }
        self.say(id, "Restarting…".into());
        let process = self.process(id);
        let (stop, timeout) = self.stop_of(id);
        if let Some(entry) = lock(&self.servers).get_mut(id) {
            entry.state = ServerState::Stopping;
        }
        self.note_power(id, Some("restart"));
        self.emit_state(id);
        if let Some(process) = &process {
            if StopSignal::of(&stop).is_some() {
                process.signal.notify_one();
            } else {
                let _ = process.stdin.send(stop);
            }
        }
        let inner = self.clone();
        let id = id.to_string();
        self.rt.spawn(activity::keep_actor(async move {
            let started = Instant::now();
            loop {
                tokio::time::sleep(Duration::from_millis(500)).await;
                match inner.state(&id) {
                    Ok(ServerState::Offline) => break,
                    Ok(ServerState::Stopping) if started.elapsed() > timeout => {
                        if let Some(p) = inner.process(&id) {
                            p.kill.notify_one();
                        }
                    }
                    Ok(_) if started.elapsed() > timeout * 2 => return,
                    Err(_) => return,
                    _ => {}
                }
            }
            if let Err(e) = inner.start(&id) {
                inner.say(&id, format!("Couldn't start again: {e}"));
            }
        }));
        Ok(())
    }

    /// Sends the stop command, and kills the server if it hasn't exited in time (30
    /// seconds, or the recipe's `stop_timeout`).
    pub fn stop(self: &Arc<Self>, id: &str) -> Result<()> {
        if self.cancel_install(id) {
            return Ok(());
        }
        let process = {
            let mut servers = lock(&self.servers);
            let entry = servers
                .get_mut(id)
                .ok_or_else(|| Error::UnknownServer(id.into()))?;
            if !entry.state.can_stop() {
                return Ok(());
            }
            entry.state = ServerState::Stopping;
            entry.process.clone()
        };
        self.note_power(id, None);
        self.emit_state(id);
        // No process yet (still downloading Java, or spawning): the supervisor sees
        // Stopping before it spawns, or right after (see `attach_process`).
        if let Some(process) = process {
            self.send_stop(id, process);
        }
        Ok(())
    }

    /// Sends the stop command to a server that was told to stop before its process
    /// existed.
    pub fn deliver_stop(self: &Arc<Self>, id: &str) {
        if let Some(process) = self.process(id) {
            self.send_stop(id, process);
        }
    }

    /// The server's stop (a console command or a signal) and how long it may take.
    pub(crate) fn stop_of(&self, id: &str) -> (String, Duration) {
        self.config(id)
            .ok()
            .and_then(|c| self.recipe(&c.recipe))
            .map_or_else(
                || ("stop".to_string(), DEFAULT_STOP_TIMEOUT),
                |r| {
                    let timeout = r.stop_timeout();
                    (r.startup.stop, timeout)
                },
            )
    }

    fn send_stop(self: &Arc<Self>, id: &str, process: ProcessHandle) {
        let (stop_command, timeout) = self.stop_of(id);
        self.say(id, "Stopping the server…".into());
        if StopSignal::of(&stop_command).is_some() {
            process.signal.notify_one();
        } else {
            let _ = process.stdin.send(stop_command);
        }
        self.kill_if_still_running(id, process, timeout);
    }

    /// Kills the server if this process hasn't exited after `timeout`.
    fn kill_if_still_running(
        self: &Arc<Self>,
        id: &str,
        process: ProcessHandle,
        timeout: Duration,
    ) {
        let inner = self.clone();
        let id = id.to_string();
        self.rt.spawn(async move {
            tokio::time::sleep(timeout).await;
            if inner.is_same_process(&id, process.generation) {
                inner.say(
                    &id,
                    format!(
                        "The server didn't stop in {}, so it was killed.",
                        crate::catalog::recipe::duration_text(timeout)
                    ),
                );
                process.kill.notify_one();
            }
        });
    }

    /// Types `command` into the server's console.
    /// Tells every player `text` with the game's own command (`say`, `ServerChat`).
    pub fn announce(&self, id: &str, text: &str) -> Result<()> {
        let line = self
            .config(id)
            .ok()
            .and_then(|c| self.recipe(&c.recipe))
            .and_then(|r| r.announce_line(text.trim()))
            .ok_or_else(|| {
                Error::InvalidState("This game can't show messages to players.".into())
            })?;
        self.send_command(id, &line)
    }

    pub fn send_command(&self, id: &str, command: &str) -> Result<()> {
        let command = command.trim();
        if command.is_empty() {
            return Ok(());
        }
        if let Some(recipe) = self.config(id).ok().and_then(|c| self.recipe(&c.recipe))
            && !recipe.takes_commands()
        {
            return Err(Error::InvalidState(format!(
                "{} takes no console commands; change its settings instead.",
                recipe.name
            )));
        }
        let (process, stopping) = {
            let mut servers = lock(&self.servers);
            let entry = servers
                .get_mut(id)
                .ok_or_else(|| Error::UnknownServer(id.into()))?;
            let process = entry
                .process
                .clone()
                .filter(|_| entry.state.accepts_commands())
                .ok_or_else(|| Error::InvalidState("The server isn't running.".into()))?;
            // Typing the stop command is a normal stop, not a crash.
            let stopping = self
                .recipe(&entry.config.recipe)
                .is_some_and(|r| r.startup.stop == command);
            if stopping {
                entry.state = ServerState::Stopping;
            }
            (process, stopping)
        };
        if stopping {
            self.note_power(id, None);
            self.emit_state(id);
        }
        self.emit(Event::Console {
            id: id.into(),
            line: ConsoleLine {
                source: LineSource::Raptr,
                text: format!("> {command}"),
            },
        });
        process
            .stdin
            .send(command.to_string())
            .map_err(|_| Error::InvalidState("The server isn't running.".into()))?;
        // Typed (or a schedule's) stop gets the same deadline as the Stop button.
        if stopping && let Some(me) = self.me.upgrade() {
            let (_, timeout) = self.stop_of(id);
            me.kill_if_still_running(id, process, timeout);
        }
        Ok(())
    }
}

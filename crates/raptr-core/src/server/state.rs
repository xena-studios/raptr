//! Each server's live state: busy jobs, the process, crashes, stats and players,
//! config reads and writes, state transitions, and the events they send.

use std::time::{Duration, Instant};

use crate::catalog::recipe::Recipe;
use crate::model::{Players, Stats};
use crate::runtime::supervisor::ProcessHandle;
use crate::storage::store;
use crate::{ConsoleLine, Error, Event, LineSource, Result, ServerConfig, ServerState};

use super::{Entry, Inner, MAX_QUEUED_LOSSY, lock};

/// [`Inner::claim_install`] for an entry already locked.
pub(crate) fn claim_install_of(
    entry: &mut Entry,
) -> Option<futures_util::future::AbortRegistration> {
    if entry.state != ServerState::Installing {
        return None;
    }
    let (handle, registration) = futures_util::future::AbortHandle::new_pair();
    entry.install_task = Some(handle);
    Some(registration)
}

/// Why a server whose process an earlier run of Raptr left running can't start, be
/// restored, reinstalled or deleted.
pub(crate) const LEFTOVER: &str =
    "An earlier run of this server may still be running. End it first.";

/// Who asked for a start or stop, until its activity entry is written.
#[derive(Debug, Clone, Default)]
pub(crate) struct PowerNote {
    pub actor: Option<crate::storage::activity::Actor>,
    /// "kill" or "restart"; a plain start or stop when `None`.
    pub event: Option<&'static str>,
    pub detail: Option<String>,
}

impl Inner {
    /// Notes the install about to run for `id`, which must still be `Installing`:
    /// returns what makes its task abortable, or `None` when Stop or Kill cancelled it
    /// already (then it mustn't run). Checked and noted under one lock with
    /// [`Self::cancel_install`], so a cancel either finds this or is seen here.
    pub(crate) fn claim_install(
        &self,
        id: &str,
    ) -> Option<futures_util::future::AbortRegistration> {
        let mut servers = lock(&self.servers);
        let entry = servers.get_mut(id)?;
        claim_install_of(entry)
    }

    /// Cancels an install (Stop and Kill do this): one that runs is stopped, and one
    /// about to start never does ([`Self::claim_install`]). Returns whether there was
    /// one.
    pub fn cancel_install(&self, id: &str) -> bool {
        let task = {
            let mut servers = lock(&self.servers);
            match servers.get_mut(id) {
                Some(entry) if entry.state == ServerState::Installing => {
                    entry.state = ServerState::InstallFailed;
                    entry.last_error = Some("The install was cancelled.".into());
                    entry.install_task.take()
                }
                _ => return false,
            }
        };
        if let Some(task) = task {
            task.abort();
        }
        self.say(id, "The install was cancelled.".into());
        self.emit_state(id);
        true
    }

    /// Moves a stopped server to `Installing`, failing if it runs, installs, is busy, or
    /// an earlier run left its process running.
    /// The check and the change happen under one lock.
    pub fn begin_install(&self, id: &str) -> Result<()> {
        {
            let mut servers = lock(&self.servers);
            let entry = servers
                .get_mut(id)
                .ok_or_else(|| Error::UnknownServer(id.into()))?;
            if entry.state.can_kill() || entry.state == ServerState::Installing {
                return Err(Error::InvalidState("Stop the server first.".into()));
            }
            if entry.leftover {
                return Err(Error::InvalidState(LEFTOVER.into()));
            }
            if let Some(busy) = &entry.busy {
                return Err(Error::InvalidState(format!("Wait until it's done: {busy}")));
            }
            entry.state = ServerState::Installing;
            entry.last_error = None;
        }
        self.clear_diagnosis(id);
        self.emit_state(id);
        Ok(())
    }

    /// Takes the busy state for a job that needs the server stopped (restore, delete),
    /// checking both in one step so a start can't slip in between. Refused while an
    /// earlier run's process may still be running.
    pub fn claim_stopped(&self, id: &str, busy: &str, running_message: &str) -> Result<()> {
        {
            let mut servers = lock(&self.servers);
            let entry = servers
                .get_mut(id)
                .ok_or_else(|| Error::UnknownServer(id.into()))?;
            if entry.state.can_kill() || entry.state == ServerState::Installing {
                return Err(Error::InvalidState(running_message.into()));
            }
            if entry.leftover {
                return Err(Error::InvalidState(LEFTOVER.into()));
            }
            if let Some(current) = &entry.busy {
                return Err(Error::InvalidState(format!(
                    "Wait until it's done: {current}"
                )));
            }
            entry.busy = Some(busy.to_string());
        }
        self.emit(Event::BusyChanged {
            id: id.into(),
            busy: Some(busy.to_string()),
        });
        Ok(())
    }

    /// Marks a long job as running, failing if another one is. Clear it with `None`.
    pub fn set_busy(&self, id: &str, busy: Option<String>) -> Result<()> {
        {
            let mut servers = lock(&self.servers);
            let entry = servers
                .get_mut(id)
                .ok_or_else(|| Error::UnknownServer(id.into()))?;
            if busy.is_some()
                && let Some(current) = &entry.busy
            {
                return Err(Error::InvalidState(format!(
                    "Wait until it's done: {current}"
                )));
            }
            entry.busy = busy.clone();
        }
        self.emit(Event::BusyChanged {
            id: id.into(),
            busy,
        });
        Ok(())
    }

    /// Fails while an earlier run of Raptr may have left the server's process running.
    pub fn check_no_leftover(&self, id: &str) -> Result<()> {
        if lock(&self.servers).get(id).is_some_and(|e| e.leftover) {
            return Err(Error::InvalidState(LEFTOVER.into()));
        }
        Ok(())
    }

    /// Fails while a restore runs (its busy state is "Restoring…"), so the backup it
    /// reads can't be deleted under it.
    pub fn check_not_restoring(&self, id: &str) -> Result<()> {
        match lock(&self.servers).get(id).and_then(|e| e.busy.clone()) {
            Some(busy) if busy.starts_with("Restoring") => {
                Err(Error::InvalidState(format!("Wait until it's done: {busy}")))
            }
            _ => Ok(()),
        }
    }

    pub fn check_not_busy(&self, id: &str) -> Result<()> {
        match lock(&self.servers).get(id).and_then(|e| e.busy.clone()) {
            Some(busy) => Err(Error::InvalidState(format!("Wait until it's done: {busy}"))),
            None => Ok(()),
        }
    }

    /// Notes that an earlier run of Raptr left this server's process or container
    /// running, so it can't start until that's ended.
    pub fn mark_leftover(&self, id: &str) {
        if let Some(entry) = lock(&self.servers).get_mut(id) {
            entry.leftover = true;
        }
    }

    pub fn process(&self, id: &str) -> Option<ProcessHandle> {
        lock(&self.servers).get(id).and_then(|e| e.process.clone())
    }

    /// Records a crash; returns whether auto-restart should try again.
    pub fn record_crash(&self, id: &str) -> bool {
        let mut servers = lock(&self.servers);
        let Some(entry) = servers.get_mut(id) else {
            return false;
        };
        let now = Instant::now();
        entry.crashes.push_back(now);
        while entry
            .crashes
            .front()
            .is_some_and(|t| now.duration_since(*t) > Duration::from_secs(600))
        {
            entry.crashes.pop_front();
        }
        entry.config.auto_restart && entry.crashes.len() <= 3
    }

    pub fn set_stats(&self, id: &str, stats: Option<Stats>) {
        if let Some(entry) = lock(&self.servers).get_mut(id) {
            entry.stats = stats;
        }
        self.emit(Event::Stats {
            id: id.into(),
            stats,
        });
    }

    /// Running Minecraft Java servers that are ready, and their ports, for player counts.
    pub fn minecraft_ports(&self) -> Vec<(String, u16)> {
        let running: Vec<(String, ServerConfig)> = lock(&self.servers)
            .iter()
            .filter(|(_, e)| e.state == ServerState::Running)
            .map(|(id, e)| (id.clone(), e.config.clone()))
            .collect();
        running
            .into_iter()
            .filter_map(|(id, config)| {
                let recipe = self.recipe(&config.recipe)?;
                recipe.game.starts_with("Minecraft: Java").then_some(())?;
                Some((id, recipe.main_port(&config.values)?))
            })
            .collect()
    }

    /// Running Minecraft Bedrock servers and their ports, for the server-list ping.
    pub fn bedrock_ports(&self) -> Vec<(String, u16)> {
        let running: Vec<(String, ServerConfig)> = lock(&self.servers)
            .iter()
            .filter(|(_, e)| e.state == ServerState::Running)
            .map(|(id, e)| (id.clone(), e.config.clone()))
            .collect();
        running
            .into_iter()
            .filter_map(|(id, config)| {
                let recipe = self.recipe(&config.recipe)?;
                (crate::minecraft::players::Edition::of(&recipe)
                    == Some(crate::minecraft::players::Edition::Bedrock))
                .then_some(())?;
                Some((id, recipe.main_port(&config.values)?))
            })
            .collect()
    }

    /// Running egg servers that answer Steam's player query, and the port to ask.
    pub fn source_query_ports(&self) -> Vec<(String, u16)> {
        let running: Vec<(String, ServerConfig)> = lock(&self.servers)
            .iter()
            .filter(|(_, e)| e.state == ServerState::Running)
            .map(|(id, e)| (id.clone(), e.config.clone()))
            .collect();
        running
            .into_iter()
            .filter_map(|(id, config)| {
                let recipe = self.recipe(&config.recipe)?;
                Some((id, recipe.source_query_port(&config.values)?))
            })
            .collect()
    }

    pub fn is_running(&self, id: &str) -> bool {
        lock(&self.servers)
            .get(id)
            .is_some_and(|e| e.process.is_some())
    }

    /// Whether any server is starting, running or stopping.
    pub fn any_running(&self) -> bool {
        lock(&self.servers).values().any(|e| e.state.can_kill())
    }

    /// Running servers' process ids.
    pub fn running_pids(&self) -> Vec<(String, u32)> {
        lock(&self.servers)
            .iter()
            .filter_map(|(id, e)| Some((id.clone(), e.process.as_ref()?.pid?)))
            .collect()
    }

    pub fn server_ids(&self) -> Vec<String> {
        lock(&self.servers).keys().cloned().collect()
    }

    /// Saves what a server made from a library egg points at (`<id>.json` naming the
    /// entry, so it follows the app's copy of the egg) and makes it available now.
    pub fn save_library_stub(&self, recipe: Recipe, library_id: &str) -> Result<Recipe> {
        let dir = self.paths.eggs();
        std::fs::create_dir_all(&dir).map_err(Error::io("create folder", &dir))?;
        let dest = dir.join(format!("{}.json", recipe.id));
        let stub = crate::catalog::egg::library_stub(library_id);
        store::write_atomic(&dest, stub.as_bytes())?;
        Ok(self.register_recipe(recipe))
    }

    /// Makes a recipe available now, replacing one with the same id (its files are
    /// already saved).
    pub fn register_recipe(&self, recipe: Recipe) -> Recipe {
        let mut recipes = self.recipes.write().unwrap();
        recipes.retain(|r| r.id != recipe.id);
        recipes.push(recipe.clone());
        drop(recipes);
        self.emit(Event::ServersChanged);
        recipe
    }

    pub fn recipe(&self, id: &str) -> Option<Recipe> {
        self.recipes
            .read()
            .unwrap()
            .iter()
            .find(|r| r.id == id)
            .cloned()
    }

    /// Running servers' containers.
    pub fn running_containers(&self) -> Vec<(String, bollard::Docker, String)> {
        lock(&self.servers)
            .iter()
            .filter_map(|(id, e)| {
                let (docker, name) = e.process.as_ref()?.container.clone()?;
                Some((id.clone(), docker, name))
            })
            .collect()
    }

    pub fn emit(&self, event: Event) {
        self.note_event(&event);
        if matches!(event, Event::StateChanged { .. }) {
            // The stats loop sleeps while nothing runs; a start wakes it.
            self.stats_wake.notify_one();
        }
        if let Some(tap) = self.tap.read().unwrap().as_ref() {
            tap(&event);
        }
        // The chatty events are dropped first if nobody is reading them; past
        // MAX_QUEUED everything is (try_send fails), so an unread queue can't grow.
        if matches!(
            event,
            Event::Console { .. } | Event::Stats { .. } | Event::DbHostStats { .. }
        ) && self.events.len() >= MAX_QUEUED_LOSSY
        {
            return;
        }
        let _ = self.events.try_send(event);
    }

    /// A line from Raptr in the server's console.
    pub fn say(&self, id: &str, text: String) {
        self.emit(Event::Console {
            id: id.into(),
            line: ConsoleLine {
                source: LineSource::Raptr,
                text,
            },
        });
    }

    pub fn config(&self, id: &str) -> Result<ServerConfig> {
        lock(&self.servers)
            .get(id)
            .map(|e| e.config.clone())
            .ok_or_else(|| Error::UnknownServer(id.into()))
    }

    /// Changes a server's saved settings in one step: reads them, lets `change` edit
    /// them, saves them and shows them. Nothing is saved if `change` fails. Don't call
    /// it again from inside `change`.
    pub fn modify_config<T>(
        &self,
        id: &str,
        change: impl FnOnce(&mut ServerConfig) -> Result<T>,
    ) -> Result<T> {
        let _one_at_a_time = lock(&self.config_lock);
        if lock(&self.servers).get(id).is_some_and(|e| e.broken) {
            return Err(Error::InvalidState(format!(
                "Its settings ({}) can't be read, so they can't be changed. Fix that file \
                 and open Raptr again, or delete the server.",
                store::CONFIG_FILE
            )));
        }
        let mut config = self.config(id)?;
        let out = change(&mut config)?;
        store::save(&self.paths, &config)?;
        if let Some(entry) = lock(&self.servers).get_mut(id) {
            entry.config = config;
        }
        self.emit(Event::ServersChanged);
        Ok(out)
    }

    pub fn state(&self, id: &str) -> Result<ServerState> {
        lock(&self.servers)
            .get(id)
            .map(|e| e.state)
            .ok_or_else(|| Error::UnknownServer(id.into()))
    }

    pub fn set_state(&self, id: &str, state: ServerState, error: Option<String>) {
        let before = match lock(&self.servers).get_mut(id) {
            Some(entry) => {
                let before = entry.state;
                entry.state = state;
                entry.last_error = error.clone();
                Some(before)
            }
            None => None,
        };
        if let Some(before) = before {
            self.on_state_change(id, before, state, error.as_deref());
        }
        self.emit(Event::StateChanged {
            id: id.into(),
            state,
            error,
        });
    }

    /// This `Inner`, for background work that mustn't keep it alive.
    pub(crate) fn weak(&self) -> std::sync::Weak<Inner> {
        self.me.clone()
    }

    /// Runs the schedules set off by finishing a start or by a crash.
    fn run_triggers(&self, id: &str, before: ServerState, now: ServerState) {
        use crate::schedules::Trigger;
        let trigger = match (before, now) {
            (ServerState::Starting, ServerState::Running) => Trigger::Started,
            (b, ServerState::Crashed) if b != ServerState::Crashed => Trigger::Crashed,
            _ => return,
        };
        if let Some(me) = self.me.upgrade() {
            crate::schedules::on_trigger(&me, id, trigger);
        }
    }

    /// The activity log and webhook alerts, for state changes worth telling.
    fn on_state_change(
        &self,
        id: &str,
        before: ServerState,
        now: ServerState,
        error: Option<&str>,
    ) {
        crate::integrations::playit::on_state(self, id, now);
        self.run_triggers(id, before, now);
        use crate::integrations::alerts::AlertEvent;
        use crate::storage::activity::{self, Kind};
        let name = self
            .config(id)
            .map(|c| c.name)
            .unwrap_or_else(|_| id.to_string());
        let (event, alert) = match (before, now) {
            (ServerState::Starting, ServerState::Running) => {
                let note = self.take_power_note(id);
                (
                    activity::Event::new(Kind::Power, "Started")
                        .event("start")
                        .actor(note.actor)
                        .maybe_detail(note.detail),
                    Some(AlertEvent::Started),
                )
            }
            (ServerState::Stopping | ServerState::Running, ServerState::Offline) => {
                let note = self.take_power_note(id);
                let event = note.event.unwrap_or("stop");
                let text = match event {
                    "kill" => "Killed",
                    "restart" => "Stopped to restart",
                    _ => "Stopped",
                };
                (
                    activity::Event::new(Kind::Power, text)
                        .event(event)
                        .actor(note.actor)
                        .maybe_detail(note.detail),
                    Some(AlertEvent::Stopped),
                )
            }
            (_, ServerState::Crashed) => {
                self.take_power_note(id);
                (
                    activity::Event::new(
                        Kind::Crash,
                        format!("Crashed: {}", error.unwrap_or("it stopped unexpectedly")),
                    )
                    .event("crash")
                    .actor(None),
                    Some(AlertEvent::Crashed),
                )
            }
            (ServerState::Installing, ServerState::Offline) => (
                activity::Event::new(Kind::Install, "Installed").event("install"),
                None,
            ),
            (_, ServerState::InstallFailed) => (
                activity::Event::new(
                    Kind::Install,
                    format!("Install failed: {}", error.unwrap_or("unknown error")),
                )
                .event("install_failed"),
                None,
            ),
            _ => return,
        };
        let text = event.clone().into_entry().text;
        self.log(id, event);
        if let Some(event) = alert {
            let settings = crate::storage::settings::load(&self.paths);
            if crate::integrations::alerts::wanted(&settings, event) {
                let http = self.http.clone();
                let message = format!("**{name}** · {text}");
                self.rt.spawn(async move {
                    crate::integrations::alerts::send(&http, &settings, &message).await
                });
            }
        }
    }

    /// Adds an entry to the server's activity log.
    pub fn log(&self, id: &str, event: crate::storage::activity::Event) {
        event.record(&self.paths, id);
        self.emit(Event::Activity { id: id.into() });
    }

    /// Remembers who asked for the start or stop that's coming (and how: "kill",
    /// "restart"), for its activity entry.
    pub(crate) fn note_power(&self, id: &str, event: Option<&'static str>) {
        if let Some(entry) = lock(&self.servers).get_mut(id) {
            entry.power_note = Some(PowerNote {
                actor: crate::storage::activity::current_actor(),
                event,
                detail: crate::storage::activity::current_reason().map(|r| format!("Reason: {r}")),
            });
        }
    }

    /// Adds why to the coming start or stop's activity entry.
    pub(crate) fn note_power_detail(&self, id: &str, detail: String) {
        if let Some(entry) = lock(&self.servers).get_mut(id) {
            entry
                .power_note
                .get_or_insert_with(PowerNote::default)
                .detail = Some(detail);
        }
    }

    fn take_power_note(&self, id: &str) -> PowerNote {
        lock(&self.servers)
            .get_mut(id)
            .and_then(|e| e.power_note.take())
            .unwrap_or_default()
    }

    pub fn set_players(&self, id: &str, players: Option<Players>) {
        let changed = match lock(&self.servers).get_mut(id) {
            Some(entry) if entry.players != players => {
                entry.players = players.clone();
                true
            }
            _ => false,
        };
        if changed {
            self.emit(Event::Players {
                id: id.into(),
                players,
            });
        }
    }

    /// Who's on now, as last counted.
    pub(crate) fn server_players(&self, id: &str) -> Option<Players> {
        lock(&self.servers).get(id).and_then(|e| e.players.clone())
    }

    /// Someone joined or left a game counted from its console.
    pub(crate) fn console_player(&self, id: &str, name: &str, joined: bool) {
        let mut players = lock(&self.servers)
            .get(id)
            .and_then(|e| e.players.clone())
            .unwrap_or_else(|| Players {
                online: 0,
                max: self.console_players_max(id),
                names: Vec::new(),
            });
        players.names.retain(|n| n != name);
        if joined {
            players.names.push(name.to_string());
        }
        players.online = u32::try_from(players.names.len()).unwrap_or(u32::MAX);
        crate::storage::activity::note_players(&self.paths, id, players.online);
        self.set_players(id, Some(players));
    }

    /// A Minecraft server said someone joined or left (a kick, a ban, a lost connection
    /// included): who's on changes now, not at the next ping, which can be 10 seconds
    /// away. The ping still has the last word.
    pub(crate) fn minecraft_presence(
        &self,
        id: &str,
        presence: &crate::minecraft::players::Presence,
    ) {
        use crate::minecraft::players::Presence;
        let mut players = lock(&self.servers).get(id).and_then(|e| e.players.clone());
        let changed = match (presence, players.as_mut()) {
            (Presence::Left(name), Some(p)) => {
                let before = p.names.len();
                p.names.retain(|n| n != name);
                // On the list, or not in the ping's sample (it shares at most 12 names).
                if p.names.len() < before || p.online as usize > before {
                    p.online = p.online.saturating_sub(1);
                    true
                } else {
                    false
                }
            }
            (Presence::Left(_), None) => false,
            (Presence::Joined(name), Some(p)) => {
                // A sample that leaves people out may be missing them already: the ping
                // counts them.
                if p.names.contains(name) || p.online as usize > p.names.len() {
                    false
                } else {
                    p.names.push(name.clone());
                    p.online = p.online.saturating_add(1);
                    true
                }
            }
            (Presence::Joined(name), None) => {
                players = Some(crate::model::Players {
                    online: 1,
                    max: self.properties_max_players(id),
                    names: vec![name.clone()],
                });
                true
            }
        };
        if changed {
            self.set_players(id, players);
        }
    }

    /// `max-players` from the server's `server.properties`; 0 when it isn't there.
    fn properties_max_players(&self, id: &str) -> u32 {
        self.server_text(id, "server.properties")
            .ok()
            .and_then(|text| crate::minecraft::worlds::property(&text, "max-players"))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    }

    /// The most players a console-counted game takes: its `max` variable, or one with
    /// a usual name (`MAX_PLAYERS`, `PLAYERS`, `MAX_SLOTS`); 0 when there's none.
    pub(crate) fn console_players_max(&self, id: &str) -> u32 {
        let Ok(config) = self.config(id) else {
            return 0;
        };
        let Some(recipe) = self.recipe(&config.recipe) else {
            return 0;
        };
        let named = recipe.console_players.as_ref().and_then(|c| c.max.clone());
        named
            .into_iter()
            .chain(["MAX_PLAYERS", "PLAYERS", "MAX_SLOTS", "MAXPLAYERS"].map(String::from))
            .find_map(|key| {
                let v = recipe.variables.iter().find(|v| v.key == key)?;
                config
                    .values
                    .get(&key)
                    .unwrap_or(&v.default)
                    .trim()
                    .parse()
                    .ok()
            })
            .unwrap_or(0)
    }

    pub fn set_java_hint(&self, id: &str, major: Option<u32>) {
        if let Some(entry) = lock(&self.servers).get_mut(id) {
            entry.java_hint = major;
        }
        self.emit(Event::JavaHint {
            id: id.into(),
            major,
        });
    }

    /// Moves `from` to `to` only if the server is still in `from`.
    pub fn transition(&self, id: &str, from: ServerState, to: ServerState) -> bool {
        let changed = match lock(&self.servers).get_mut(id) {
            Some(entry) if entry.state == from => {
                entry.state = to;
                true
            }
            _ => false,
        };
        if changed {
            self.on_state_change(id, from, to, None);
            self.emit(Event::StateChanged {
                id: id.into(),
                state: to,
                error: None,
            });
        }
        changed
    }

    pub(crate) fn emit_state(&self, id: &str) {
        if let Some(entry) = lock(&self.servers).get(id) {
            self.emit(Event::StateChanged {
                id: id.into(),
                state: entry.state,
                error: entry.last_error.clone(),
            });
        }
    }

    /// Sets or clears the running process. Returns true if a process was attached to a
    /// server that was told to stop meanwhile: its stop press found nothing to send to.
    pub fn attach_process(&self, id: &str, process: Option<ProcessHandle>) -> bool {
        match lock(&self.servers).get_mut(id) {
            Some(entry) => {
                entry.process = process;
                entry.process.is_some() && entry.state == ServerState::Stopping
            }
            None => false,
        }
    }

    pub fn is_same_process(&self, id: &str, generation: u64) -> bool {
        lock(&self.servers)
            .get(id)
            .and_then(|e| e.process.as_ref())
            .is_some_and(|p| p.generation == generation)
    }
}

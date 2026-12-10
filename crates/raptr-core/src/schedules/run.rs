//! Running schedules: the once-a-minute `scheduler`, which runs what's due (and empties
//! old trash hourly), and one run of a schedule's steps, at most one at a time per
//! schedule.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, NaiveDateTime, Timelike};

use super::*;
/// Schedules with a run in progress, by data folder, server and schedule.
static RUNNING: Mutex<Option<HashSet<(PathBuf, String, String)>>> = Mutex::new(None);
/// The last minute `tick` checked, per data folder.
static LAST_TICK: Mutex<Option<HashMap<PathBuf, NaiveDateTime>>> = Mutex::new(None);

/// Marks a run as in progress until dropped.
pub(super) struct RunGuard(PathBuf, String, String);

impl RunGuard {
    pub(super) fn claim(inner: &Inner, id: &str, schedule: &str) -> Option<Self> {
        let key = (
            inner.paths.root().to_path_buf(),
            id.to_string(),
            schedule.to_string(),
        );
        let mut running = RUNNING.lock().unwrap();
        running
            .get_or_insert_with(HashSet::new)
            .insert(key.clone())
            .then(|| RunGuard(key.0, key.1, key.2))
    }
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        if let Some(running) = RUNNING.lock().unwrap().as_mut() {
            running.remove(&(self.0.clone(), self.1.clone(), self.2.clone()));
        }
    }
}

pub(super) fn is_running(inner: &Inner, id: &str, schedule: &str) -> bool {
    RUNNING.lock().unwrap().as_ref().is_some_and(|r| {
        r.contains(&(
            inner.paths.root().to_path_buf(),
            id.to_string(),
            schedule.to_string(),
        ))
    })
}

/// The one scheduler loop: runs due schedules once a minute, and once an hour (at
/// minute 0) lets the trash go of what's older than 7 days.
pub(crate) async fn scheduler(inner: Arc<Inner>) {
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        let now = Local::now();
        tick_at(&inner, now.naive_local());
        if now.minute() != 0 {
            continue;
        }
        for id in inner.server_ids() {
            let pruned = crate::storage::trash::prune(&inner.paths, &id);
            if pruned > 0 {
                tracing::info!("emptied {pruned} old trash entries for {id}");
            }
        }
    }
}

/// Checks every minute since the last tick (up to 10), so a late tick doesn't skip one.
pub(super) fn tick_at(inner: &Arc<Inner>, now: NaiveDateTime) {
    let now = minute_of(now);
    let root = inner.paths.root().to_path_buf();
    let previous = LAST_TICK
        .lock()
        .unwrap()
        .get_or_insert_with(HashMap::new)
        .insert(root, now);
    let earliest = now - chrono::Duration::minutes(9);
    let first = previous
        .map(|p| p + chrono::Duration::minutes(1))
        .filter(|p| *p > earliest)
        .unwrap_or(now)
        .min(now);
    let minutes: Vec<NaiveDateTime> = std::iter::successors(Some(first), |m| {
        Some(*m + chrono::Duration::minutes(1)).filter(|m| *m <= now)
    })
    .collect();

    for id in inner.server_ids() {
        let Ok(config) = inner.config(&id) else {
            continue;
        };
        for schedule in &config.schedules {
            let Some(minute) = minutes.iter().find(|m| schedule.is_due_at(**m)) else {
                continue;
            };
            let running = inner.state(&id).is_ok_and(|s| s == ServerState::Running);
            if schedule.only_when_running && !running && !schedule.starts_server() {
                continue;
            }
            if is_running(inner, &id, &schedule.id) {
                inner.say(
                    &id,
                    format!(
                        "Schedule \"{}\" is still running, so this run was skipped.",
                        schedule.name
                    ),
                );
                continue;
            }
            let ran_at = Local
                .from_local_datetime(minute)
                .earliest()
                .unwrap_or_else(Local::now);
            mark_run(inner, &id, &schedule.id, ran_at);
            spawn_run(inner, &id, schedule.clone());
        }
    }
}

pub(super) fn mark_run(inner: &Inner, id: &str, schedule: &str, at: DateTime<Local>) {
    let Ok(mut config) = inner.config(id) else {
        return;
    };
    if let Some(s) = config.schedules.iter_mut().find(|s| s.id == schedule) {
        s.last_run = Some(at);
        if let Err(e) = inner.update_config(config) {
            tracing::warn!("couldn't save the schedule's last run: {e}");
        }
    }
}

/// Starts a run in the background, unless one of this schedule is already going.
/// Call from inside the core's runtime.
fn spawn_run(inner: &Arc<Inner>, id: &str, schedule: Schedule) -> bool {
    let Some(guard) = RunGuard::claim(inner, id, &schedule.id) else {
        return false;
    };
    tokio::spawn(run_claimed(inner.clone(), id.to_string(), schedule, guard));
    true
}

pub(super) async fn run_claimed(
    inner: Arc<Inner>,
    id: String,
    schedule: Schedule,
    guard: RunGuard,
) {
    // Raptr's own automatic backups and updates are "auto"; the rest are schedules.
    let actor = if schedule.name.starts_with("Automatic ") {
        crate::storage::activity::Actor::Auto
    } else {
        crate::storage::activity::Actor::Schedule
    };
    crate::storage::activity::acting_as(actor, run(&inner, &id, &schedule)).await;
    // The run is over: release it, then say so, so a list fetched now shows it idle.
    drop(guard);
    inner.emit(crate::Event::ServersChanged);
}

/// Runs the steps in order. A failed step ends the run, and the activity log says why.
async fn run(inner: &Arc<Inner>, id: &str, schedule: &Schedule) {
    let name = &schedule.name;
    let total = schedule.steps.len();
    inner.say(id, format!("Running schedule \"{name}\"."));
    for (i, step) in schedule.steps.iter().enumerate() {
        inner.say(
            id,
            format!(
                "Schedule \"{name}\", step {} of {total}: {}",
                i + 1,
                step.summary()
            ),
        );
        if let Err(e) = run_step(inner, id, step).await {
            let text = format!(
                "Schedule \"{name}\" stopped at step {} ({}): {e}",
                i + 1,
                step.summary()
            );
            inner.say(id, text.clone());
            inner.log(
                id,
                crate::storage::activity::Event::new(Kind::Schedule, text)
                    .event("schedule_failed")
                    .subject(name.as_str()),
            );
            return;
        }
    }
    inner.say(id, format!("Schedule \"{name}\" is done."));
    inner.log(
        id,
        crate::storage::activity::Event::new(Kind::Schedule, format!("Ran schedule \"{name}\""))
            .event("schedule")
            .subject(name.as_str()),
    );
}

async fn run_step(inner: &Arc<Inner>, id: &str, step: &Step) -> Result<()> {
    match step {
        Step::Command { text } => inner.send_command(id, text),
        Step::Wait { seconds } => {
            tokio::time::sleep(Duration::from_secs((*seconds).into())).await;
            Ok(())
        }
        Step::Backup => crate::storage::backup::create(inner, id, true)
            .await
            .map(|_| ()),
        Step::Restart => {
            inner.restart(id)?;
            wait_until_started(inner, id, STOP_TIMEOUT * 2 + START_TIMEOUT).await
        }
        Step::Stop => stop(inner, id).await,
        Step::UpdateServer => {
            use crate::server::update::{self, UpdateOutcome};
            match update::run(inner, id, update::WATCH).await? {
                UpdateOutcome::UpToDate | UpdateOutcome::Updated { .. } => Ok(()),
                failed => Err(Error::InvalidState(failed.message())),
            }
        }
        Step::Start => match inner.state(id)? {
            ServerState::Running => {
                inner.say(id, "The server is already running.".into());
                Ok(())
            }
            ServerState::Starting => wait_until_started(inner, id, START_TIMEOUT).await,
            _ => {
                inner.start(id)?;
                wait_until_started(inner, id, START_TIMEOUT).await
            }
        },
    }
}

/// Waits for the server to be running after a start or restart. A restart passes
/// through Offline for a moment, so Offline only counts as failure if it stays.
async fn wait_until_started(inner: &Inner, id: &str, timeout: Duration) -> Result<()> {
    let began = Instant::now();
    let mut offline_since: Option<Instant> = None;
    loop {
        match inner.state(id)? {
            ServerState::Running => return Ok(()),
            ServerState::Crashed => {
                return Err(Error::InvalidState(
                    "The server crashed while starting.".into(),
                ));
            }
            ServerState::InstallFailed => {
                return Err(Error::InvalidState("The server isn't installed.".into()));
            }
            ServerState::Offline => {
                let since = *offline_since.get_or_insert_with(Instant::now);
                if since.elapsed() > Duration::from_secs(5) {
                    return Err(Error::InvalidState("The server didn't start again.".into()));
                }
            }
            _ => offline_since = None,
        }
        if began.elapsed() > timeout {
            return Err(Error::InvalidState(format!(
                "The server wasn't running after {} minutes.",
                timeout.as_secs() / 60
            )));
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

/// Sends the stop command (the engine kills the server after 30 seconds if it hangs)
/// and waits for the server to exit.
async fn stop(inner: &Arc<Inner>, id: &str) -> Result<()> {
    let state = inner.state(id)?;
    if state.can_stop() {
        inner.stop(id)?;
    } else if state != ServerState::Stopping {
        inner.say(id, "The server is already stopped.".into());
        return Ok(());
    }
    let began = Instant::now();
    loop {
        match inner.state(id)? {
            ServerState::Offline | ServerState::Crashed | ServerState::InstallFailed => {
                return Ok(());
            }
            _ if began.elapsed() > STOP_TIMEOUT + Duration::from_secs(15) => {
                return Err(Error::InvalidState("The server didn't stop.".into()));
            }
            _ => {}
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

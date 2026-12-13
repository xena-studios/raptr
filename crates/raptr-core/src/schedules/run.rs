//! Running schedules: the once-a-minute `scheduler`, which runs what's due (and empties
//! old trash hourly), and one run of a schedule's steps, at most one at a time per
//! schedule.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, NaiveDateTime, Timelike};

use super::*;
use crate::server::lock;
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
        let mut running = lock(&RUNNING);
        running
            .get_or_insert_with(HashSet::new)
            .insert(key.clone())
            .then(|| RunGuard(key.0, key.1, key.2))
    }
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        if let Some(running) = lock(&RUNNING).as_mut() {
            running.remove(&(self.0.clone(), self.1.clone(), self.2.clone()));
        }
    }
}

pub(super) fn is_running(inner: &Inner, id: &str, schedule: &str) -> bool {
    lock(&RUNNING).as_ref().is_some_and(|r| {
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
        // Big folders can take a while to delete: off the runtime's two threads.
        let (paths, ids) = (inner.paths.clone(), inner.server_ids());
        let _ = tokio::task::spawn_blocking(move || {
            for id in ids {
                let pruned = crate::storage::trash::prune(&paths, &id);
                if pruned > 0 {
                    tracing::info!("emptied {pruned} old trash entries for {id}");
                }
            }
        })
        .await;
    }
}

/// Checks every minute since the last tick (up to 10), so a late tick doesn't skip one.
pub(super) fn tick_at(inner: &Arc<Inner>, now: NaiveDateTime) {
    let now = minute_of(now);
    let root = inner.paths.root().to_path_buf();
    let previous = lock(&LAST_TICK)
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
    // Raptr just opened, or the computer slept: runs may have been missed meanwhile.
    let woke = previous.is_none_or(|p| now - p > chrono::Duration::minutes(10));

    for id in inner.server_ids() {
        let Ok(config) = inner.config(&id) else {
            continue;
        };
        for schedule in &config.schedules {
            let running = inner.state(&id).is_ok_and(|s| s == ServerState::Running);
            if schedule.only_when_running && !running && !schedule.starts_server() {
                continue;
            }
            if woke
                && let Some(missed) = missed_run(schedule, previous, first)
                && catch_up(inner, &id, schedule, missed, now)
            {
                continue;
            }
            let Some(minute) = minutes.iter().find(|m| schedule.is_due_at(**m)) else {
                continue;
            };
            start_run(inner, &id, schedule, to_local(*minute));
        }
    }
}

/// The first timed run, within the last week, that fell after the schedule's last run
/// and the last tick but before `first` (the first minute this tick checks): one missed
/// while Raptr was closed or the computer slept. None for one that never ran yet.
pub(super) fn missed_run(
    schedule: &Schedule,
    previous: Option<NaiveDateTime>,
    first: NaiveDateTime,
) -> Option<NaiveDateTime> {
    if !schedule.enabled || schedule.problem().is_some() {
        return None;
    }
    let after_last = minute_of(schedule.last_run?.naive_local()) + chrono::Duration::minutes(1);
    let from = [
        Some(after_last),
        previous.map(|p| minute_of(p) + chrono::Duration::minutes(1)),
        Some(first - chrono::Duration::days(7)),
    ]
    .into_iter()
    .flatten()
    .max()?;
    schedule.when.next_at_or_after(from).filter(|t| *t < first)
}

/// A missed run: a backup runs now (one, however many were missed); anything else (a
/// restart, a stop) would surprise people now, so the activity log says it was missed.
/// Returns whether it ran.
fn catch_up(
    inner: &Arc<Inner>,
    id: &str,
    schedule: &Schedule,
    missed: NaiveDateTime,
    now: NaiveDateTime,
) -> bool {
    let name = &schedule.name;
    let at = missed.format("%b %-d, %-I:%M %p");
    if schedule.is_backup() {
        inner.say(
            id,
            format!(
                "Schedule \"{name}\" missed its run at {at} (Raptr was closed or the computer \
                 was asleep), so it runs now."
            ),
        );
        start_run(inner, id, schedule, to_local(minute_of(now)));
        return true;
    }
    inner.log(
        id,
        crate::storage::activity::Event::new(
            crate::storage::activity::Kind::Schedule,
            format!(
                "Schedule \"{name}\" didn't run at {at}: Raptr was closed or the computer was \
                 asleep"
            ),
        )
        .event("schedule_missed")
        .subject(name.as_str()),
    );
    false
}

/// Starts a timed or event run: skipped (and said in the console) while one of the
/// schedule's runs is going or when its players condition doesn't hold. Works from any
/// thread.
fn start_run(inner: &Arc<Inner>, id: &str, schedule: &Schedule, at: DateTime<Local>) {
    let name = &schedule.name;
    if is_running(inner, id, &schedule.id) {
        inner.say(
            id,
            format!("Schedule \"{name}\" is still running, so this run was skipped."),
        );
        return;
    }
    if let Some(why) = schedule.players.blocks(inner.player_count(id)) {
        inner.say(
            id,
            format!("Schedule \"{name}\" was skipped because {why}."),
        );
        return;
    }
    mark_run(inner, id, &schedule.id, at);
    spawn_run(inner, id, schedule.clone());
}

/// What set off an event trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Trigger {
    Started,
    Crashed,
}

/// Runs the server's enabled schedules for `trigger`. Called on state changes, from
/// any thread.
pub(crate) fn on_trigger(inner: &Arc<Inner>, id: &str, trigger: Trigger) {
    let Ok(config) = inner.config(id) else {
        return;
    };
    let now = Local::now();
    for schedule in &config.schedules {
        let fires = match trigger {
            Trigger::Started => schedule.when == When::Started,
            Trigger::Crashed => schedule.when == When::Crashed,
        };
        if fires && schedule.enabled && schedule.problem().is_none() {
            start_run(inner, id, schedule, now);
        }
    }
}

/// Runs "when empty" schedules on a server that has had nobody on since `empty_since`:
/// each once per empty stretch, when it has lasted the schedule's minutes.
pub(crate) fn on_empty(inner: &Arc<Inner>, id: &str, empty_since: DateTime<Local>) {
    let Ok(config) = inner.config(id) else {
        return;
    };
    let now = Local::now();
    for schedule in &config.schedules {
        let When::Empty { minutes } = schedule.when else {
            continue;
        };
        let long_enough = now - empty_since >= chrono::Duration::minutes(minutes.into());
        let ran_this_stretch = schedule.last_run.is_some_and(|last| last >= empty_since);
        if schedule.enabled && long_enough && !ran_this_stretch && schedule.problem().is_none() {
            start_run(inner, id, schedule, now);
        }
    }
}

pub(super) fn mark_run(inner: &Inner, id: &str, schedule: &str, at: DateTime<Local>) {
    let saved = inner.modify_config(id, |config| {
        if let Some(s) = config.schedules.iter_mut().find(|s| s.id == schedule) {
            s.last_run = Some(at);
        }
        Ok(())
    });
    if let Err(e) = saved {
        tracing::warn!("couldn't save the schedule's last run: {e}");
    }
}

/// Saves how the last run went.
fn record_result(inner: &Inner, id: &str, schedule: &str, ok: bool, message: String) {
    let saved = inner.modify_config(id, |config| {
        if let Some(s) = config.schedules.iter_mut().find(|s| s.id == schedule) {
            s.last_ok = Some(ok);
            s.last_message = Some(message);
        }
        Ok(())
    });
    if let Err(e) = saved {
        tracing::warn!("couldn't save how the schedule's run went: {e}");
    }
}

/// Starts a run in the background, unless one of this schedule is already going.
/// Works from any thread.
fn spawn_run(inner: &Arc<Inner>, id: &str, schedule: Schedule) -> bool {
    let Some(guard) = RunGuard::claim(inner, id, &schedule.id) else {
        return false;
    };
    inner
        .rt
        .spawn(run_claimed(inner.clone(), id.to_string(), schedule, guard));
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
    let result = crate::storage::activity::acting_as(actor, run(&inner, &id, &schedule)).await;
    match result {
        Ok(()) => record_result(&inner, &id, &schedule.id, true, "Done".into()),
        Err(why) => record_result(&inner, &id, &schedule.id, false, why),
    }
    // The run is over: release it, then say so, so a list fetched now shows it idle.
    drop(guard);
    inner.emit(crate::Event::ServersChanged);
}

/// Runs the steps in order. A failed step ends the run, and the activity log says why;
/// so does the error, "Stopped at step 3 (restart): …".
async fn run(inner: &Arc<Inner>, id: &str, schedule: &Schedule) -> std::result::Result<(), String> {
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
            return Err(format!(
                "Stopped at step {} ({}): {e}",
                i + 1,
                step.summary()
            ));
        }
    }
    inner.say(id, format!("Schedule \"{name}\" is done."));
    inner.log(
        id,
        crate::storage::activity::Event::new(Kind::Schedule, format!("Ran schedule \"{name}\""))
            .event("schedule")
            .subject(name.as_str()),
    );
    Ok(())
}

async fn run_step(inner: &Arc<Inner>, id: &str, step: &Step) -> Result<()> {
    match step {
        Step::Command { text } => inner.send_command(id, text),
        Step::Say { text } => inner.announce(id, text),
        Step::Wait { seconds } => {
            tokio::time::sleep(Duration::from_secs((*seconds).into())).await;
            Ok(())
        }
        Step::Warn { minutes, about } => {
            for (wait, text) in warn_plan(*minutes, about) {
                tokio::time::sleep(wait).await;
                if let Some(text) = text {
                    inner.announce(id, &text)?;
                }
            }
            Ok(())
        }
        Step::WaitForEmpty { max_minutes } => {
            wait_for_empty(inner, id, *max_minutes).await;
            Ok(())
        }
        Step::Backup => crate::storage::backup::create(inner, id, true)
            .await
            .map(|_| ()),
        Step::Restart => {
            inner.restart(id)?;
            wait_until_started(inner, id, inner.stop_of(id).1 * 2 + START_TIMEOUT).await
        }
        Step::Stop => stop(inner, id).await,
        Step::UpdateServer => {
            use crate::server::update::{self, UpdateOutcome};
            match update::run(inner, id, update::WATCH).await? {
                // Already said in the console; not a failure of the schedule.
                UpdateOutcome::UpToDate
                | UpdateOutcome::Updated { .. }
                | UpdateOutcome::CantCheck { .. } => Ok(()),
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

/// A warning as (wait, then say): "<about> in N minutes." at once, "… in 1 minute." a
/// minute before the end, "… in 10 seconds." 10 seconds before, then the last wait so
/// it takes exactly `minutes`.
pub(super) fn warn_plan(minutes: u32, about: &str) -> Vec<(Duration, Option<String>)> {
    let about = about.trim().trim_end_matches('.');
    let in_ = |what: &str| Some(format!("{about} in {what}."));
    let mut plan = Vec::new();
    if minutes > 1 {
        plan.push((Duration::ZERO, in_(&format!("{minutes} minutes"))));
        plan.push((
            Duration::from_secs(u64::from(minutes - 1) * 60),
            in_("1 minute"),
        ));
    } else {
        plan.push((Duration::ZERO, in_("1 minute")));
    }
    plan.push((Duration::from_secs(50), in_("10 seconds")));
    plan.push((Duration::from_secs(10), None));
    plan
}

/// How often wait-for-empty looks at the player count.
const EMPTY_POLL: Duration = Duration::from_secs(5);

/// Waits until nobody is online, for at most `max_minutes`. Goes on at once when the
/// server isn't running or Raptr can't count its players.
async fn wait_for_empty(inner: &Inner, id: &str, max_minutes: u32) {
    let limit = Duration::from_secs(u64::from(max_minutes) * 60);
    let began = tokio::time::Instant::now();
    loop {
        if !inner.state(id).is_ok_and(|s| s == ServerState::Running) {
            return;
        }
        match inner.player_count(id) {
            None | Some(0) => return,
            Some(n) if began.elapsed() >= limit => {
                let people = if n == 1 { "player is" } else { "players are" };
                inner.say(
                    id,
                    format!("{n} {people} still on after {max_minutes} minutes; going on anyway."),
                );
                return;
            }
            Some(_) => tokio::time::sleep(EMPTY_POLL).await,
        }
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
    let timeout = inner.stop_of(id).1;
    loop {
        match inner.state(id)? {
            ServerState::Offline | ServerState::Crashed | ServerState::InstallFailed => {
                return Ok(());
            }
            _ if began.elapsed() > timeout + Duration::from_secs(15) => {
                return Err(Error::InvalidState("The server didn't stop.".into()));
            }
            _ => {}
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

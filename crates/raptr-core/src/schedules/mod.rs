//! Multi-step schedules: "warn players → wait → back up → restart", run at a time of
//! day (in the computer's time zone) or every few minutes. Saved in each server's
//! `raptr.toml`. `run` has the scheduler that runs them.

use std::future::Future;
use std::time::Duration;

use chrono::{DateTime, Datelike, Local, NaiveDateTime, NaiveTime, TimeZone, Timelike, Weekday};
use serde::{Deserialize, Serialize};

use crate::server::{Inner, STOP_TIMEOUT};
use crate::storage::activity::Kind;
use crate::{Error, Result, ServerState};

/// The shortest interval an "every N minutes" schedule can have.
pub const MIN_EVERY_MINUTES: u32 = 5;
/// The longest: once a day.
pub const MAX_EVERY_MINUTES: u32 = 24 * 60;
/// The longest single wait step: a day.
pub const MAX_WAIT_SECONDS: u32 = 24 * 60 * 60;
/// How long a Start (or the start half of a Restart) may take before the run gives up.
const START_TIMEOUT: Duration = Duration::from_secs(10 * 60);

pub const WEEK: [Weekday; 7] = [
    Weekday::Mon,
    Weekday::Tue,
    Weekday::Wed,
    Weekday::Thu,
    Weekday::Fri,
    Weekday::Sat,
    Weekday::Sun,
];

/// One schedule: when it runs and the steps it takes, in order.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Schedule {
    pub id: String,
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Skip the run when the server isn't running (unless a step starts it).
    #[serde(default = "yes")]
    pub only_when_running: bool,
    pub when: When,
    #[serde(default)]
    pub steps: Vec<Step>,
    /// When it last ran (or was due and started), so it never runs twice in a minute.
    #[serde(default)]
    pub last_run: Option<DateTime<Local>>,
}

fn yes() -> bool {
    true
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            enabled: true,
            only_when_running: true,
            when: When::Daily {
                time: "04:00".into(),
                days: WEEK.to_vec(),
            },
            steps: Vec::new(),
            last_run: None,
        }
    }
}

/// When a schedule runs, in local time.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum When {
    /// At `time` ("HH:MM") on each of `days`.
    Daily { time: String, days: Vec<Weekday> },
    /// Every `minutes`, counted from midnight: every 360 runs at 0:00, 6:00, 12:00, 18:00.
    Every { minutes: u32 },
}

/// One thing a schedule does.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Step {
    /// Types `text` into the server's console.
    Command {
        text: String,
    },
    Wait {
        seconds: u32,
    },
    Backup,
    /// Stops the server gracefully and starts it again.
    Restart,
    /// Stops the server gracefully.
    Stop,
    Start,
    /// Updates the server to the newest build of its version, safely: backs up first
    /// and rolls back if the new build doesn't run.
    UpdateServer,
}

impl Step {
    /// The step's kind, as a button label.
    pub fn label(&self) -> &'static str {
        match self {
            Step::Command { .. } => "COMMAND",
            Step::Wait { .. } => "WAIT",
            Step::Backup => "BACKUP",
            Step::Restart => "RESTART",
            Step::Stop => "STOP",
            Step::Start => "START",
            Step::UpdateServer => "UPDATE",
        }
    }

    /// A short summary: `say Restarting soon`, `wait 4m`, `backup`.
    pub fn summary(&self) -> String {
        match self {
            Step::Command { text } => text.clone(),
            Step::Wait { seconds } => format!("wait {}", short_duration(*seconds)),
            Step::Backup => "backup".into(),
            Step::Restart => "restart".into(),
            Step::Stop => "stop".into(),
            Step::Start => "start".into(),
            Step::UpdateServer => "update server (safe)".into(),
        }
    }

    fn problem(&self) -> Option<String> {
        match self {
            Step::Command { text } if text.trim().is_empty() => {
                Some("Type the command to send.".into())
            }
            Step::Wait { seconds } if *seconds == 0 || *seconds > MAX_WAIT_SECONDS => Some(
                format!("Wait between 1 and {MAX_WAIT_SECONDS} seconds (a day)."),
            ),
            _ => None,
        }
    }
}

/// `90` → `1m 30s`, `240` → `4m`, `7200` → `2h`.
pub fn short_duration(seconds: u32) -> String {
    let (h, m, s) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    let parts: Vec<String> = [(h, "h"), (m, "m"), (s, "s")]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, unit)| format!("{n}{unit}"))
        .collect();
    if parts.is_empty() {
        "0s".into()
    } else {
        parts.join(" ")
    }
}

/// Parses "HH:MM" (24-hour).
pub fn parse_time(text: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(text.trim(), "%H:%M").ok()
}

/// `04:00` → `4:00 AM`.
pub fn friendly_time(time: &str) -> String {
    parse_time(time).map_or_else(|| time.to_string(), |t| t.format("%-I:%M %p").to_string())
}

fn day_name(day: Weekday) -> &'static str {
    match day {
        Weekday::Mon => "Mon",
        Weekday::Tue => "Tue",
        Weekday::Wed => "Wed",
        Weekday::Thu => "Thu",
        Weekday::Fri => "Fri",
        Weekday::Sat => "Sat",
        Weekday::Sun => "Sun",
    }
}

impl When {
    /// In plain words: "Every day at 4:00 AM", "Weekdays at 6:30 PM", "Every 6 hours".
    pub fn describe(&self) -> String {
        match self {
            When::Daily { time, days } => {
                let time = friendly_time(time);
                let has = |d: &Weekday| days.contains(d);
                let weekdays = WEEK[..5].iter().all(has);
                let weekend = WEEK[5..].iter().all(has);
                let any_weekend = WEEK[5..].iter().any(has);
                let any_weekday = WEEK[..5].iter().any(has);
                if weekdays && weekend {
                    format!("Every day at {time}")
                } else if weekdays && !any_weekend {
                    format!("Weekdays at {time}")
                } else if weekend && !any_weekday {
                    format!("Weekends at {time}")
                } else if days.is_empty() {
                    "Never (no days picked)".into()
                } else {
                    let names: Vec<&str> = WEEK
                        .iter()
                        .filter(|d| has(d))
                        .map(|d| day_name(*d))
                        .collect();
                    format!("{} at {time}", names.join(", "))
                }
            }
            When::Every { minutes } => match *minutes {
                m if m == MAX_EVERY_MINUTES => "Every day at midnight".into(),
                60 => "Every hour".into(),
                m if m.is_multiple_of(60) => format!("Every {} hours", m / 60),
                m => format!("Every {m} minutes"),
            },
        }
    }

    fn problem(&self) -> Option<String> {
        match self {
            When::Daily { time, days } => {
                if parse_time(time).is_none() {
                    Some("Write the time as HH:MM, like 04:00.".into())
                } else if days.is_empty() {
                    Some("Pick at least one day.".into())
                } else {
                    None
                }
            }
            When::Every { minutes } => (!(MIN_EVERY_MINUTES..=MAX_EVERY_MINUTES).contains(minutes))
                .then(|| {
                    format!(
                        "Pick a number of minutes from {MIN_EVERY_MINUTES} to {MAX_EVERY_MINUTES}."
                    )
                }),
        }
    }

    /// Whether this falls on the minute `now` (local wall-clock time).
    fn matches(&self, now: NaiveDateTime) -> bool {
        match self {
            When::Daily { time, days } => parse_time(time).is_some_and(|t| {
                days.contains(&now.weekday())
                    && t.hour() == now.hour()
                    && t.minute() == now.minute()
            }),
            When::Every { minutes } => {
                *minutes >= MIN_EVERY_MINUTES
                    && (now.hour() * 60 + now.minute()).is_multiple_of(*minutes)
            }
        }
    }
}

fn minute_of(time: NaiveDateTime) -> NaiveDateTime {
    time.with_second(0)
        .and_then(|t| t.with_nanosecond(0))
        .unwrap_or(time)
}

impl Schedule {
    /// Whether it's due at the minute holding `now` (local wall-clock time): enabled,
    /// the time matches, and it hasn't already run in that minute (or later).
    pub fn is_due_at(&self, now: NaiveDateTime) -> bool {
        let now = minute_of(now);
        self.enabled
            && self.when.matches(now)
            && self
                .last_run
                .is_none_or(|last| minute_of(last.naive_local()) < now)
    }

    /// Whether a step starts the server, so it runs even when the server is stopped.
    pub fn starts_server(&self) -> bool {
        self.steps.iter().any(|s| matches!(s, Step::Start))
    }

    /// Backs up without restarting or stopping: what the Backups tab shows as
    /// "Automatic backups".
    pub fn is_backup(&self) -> bool {
        self.steps.contains(&Step::Backup)
            && !self
                .steps
                .iter()
                .any(|s| matches!(s, Step::Restart | Step::Stop))
    }

    /// Updates the server: what Settings shows as "Update automatically".
    pub fn is_update(&self) -> bool {
        self.steps.contains(&Step::UpdateServer)
    }

    /// Restarts the server: what Settings shows as "Daily restart".
    pub fn is_restart(&self) -> bool {
        self.steps.contains(&Step::Restart)
    }

    /// The next minute after `now` (local wall-clock time) it's due, if it's on.
    pub fn next_run(&self, now: NaiveDateTime) -> Option<NaiveDateTime> {
        if !self.enabled || self.when.problem().is_some() {
            return None;
        }
        let start = minute_of(now) + chrono::Duration::minutes(1);
        let midnight = start.date().and_hms_opt(0, 0, 0)?;
        let candidates: Vec<NaiveDateTime> = match &self.when {
            When::Daily { time, .. } => {
                let time = parse_time(time)?;
                (0..=7)
                    .map(|d| (start.date() + chrono::Duration::days(d)).and_time(time))
                    .collect()
            }
            When::Every { minutes } => {
                let past = (start - midnight).num_minutes() as u32;
                let next = past.div_ceil(*minutes) * minutes;
                vec![
                    midnight + chrono::Duration::minutes(next.into()),
                    midnight + chrono::Duration::days(1),
                ]
            }
        };
        candidates
            .into_iter()
            .find(|t| *t >= start && self.when.matches(*t))
    }

    /// When it runs and when next: "Every 6 hours · next at 6:00 PM", or "… · off".
    pub fn status(&self) -> String {
        let now = Local::now().naive_local();
        let next = match self.next_run(now) {
            Some(t) if t.date() == now.date() => t.format("next at %-I:%M %p"),
            Some(t) => t.format("next %a %-I:%M %p"),
            None => return format!("{} · off", self.when.describe()),
        };
        format!("{} · {next}", self.when.describe())
    }

    /// The steps in one line, for a card: `say … → wait 4m → backup → restart`.
    pub fn summary(&self) -> String {
        if self.steps.is_empty() {
            return "no steps".into();
        }
        self.steps
            .iter()
            .map(Step::summary)
            .collect::<Vec<_>>()
            .join(" → ")
    }

    /// What's wrong with it, if anything, in a sentence for the user.
    pub fn problem(&self) -> Option<String> {
        if self.name.trim().is_empty() {
            return Some("Give the schedule a name.".into());
        }
        if self.name.chars().count() > 60 {
            return Some("Keep the name under 60 characters.".into());
        }
        if let Some(p) = self.when.problem() {
            return Some(p);
        }
        if self.steps.is_empty() {
            return Some("Add at least one step.".into());
        }
        self.steps
            .iter()
            .enumerate()
            .find_map(|(i, s)| s.problem().map(|p| format!("Step {}: {p}", i + 1)))
    }

    fn check(&self) -> Result<()> {
        match self.problem() {
            Some(p) => Err(Error::InvalidState(p)),
            None => Ok(()),
        }
    }
}

fn say(text: &str) -> Step {
    Step::Command {
        text: format!("say {text}"),
    }
}

/// "Automatic backup": a backup every `hours` (1 to 24).
pub fn automatic_backup(hours: u32) -> Schedule {
    Schedule {
        name: "Automatic backup".into(),
        when: When::Every {
            minutes: hours.clamp(1, 24) * 60,
        },
        steps: vec![Step::Backup],
        ..Default::default()
    }
}

/// "Daily restart" at `time` ("HH:MM"): backs up and restarts. With `warn` (games with
/// Minecraft's `say`), it first warns players and waits 5 minutes.
pub fn daily_restart(time: &str, warn: bool) -> Schedule {
    let mut steps = Vec::new();
    if warn {
        steps.extend([
            say("Restarting in 5 minutes."),
            Step::Wait { seconds: 240 },
            say("Restarting in 1 minute."),
            Step::Wait { seconds: 60 },
        ]);
    }
    steps.extend([Step::Backup, Step::Restart]);
    Schedule {
        name: "Daily restart".into(),
        when: When::Daily {
            time: time.into(),
            days: WEEK.to_vec(),
        },
        steps,
        ..Default::default()
    }
}

/// "Automatic update": every night at 5:00, a safe update to the newest build of the
/// server's version (warning players, backing up, rolling back if it doesn't run).
/// Stopped servers are updated too, and stopped again after the check.
pub fn automatic_update() -> Schedule {
    Schedule {
        name: "Automatic update".into(),
        only_when_running: false,
        when: When::Daily {
            time: "05:00".into(),
            days: WEEK.to_vec(),
        },
        steps: vec![Step::UpdateServer],
        ..Default::default()
    }
}

/// The ready-made schedules offered under NEW SCHEDULE. With `warn`, they warn players
/// with Minecraft's `say` first (editable); other games skip the warnings.
pub fn templates(warn: bool) -> Vec<Schedule> {
    vec![
        Schedule {
            name: "Daily restart (4:00, warns players)".into(),
            ..daily_restart("04:00", warn)
        },
        Schedule {
            name: "Automatic backup (every 6 hours)".into(),
            ..automatic_backup(6)
        },
        Schedule {
            name: "Nightly stop".into(),
            when: When::Daily {
                time: "23:00".into(),
                days: WEEK.to_vec(),
            },
            steps: if warn {
                vec![
                    say("The server stops in 5 minutes."),
                    Step::Wait { seconds: 300 },
                    Step::Stop,
                ]
            } else {
                vec![Step::Stop]
            },
            ..Default::default()
        },
    ]
}

/// Turns the old `restart_at` and `backups.every_hours` settings into the "Daily
/// restart" and "Automatic backup" schedules, and clears them. False when there was
/// nothing to move.
pub(crate) fn migrate_legacy(config: &mut crate::ServerConfig) -> bool {
    let restart_at = config.restart_at.take();
    let every_hours = config.backups.every_hours.take();
    if let Some(time) = restart_at.as_deref().and_then(parse_time) {
        let time = time.format("%H:%M").to_string();
        config.schedules.push(Schedule {
            id: new_id(),
            // Only Minecraft understands the `say` warnings.
            ..daily_restart(&time, config.recipe.contains("minecraft"))
        });
    }
    if let Some(hours) = every_hours.filter(|h| *h > 0) {
        config.schedules.push(Schedule {
            id: new_id(),
            ..automatic_backup(hours)
        });
    }
    restart_at.is_some() || every_hours.is_some()
}

fn new_id() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "{:x}{:x}",
        nanos & 0xffff_ffff_ffff,
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

mod run;

pub(crate) use run::scheduler;
use run::{RunGuard, is_running, mark_run, run_claimed, tick_at};

impl crate::Core {
    /// The server's schedules, in the order they were made.
    pub fn schedules(&self, id: &str) -> Result<Vec<Schedule>> {
        Ok(self.inner.config(id)?.schedules)
    }

    /// Ready-made schedules to start from. Not saved until passed to [`Self::add_schedule`].
    pub fn schedule_templates(&self, id: &str) -> Vec<Schedule> {
        templates(self.can_announce(id))
    }

    /// A "Daily restart" schedule at `time` ("HH:MM") for this server's game.
    pub fn daily_restart_schedule(&self, id: &str, time: &str) -> Schedule {
        daily_restart(time, self.can_announce(id))
    }

    /// Whether the server's game takes Minecraft's `say` to warn players.
    fn can_announce(&self, id: &str) -> bool {
        self.server(id)
            .and_then(|s| self.recipe(&s.config.recipe))
            .is_some_and(|r| crate::server::tools::is_minecraft(&r))
    }

    /// Saves a new schedule and returns it with its id.
    pub fn add_schedule(&self, id: &str, schedule: Schedule) -> Result<Schedule> {
        schedule.check()?;
        let mut config = self.inner.config(id)?;
        let schedule = Schedule {
            id: new_id(),
            name: schedule.name.trim().to_string(),
            last_run: None,
            ..schedule
        };
        config.schedules.push(schedule.clone());
        self.inner.update_config(config)?;
        self.inner.log(
            id,
            crate::storage::activity::Event::new(
                Kind::Schedule,
                format!("Added schedule \"{}\"", schedule.name),
            )
            .event("schedule_added")
            .subject(schedule.name.as_str()),
        );
        Ok(schedule)
    }

    /// Replaces the schedule with the same id. Its last run is kept.
    pub fn update_schedule(&self, id: &str, schedule: Schedule) -> Result<()> {
        schedule.check()?;
        let mut config = self.inner.config(id)?;
        let slot = config
            .schedules
            .iter_mut()
            .find(|s| s.id == schedule.id)
            .ok_or_else(|| Error::InvalidState("That schedule was deleted.".into()))?;
        *slot = Schedule {
            name: schedule.name.trim().to_string(),
            last_run: slot.last_run,
            ..schedule
        };
        let name = slot.name.clone();
        self.inner.update_config(config)?;
        self.inner.log(
            id,
            crate::storage::activity::Event::new(
                Kind::Schedule,
                format!("Changed schedule \"{name}\""),
            )
            .event("schedule_changed")
            .subject(name.as_str()),
        );
        Ok(())
    }

    /// Turns a schedule on or off.
    pub fn set_schedule_enabled(&self, id: &str, schedule_id: &str, on: bool) -> Result<()> {
        let mut config = self.inner.config(id)?;
        let slot = config
            .schedules
            .iter_mut()
            .find(|s| s.id == schedule_id)
            .ok_or_else(|| Error::InvalidState("That schedule was deleted.".into()))?;
        slot.enabled = on;
        self.inner.update_config(config)
    }

    pub fn delete_schedule(&self, id: &str, schedule_id: &str) -> Result<()> {
        let mut config = self.inner.config(id)?;
        let Some(at) = config.schedules.iter().position(|s| s.id == schedule_id) else {
            return Ok(());
        };
        let removed = config.schedules.remove(at);
        self.inner.update_config(config)?;
        self.inner.log(
            id,
            crate::storage::activity::Event::new(
                Kind::Schedule,
                format!("Deleted schedule \"{}\"", removed.name),
            )
            .event("schedule_deleted")
            .subject(removed.name.as_str()),
        );
        Ok(())
    }

    /// Runs a schedule now, whatever its time and whether the server runs. Returns at
    /// once; the steps show in the console.
    pub fn run_schedule_now(&self, id: &str, schedule_id: &str) -> Result<()> {
        let schedule = self
            .schedules(id)?
            .into_iter()
            .find(|s| s.id == schedule_id)
            .ok_or_else(|| Error::InvalidState("That schedule was deleted.".into()))?;
        schedule.check()?;
        let guard = RunGuard::claim(&self.inner, id, &schedule.id)
            .ok_or_else(|| Error::InvalidState("This schedule is already running.".into()))?;
        mark_run(&self.inner, id, &schedule.id, Local::now());
        // The task runs on the core's runtime whether or not anyone awaits it.
        drop(self.spawn(run_claimed(
            self.inner.clone(),
            id.to_string(),
            schedule,
            guard,
        )));
        Ok(())
    }

    /// Whether a run of the schedule is in progress.
    pub fn schedule_running(&self, id: &str, schedule_id: &str) -> bool {
        is_running(&self.inner, id, schedule_id)
    }

    /// Runs the minute check for `now` as the scheduler would. For tests and the CLI.
    pub fn tick_schedules_at(&self, now: NaiveDateTime) -> impl Future<Output = ()> + 'static {
        let inner = self.inner.clone();
        self.spawn(async move { tick_at(&inner, now) })
    }
}

#[cfg(test)]
mod tests;

//! Multi-step schedules: "warn players → back up → restart", run at times of day (in
//! the computer's time zone), every few minutes, monthly, once, on a cron expression,
//! or when the server starts, crashes or empties. Saved in each server's settings.
//! `run` has the scheduler that runs them; `cron` parses cron expressions.

use std::future::Future;
use std::time::Duration;

use chrono::{
    DateTime, Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Timelike, Weekday,
};
use serde::{Deserialize, Serialize};

use crate::server::Inner;
use crate::storage::activity::Kind;
use crate::{Error, Result, ServerState};

mod cron;
pub use cron::Cron;

/// The shortest interval an "every N minutes" schedule can have.
pub const MIN_EVERY_MINUTES: u32 = 5;
/// The longest: once a day.
pub const MAX_EVERY_MINUTES: u32 = 24 * 60;
/// The longest warning: an hour.
pub const MAX_WARN_MINUTES: u32 = 60;
/// The longest "empty for" trigger and wait-for-empty step: a day.
pub const MAX_DAY_MINUTES: u32 = 24 * 60;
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
    /// Skip the run when the server isn't running (unless a step starts it). Event
    /// triggers (start, crash, empty) ignore it.
    #[serde(default = "yes")]
    pub only_when_running: bool,
    /// Who has to be online for a timed or event run to go ahead. "Run now" ignores it.
    #[serde(default, skip_serializing_if = "PlayersCondition::is_any")]
    pub players: PlayersCondition,
    pub when: When,
    #[serde(default)]
    pub steps: Vec<Step>,
    /// When it last ran (or was due and started), so it never runs twice in a minute.
    #[serde(default)]
    pub last_run: Option<DateTime<Local>>,
    /// Whether the last run finished; false when a step failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_ok: Option<bool>,
    /// How the last run ended: "Done" or why it stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_message: Option<String>,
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
            players: PlayersCondition::Any,
            when: When::daily("04:00", &WEEK),
            steps: Vec::new(),
            last_run: None,
            last_ok: None,
            last_message: None,
        }
    }
}

/// Who has to be online for a run to go ahead. An unknown count never holds a run back.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum PlayersCondition {
    /// Whoever's on.
    #[default]
    Any,
    /// Only when nobody is online.
    None,
    /// Only when someone is online.
    Some,
}

impl PlayersCondition {
    fn is_any(&self) -> bool {
        *self == PlayersCondition::Any
    }

    /// Why a run can't go ahead with `online` players, or None when it can.
    pub fn blocks(&self, online: Option<u32>) -> Option<&'static str> {
        match (self, online) {
            (PlayersCondition::None, Some(n)) if n > 0 => Some("someone is online"),
            (PlayersCondition::Some, Some(0)) => Some("nobody is online"),
            _ => None,
        }
    }
}

/// When a schedule runs, in local time, or what sets it off.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum When {
    /// At `time` ("HH:MM"), and each of `more_times`, on each of `days`.
    Daily {
        time: String,
        days: Vec<Weekday>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        more_times: Vec<String>,
    },
    /// Every `minutes`, counted from `from` (or midnight): every 360 runs at 0:00, 6:00,
    /// 12:00, 18:00. Only between `from` and `until` (included) and on `days`, when set.
    Every {
        minutes: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        days: Option<Vec<Weekday>>,
    },
    /// On `day` (1 to 31) of each month at `time`; shorter months use their last day.
    Monthly { day: u8, time: String },
    /// Once, at `at` ("YYYY-MM-DDTHH:MM", local time).
    Once { at: String },
    /// A five-field cron expression.
    Cron { expr: String },
    /// Each time the server finishes starting.
    Started,
    /// Each time the server crashes.
    Crashed,
    /// Once each time nobody has been online for `minutes`.
    Empty { minutes: u32 },
}

/// One thing a schedule does.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Step {
    /// Types `text` into the server's console.
    Command {
        text: String,
    },
    /// Tells every player `text`, with the game's own command (`say`, `ServerChat`).
    Say {
        text: String,
    },
    Wait {
        seconds: u32,
    },
    /// Tells players "<about> in N minutes", again at 1 minute and at 10 seconds, and
    /// takes exactly `minutes`. Only games that can announce (see [`Step::Say`]).
    Warn {
        minutes: u32,
        about: String,
    },
    /// Waits until nobody is online, for at most `max_minutes`, then goes on either way.
    WaitForEmpty {
        max_minutes: u32,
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
            Step::Say { .. } => "SAY",
            Step::Wait { .. } => "WAIT",
            Step::Warn { .. } => "WARN",
            Step::WaitForEmpty { .. } => "WAIT FOR EMPTY",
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
            Step::Say { text } => format!("say {}", text.trim()),
            Step::Wait { seconds } => format!("wait {}", short_duration(*seconds)),
            Step::Warn { minutes, about } => format!("warn {minutes}m: {}", about.trim()),
            Step::WaitForEmpty { max_minutes } => {
                format!("wait for empty (≤{})", short_duration(max_minutes * 60))
            }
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
            Step::Say { text } if text.trim().is_empty() => {
                Some("Type what to tell players.".into())
            }
            Step::Wait { seconds } if *seconds == 0 || *seconds > MAX_WAIT_SECONDS => Some(
                format!("Wait between 1 and {MAX_WAIT_SECONDS} seconds (a day)."),
            ),
            Step::Warn { minutes, .. } if !(1..=MAX_WARN_MINUTES).contains(minutes) => Some(
                format!("Warn players between 1 and {MAX_WARN_MINUTES} minutes ahead."),
            ),
            Step::Warn { about, .. } if about.trim().is_empty() => {
                Some("Say what's coming, like \"The server restarts\".".into())
            }
            Step::WaitForEmpty { max_minutes } if !(1..=MAX_DAY_MINUTES).contains(max_minutes) => {
                Some(format!(
                    "Wait for the server to empty for 1 to {MAX_DAY_MINUTES} minutes (a day) at most."
                ))
            }
            _ => None,
        }
    }

    /// Starts, stops or restarts the server (an update restarts it too).
    fn changes_power(&self) -> bool {
        matches!(
            self,
            Step::Restart | Step::Stop | Step::Start | Step::UpdateServer
        )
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

/// Parses a one-off time, "YYYY-MM-DDTHH:MM" (local).
pub fn parse_once(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text.trim(), "%Y-%m-%dT%H:%M").ok()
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

/// "Every day", "Weekdays", "Weekends" or "Mon, Wed"; None for no days.
fn days_label(days: &[Weekday]) -> Option<String> {
    let has = |d: &Weekday| days.contains(d);
    let weekdays = WEEK[..5].iter().all(has);
    let weekend = WEEK[5..].iter().all(has);
    let any_weekend = WEEK[5..].iter().any(has);
    let any_weekday = WEEK[..5].iter().any(has);
    if weekdays && weekend {
        Some("Every day".into())
    } else if weekdays && !any_weekend {
        Some("Weekdays".into())
    } else if weekend && !any_weekday {
        Some("Weekends".into())
    } else if days.is_empty() {
        None
    } else {
        let names: Vec<&str> = WEEK
            .iter()
            .filter(|d| has(d))
            .map(|d| day_name(*d))
            .collect();
        Some(names.join(", "))
    }
}

/// "a", "a and b", "a, b and c".
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// 1 → "1st", 22 → "22nd", 13 → "13th".
fn ordinal(n: u32) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

fn minute_of_day(t: NaiveTime) -> u32 {
    t.hour() * 60 + t.minute()
}

fn last_day_of_month(year: i32, month: u32) -> u32 {
    let (y, m) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    NaiveDate::from_ymd_opt(y, m, 1)
        .and_then(|d| d.pred_opt())
        .map_or(28, |d| d.day())
}

impl When {
    /// At `time` ("HH:MM") on `days`.
    pub fn daily(time: &str, days: &[Weekday]) -> Self {
        When::Daily {
            time: time.into(),
            days: days.to_vec(),
            more_times: Vec::new(),
        }
    }

    /// Every `minutes`, all day, every day.
    pub fn every(minutes: u32) -> Self {
        When::Every {
            minutes,
            from: None,
            until: None,
            days: None,
        }
    }

    /// Set off by something happening (start, crash, empty) rather than the clock.
    pub fn is_event(&self) -> bool {
        matches!(self, When::Started | When::Crashed | When::Empty { .. })
    }

    /// In plain words: "Every day at 4:00 AM", "Weekdays at 6:30 PM", "Every 6 hours".
    pub fn describe(&self) -> String {
        match self {
            When::Daily {
                time,
                days,
                more_times,
            } => {
                let mut times: Vec<&String> = std::iter::once(time).chain(more_times).collect();
                times.sort_by_key(|t| parse_time(t));
                let times: Vec<String> = times.into_iter().map(|t| friendly_time(t)).collect();
                match days_label(days) {
                    Some(days) => format!("{days} at {}", and_list(&times)),
                    None => "Never (no days picked)".into(),
                }
            }
            When::Every {
                minutes,
                from,
                until,
                days,
            } => {
                let mut text = match *minutes {
                    m if m == MAX_EVERY_MINUTES => match from {
                        Some(from) => format!("Every day at {}", friendly_time(from)),
                        None => "Every day at midnight".into(),
                    },
                    60 => "Every hour".into(),
                    m if m.is_multiple_of(60) => format!("Every {} hours", m / 60),
                    m => format!("Every {m} minutes"),
                };
                if *minutes != MAX_EVERY_MINUTES {
                    match (from, until) {
                        (Some(f), Some(u)) => {
                            text += &format!(" from {} to {}", friendly_time(f), friendly_time(u))
                        }
                        (Some(f), None) => text += &format!(" from {}", friendly_time(f)),
                        (None, Some(u)) => text += &format!(" until {}", friendly_time(u)),
                        (None, None) => {}
                    }
                }
                if let Some(days) = days {
                    match days_label(days).as_deref() {
                        Some("Every day") => {}
                        Some(label @ ("Weekdays" | "Weekends")) => {
                            text += &format!(" on {}", label.to_lowercase());
                        }
                        Some(label) => text += &format!(" on {label}"),
                        None => return "Never (no days picked)".into(),
                    }
                }
                text
            }
            When::Monthly { day, time } => {
                let mut text = format!(
                    "Monthly on the {} at {}",
                    ordinal((*day).into()),
                    friendly_time(time)
                );
                if *day > 28 {
                    text += " (or the month's last day)";
                }
                text
            }
            When::Once { at } => match parse_once(at) {
                Some(t) => t.format("Once on %a %b %-d at %-I:%M %p").to_string(),
                None => format!("Once at {at}"),
            },
            When::Cron { expr } => describe_cron(expr),
            When::Started => "When the server starts".into(),
            When::Crashed => "When the server crashes".into(),
            When::Empty { minutes } => match *minutes {
                1 => "When nobody's been on for a minute".into(),
                m if m % 60 == 0 && m > 60 => {
                    format!("When nobody's been on for {} hours", m / 60)
                }
                60 => "When nobody's been on for an hour".into(),
                m => format!("When nobody's been on for {m} minutes"),
            },
        }
    }

    /// What's wrong with the timing, if anything, in a sentence for the user.
    pub fn problem(&self) -> Option<String> {
        const TIME: &str = "Write the time as HH:MM, like 04:00.";
        match self {
            When::Daily {
                time,
                days,
                more_times,
            } => {
                if parse_time(time).is_none() {
                    Some(TIME.into())
                } else if more_times.iter().any(|t| parse_time(t).is_none()) {
                    Some("Write each extra time as HH:MM, like 16:00.".into())
                } else if days.is_empty() {
                    Some("Pick at least one day.".into())
                } else {
                    None
                }
            }
            When::Every {
                minutes,
                from,
                until,
                days,
            } => {
                let from_time = from.as_deref().map(parse_time);
                let until_time = until.as_deref().map(parse_time);
                if !(MIN_EVERY_MINUTES..=MAX_EVERY_MINUTES).contains(minutes) {
                    Some(format!(
                        "Pick a number of minutes from {MIN_EVERY_MINUTES} to {MAX_EVERY_MINUTES}."
                    ))
                } else if from_time == Some(None) || until_time == Some(None) {
                    Some("Write the start and end times as HH:MM, like 09:00.".into())
                } else if let (Some(Some(f)), Some(Some(u))) = (from_time, until_time)
                    && u < f
                {
                    Some(
                        "Pick an end time after the start time. For a stretch past midnight, use two schedules."
                            .into(),
                    )
                } else if days.as_ref().is_some_and(Vec::is_empty) {
                    Some("Pick at least one day.".into())
                } else {
                    None
                }
            }
            When::Monthly { day, time } => {
                if !(1..=31).contains(day) {
                    Some("Pick a day of the month from 1 to 31.".into())
                } else if parse_time(time).is_none() {
                    Some(TIME.into())
                } else {
                    None
                }
            }
            When::Once { at } => parse_once(at).is_none().then(|| {
                "Write the date and time as YYYY-MM-DDTHH:MM, like 2026-12-16T16:00.".into()
            }),
            When::Cron { expr } => Cron::parse(expr).err(),
            When::Started | When::Crashed => None,
            When::Empty { minutes } => (!(1..=MAX_DAY_MINUTES).contains(minutes))
                .then(|| format!("Pick a number of minutes from 1 to {MAX_DAY_MINUTES} (a day).")),
        }
    }

    /// Whether this falls on the minute `now` (local wall-clock time). Never for event
    /// triggers.
    fn matches(&self, now: NaiveDateTime) -> bool {
        let now = minute_of(now);
        match self {
            When::Cron { expr } => Cron::parse(expr).is_ok_and(|c| c.matches(now)),
            _ => self.next_at_or_after(now) == Some(now),
        }
    }

    /// The first minute at or after `start` (a whole minute) it falls on. None for
    /// event triggers, a one-off that has passed or a timing with a problem.
    pub fn next_at_or_after(&self, start: NaiveDateTime) -> Option<NaiveDateTime> {
        if self.problem().is_some() {
            return None;
        }
        let day = |d: i64| start.date() + chrono::Duration::days(d);
        match self {
            When::Daily {
                time,
                days,
                more_times,
            } => {
                let mut times: Vec<NaiveTime> = std::iter::once(time)
                    .chain(more_times)
                    .filter_map(|t| parse_time(t))
                    .collect();
                times.sort();
                (0..=7)
                    .map(day)
                    .filter(|d| days.contains(&d.weekday()))
                    .flat_map(|d| times.iter().map(move |t| d.and_time(*t)))
                    .find(|t| *t >= start)
            }
            When::Every {
                minutes,
                from,
                until,
                days,
            } => {
                let from = from
                    .as_deref()
                    .and_then(parse_time)
                    .map_or(0, minute_of_day);
                let until = until
                    .as_deref()
                    .and_then(parse_time)
                    .map_or(MAX_EVERY_MINUTES - 1, minute_of_day);
                (0..=7).map(day).find_map(|date| {
                    if days
                        .as_ref()
                        .is_some_and(|ds| !ds.contains(&date.weekday()))
                    {
                        return None;
                    }
                    let earliest = if date == start.date() {
                        minute_of_day(start.time())
                    } else {
                        0
                    };
                    let at = from + earliest.saturating_sub(from).div_ceil(*minutes) * minutes;
                    (at <= until)
                        .then(|| date.and_hms_opt(at / 60, at % 60, 0))
                        .flatten()
                })
            }
            When::Monthly { day, time } => {
                let time = parse_time(time)?;
                let (mut year, mut month) = (start.year(), start.month());
                for _ in 0..=12 {
                    let d = u32::from(*day).min(last_day_of_month(year, month));
                    let at = NaiveDate::from_ymd_opt(year, month, d)?.and_time(time);
                    if at >= start {
                        return Some(at);
                    }
                    (year, month) = if month == 12 {
                        (year + 1, 1)
                    } else {
                        (year, month + 1)
                    };
                }
                None
            }
            When::Once { at } => parse_once(at).filter(|t| *t >= start),
            When::Cron { expr } => Cron::parse(expr).ok()?.next_at_or_after(start),
            When::Started | When::Crashed | When::Empty { .. } => None,
        }
    }

    /// Its runs after `now` and up to `now + within`, soonest first, at most `max`.
    pub fn upcoming(
        &self,
        now: NaiveDateTime,
        within: chrono::Duration,
        max: usize,
    ) -> Vec<NaiveDateTime> {
        let end = now + within;
        let mut out = Vec::new();
        let mut start = minute_of(now) + chrono::Duration::minutes(1);
        while out.len() < max {
            match self.next_at_or_after(start) {
                Some(t) if t <= end => {
                    out.push(t);
                    start = t + chrono::Duration::minutes(1);
                }
                _ => break,
            }
        }
        out
    }
}

/// Plain words for common cron shapes, else "Custom: <expr>".
fn describe_cron(expr: &str) -> String {
    let expr = expr.trim();
    let custom = || format!("Custom: {expr}");
    let Ok(cron) = Cron::parse(expr) else {
        return custom();
    };
    let parts: Vec<&str> = expr.split_whitespace().collect();
    let [minute, hour, dom, month, dow] = parts[..] else {
        return custom();
    };
    let num = |s: &str| s.parse::<u32>().ok();
    let step = |s: &str| s.strip_prefix("*/").and_then(num);
    let at = |h: u32, m: u32| {
        NaiveTime::from_hms_opt(h, m, 0)
            .map_or_else(String::new, |t| t.format("%-I:%M %p").to_string())
    };
    if month != "*" {
        return custom();
    }
    match (minute, hour, dom, dow) {
        ("*", "*", "*", "*") => "Every minute".into(),
        (m, "*", "*", "*") if step(m).is_some() => match step(m) {
            Some(1) => "Every minute".into(),
            Some(n) => format!("Every {n} minutes"),
            None => custom(),
        },
        ("0", h, "*", "*") if step(h).is_some() => match step(h) {
            Some(1) => "Every hour".into(),
            Some(n) => format!("Every {n} hours"),
            None => custom(),
        },
        (m, "*", "*", "*") => match num(m) {
            Some(0) => "Every hour".into(),
            Some(m) => format!("Every hour at {m} minutes past"),
            None => custom(),
        },
        (m, h, "*", _) => match (num(m), num(h)) {
            (Some(m), Some(h)) => {
                let days = cron.week_days();
                match days_label(&days) {
                    Some(days) => format!("{days} at {}", at(h, m)),
                    None => custom(),
                }
            }
            _ => custom(),
        },
        (m, h, d, "*") => match (num(m), num(h), num(d)) {
            (Some(m), Some(h), Some(d)) => format!("Monthly on the {} at {}", ordinal(d), at(h, m)),
            _ => custom(),
        },
        _ => custom(),
    }
}

fn minute_of(time: NaiveDateTime) -> NaiveDateTime {
    time.with_second(0)
        .and_then(|t| t.with_nanosecond(0))
        .unwrap_or(time)
}

fn to_local(t: NaiveDateTime) -> DateTime<Local> {
    Local
        .from_local_datetime(&t)
        .earliest()
        .unwrap_or_else(Local::now)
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

    /// Uses what only some games have: announcing to players, or counting them.
    fn needs(&self) -> (bool, bool) {
        let announce = self
            .steps
            .iter()
            .any(|s| matches!(s, Step::Warn { .. } | Step::Say { .. }));
        let players = self.players != PlayersCondition::Any
            || matches!(self.when, When::Empty { .. })
            || self
                .steps
                .iter()
                .any(|s| matches!(s, Step::WaitForEmpty { .. }));
        (announce, players)
    }

    /// The next minute after `now` (local wall-clock time) it's due, if it's on.
    pub fn next_run(&self, now: NaiveDateTime) -> Option<NaiveDateTime> {
        if !self.enabled {
            return None;
        }
        self.when
            .next_at_or_after(minute_of(now) + chrono::Duration::minutes(1))
    }

    /// Its runs after `now` and up to `now + within`, at most `max`. Empty when it's off.
    pub fn upcoming(
        &self,
        now: NaiveDateTime,
        within: chrono::Duration,
        max: usize,
    ) -> Vec<NaiveDateTime> {
        if !self.enabled {
            return Vec::new();
        }
        self.when.upcoming(now, within, max)
    }

    /// When it runs and when next: "Every 6 hours · next at 6:00 PM", or "… · off".
    pub fn status(&self) -> String {
        let now = Local::now().naive_local();
        let describe = self.when.describe();
        if !self.enabled {
            return format!("{describe} · off");
        }
        if self.when.is_event() && self.when.problem().is_none() {
            return describe;
        }
        let next = match self.next_run(now) {
            Some(t) if t.date() == now.date() => t.format("next at %-I:%M %p"),
            Some(t) => t.format("next %a %-I:%M %p"),
            None if matches!(self.when, When::Once { .. }) && self.when.problem().is_none() => {
                return format!("{describe} · done");
            }
            None => return format!("{describe} · off"),
        };
        format!("{describe} · {next}")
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
        if let Some(p) = self
            .steps
            .iter()
            .enumerate()
            .find_map(|(i, s)| s.problem().map(|p| format!("Step {}: {p}", i + 1)))
        {
            return Some(p);
        }
        if self.when == When::Started && self.steps.iter().any(Step::changes_power) {
            return Some(
                "A schedule that runs when the server starts can't start, stop, restart or update it."
                    .into(),
            );
        }
        if matches!(self.when, When::Empty { .. }) && self.players == PlayersCondition::Some {
            return Some(
                "A schedule that runs when nobody's on can't also need someone online.".into(),
            );
        }
        None
    }

    fn check(&self) -> Result<()> {
        match self.problem() {
            Some(p) => Err(Error::InvalidState(p)),
            None => Ok(()),
        }
    }
}

/// Why a game can't run this schedule: it warns players but the game can't announce,
/// or it needs a player count Raptr can't get.
pub fn game_problem(
    schedule: &Schedule,
    can_announce: bool,
    counts_players: bool,
) -> Option<String> {
    let (announce, players) = schedule.needs();
    if announce && !can_announce {
        Some("This game can't show messages to players, so warn steps don't work for it.".into())
    } else if players && !counts_players {
        Some(
            "Raptr can't count this server's players, so it can't tell who's online or when it's empty."
                .into(),
        )
    } else {
        None
    }
}

fn say(text: &str) -> Step {
    Step::Say { text: text.into() }
}

fn warn(minutes: u32, about: &str) -> Step {
    Step::Warn {
        minutes,
        about: about.into(),
    }
}

/// "Automatic backup": a backup every `hours` (1 to 24).
pub fn automatic_backup(hours: u32) -> Schedule {
    Schedule {
        name: "Automatic backup".into(),
        when: When::every(hours.clamp(1, 24) * 60),
        steps: vec![Step::Backup],
        ..Default::default()
    }
}

/// A plain automatic backup: only a backup, every so many minutes. What the "every N
/// hours" setting makes, changes and removes.
fn is_plain_backup(s: &Schedule) -> bool {
    s.steps == [Step::Backup] && matches!(s.when, When::Every { .. })
}

/// How often the server backs up by itself, in hours (rounded up), from its enabled
/// backup-only schedules: what the Backups tab and Settings show. A schedule at set times
/// counts as daily. `None` is off.
pub fn backup_every_hours(schedules: &[Schedule]) -> Option<u32> {
    schedules
        .iter()
        .filter(|s| s.enabled && s.is_backup())
        .filter_map(|s| match &s.when {
            When::Every { minutes, .. } => Some(minutes.div_ceil(60).max(1)),
            When::Daily { .. } | When::Monthly { .. } | When::Cron { .. } => Some(24),
            When::Once { .. } | When::Started | When::Crashed | When::Empty { .. } => None,
        })
        .min()
}

/// Sets how often the server backs up by itself: one "Automatic backup" schedule every
/// `hours` (1 to 24), or none for `None` or 0. An existing one is changed rather than
/// another added, extra ones are removed, and other backup-only schedules are turned off
/// so [`backup_every_hours`] reads back what was set. True when something changed.
pub(crate) fn set_backup_every(schedules: &mut Vec<Schedule>, hours: Option<u32>) -> bool {
    let hours = hours.filter(|h| *h > 0).map(|h| h.min(24));
    let before = schedules.clone();
    let mut kept = false;
    schedules.retain_mut(|s| {
        if is_plain_backup(s) {
            let Some(h) = hours.filter(|_| !kept) else {
                return false;
            };
            kept = true;
            let fresh = automatic_backup(h);
            if s.when != fresh.when {
                s.when = fresh.when;
                // The names Raptr gives it follow the frequency; one of the user's stays.
                if matches!(s.name.as_str(), "Automatic backup" | "Daily backup") {
                    s.name = backup_name(h).into();
                }
            }
            s.enabled = true;
        } else if s.is_backup() {
            s.enabled = false;
        }
        true
    });
    if let (Some(h), false) = (hours, kept) {
        schedules.push(Schedule {
            id: new_id(),
            name: backup_name(h).into(),
            ..automatic_backup(h)
        });
    }
    *schedules != before
}

fn backup_name(hours: u32) -> &'static str {
    if hours >= 24 {
        "Daily backup"
    } else {
        "Automatic backup"
    }
}

/// "Daily restart" at `time` ("HH:MM"): backs up and restarts. With `warn` (games that
/// can announce), it first warns players and waits 5 minutes.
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
        when: When::daily(time, &WEEK),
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
        when: When::daily("05:00", &WEEK),
        steps: vec![Step::UpdateServer],
        ..Default::default()
    }
}

/// A ready-made schedule offered under NEW SCHEDULE.
#[derive(Debug, Clone, PartialEq)]
pub struct Template {
    /// A stable name: "nightly_restart".
    pub key: &'static str,
    pub title: &'static str,
    /// One sentence on what it does.
    pub description: &'static str,
    /// The schedule, named after the title.
    pub schedule: Schedule,
}

/// The ready-made schedules, in the order they're offered. `warn`: the game takes
/// Minecraft's `say`, so they can warn players. `counts_players`: Raptr can count the
/// players, so the ones about who's online are offered.
pub fn templates(warn: bool, counts_players: bool) -> Vec<Template> {
    let mut out = Vec::new();
    let mut add = |key, title, description, schedule: Schedule| {
        out.push(Template {
            key,
            title,
            description,
            schedule: Schedule {
                name: title.to_string(),
                ..schedule
            },
        });
    };
    let warned = |about: &str, then: &[Step]| {
        let mut steps = if warn {
            vec![self::warn(5, about)]
        } else {
            Vec::new()
        };
        steps.extend_from_slice(then);
        steps
    };
    add(
        "nightly_restart",
        "Restart every night",
        if warn {
            "Warns players 5 minutes ahead, backs up and restarts at 4:00 AM."
        } else {
            "Backs up and restarts at 4:00 AM, while nobody's playing."
        },
        Schedule {
            when: When::daily("04:00", &WEEK),
            steps: warned("The server restarts", &[Step::Backup, Step::Restart]),
            ..Default::default()
        },
    );
    add(
        "backups",
        "Back up every 6 hours",
        "Makes a backup at midnight, 6:00, noon and 6:00 PM while the server runs.",
        Schedule {
            when: When::every(360),
            steps: vec![Step::Backup],
            ..Default::default()
        },
    );
    add(
        "update",
        "Update overnight",
        "Installs the newest build of the server's version at 5:00 AM, safely: it backs up first and rolls back if the new build doesn't run.",
        Schedule {
            only_when_running: false,
            ..automatic_update()
        },
    );
    if counts_players {
        add(
            "empty_backup",
            "Back up when everyone leaves",
            "Makes a backup once nobody's been on for 10 minutes.",
            Schedule {
                when: When::Empty { minutes: 10 },
                steps: vec![Step::Backup],
                ..Default::default()
            },
        );
    }
    add(
        "bedtime",
        "Stop at night",
        if warn {
            "Warns players 5 minutes ahead and stops the server at 11:00 PM."
        } else {
            "Stops the server at 11:00 PM."
        },
        Schedule {
            when: When::daily("23:00", &WEEK),
            steps: warned("The server stops", &[Step::Stop]),
            ..Default::default()
        },
    );
    add(
        "morning",
        "Start in the morning",
        "Starts the server at 8:00 AM if it isn't running.",
        Schedule {
            only_when_running: false,
            when: When::daily("08:00", &WEEK),
            steps: vec![Step::Start],
            ..Default::default()
        },
    );
    if counts_players {
        add(
            "empty_restart",
            "Restart when it's quiet",
            "Restarts at 4:00 AM, but only if nobody's online then.",
            Schedule {
                players: PlayersCondition::None,
                when: When::daily("04:00", &WEEK),
                steps: vec![Step::Restart],
                ..Default::default()
            },
        );
    }
    if warn {
        add(
            "announce",
            "Announce every 30 minutes",
            if counts_players {
                "Sends a message to everyone every 30 minutes, when someone's playing."
            } else {
                "Sends a message to everyone every 30 minutes."
            },
            Schedule {
                players: if counts_players {
                    PlayersCondition::Some
                } else {
                    PlayersCondition::Any
                },
                when: When::every(30),
                steps: vec![say("Thanks for playing!")],
                ..Default::default()
            },
        );
        add(
            "after_start",
            "Run commands after it starts",
            "Types commands into the console each time the server finishes starting.",
            Schedule {
                when: When::Started,
                steps: vec![say("The server is up.")],
                ..Default::default()
            },
        );
    }
    out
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
    // Never a second one beside one already there.
    if let Some(hours) = every_hours.filter(|h| *h > 0)
        && !config.schedules.iter().any(is_plain_backup)
    {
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

use run::{RunGuard, is_running, mark_run, run_claimed, tick_at};
pub(crate) use run::{Trigger, on_empty, on_trigger, scheduler};

impl crate::Core {
    /// The server's schedules, in the order they were made.
    pub fn schedules(&self, id: &str) -> Result<Vec<Schedule>> {
        Ok(self.inner.config(id)?.schedules)
    }

    /// Ready-made schedules to start from. Not saved until passed to [`Self::add_schedule`].
    pub fn schedule_templates(&self, id: &str) -> Vec<Template> {
        templates(self.can_announce(id), self.reports_players(id))
    }

    /// A "Daily restart" schedule at `time` ("HH:MM") for this server's game.
    pub fn daily_restart_schedule(&self, id: &str, time: &str) -> Schedule {
        daily_restart(time, self.can_announce(id))
    }

    /// Whether the server's game can tell players something (`say`, `ServerChat`), so
    /// warn and say steps work.
    pub fn can_announce(&self, id: &str) -> bool {
        self.server(id)
            .and_then(|s| self.recipe(&s.config.recipe))
            .is_some_and(|r| r.announce_line("").is_some())
    }

    /// What's wrong with a timing for this server, if anything: its own problem, or an
    /// "empty" trigger on a game Raptr can't count players in.
    pub fn schedule_when_problem(&self, id: &str, when: &When) -> Option<String> {
        when.problem().or_else(|| {
            let probe = Schedule {
                when: when.clone(),
                ..Default::default()
            };
            game_problem(&probe, true, self.reports_players(id))
        })
    }

    /// The schedule's own problem, or what this server's game can't do for it.
    fn check_for(&self, id: &str, schedule: &Schedule) -> Result<()> {
        schedule.check()?;
        match game_problem(schedule, self.can_announce(id), self.reports_players(id)) {
            Some(p) => Err(Error::InvalidState(p)),
            None => Ok(()),
        }
    }

    /// Saves a new schedule and returns it with its id.
    pub fn add_schedule(&self, id: &str, schedule: Schedule) -> Result<Schedule> {
        self.check_for(id, &schedule)?;
        let schedule = Schedule {
            id: new_id(),
            name: schedule.name.trim().to_string(),
            last_run: None,
            last_ok: None,
            last_message: None,
            ..schedule
        };
        self.inner.modify_config(id, |config| {
            config.schedules.push(schedule.clone());
            Ok(())
        })?;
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

    /// Replaces the schedule with the same id. Its last run and how it went are kept.
    pub fn update_schedule(&self, id: &str, schedule: Schedule) -> Result<()> {
        self.check_for(id, &schedule)?;
        let name = self.inner.modify_config(id, |config| {
            let slot = config
                .schedules
                .iter_mut()
                .find(|s| s.id == schedule.id)
                .ok_or_else(|| Error::InvalidState("That schedule was deleted.".into()))?;
            *slot = Schedule {
                name: schedule.name.trim().to_string(),
                last_run: slot.last_run,
                last_ok: slot.last_ok,
                last_message: slot.last_message.take(),
                ..schedule
            };
            Ok(slot.name.clone())
        })?;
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
        self.inner.modify_config(id, |config| {
            let slot = config
                .schedules
                .iter_mut()
                .find(|s| s.id == schedule_id)
                .ok_or_else(|| Error::InvalidState("That schedule was deleted.".into()))?;
            slot.enabled = on;
            Ok(())
        })
    }

    pub fn delete_schedule(&self, id: &str, schedule_id: &str) -> Result<()> {
        let removed = self.inner.modify_config(id, |config| {
            let at = config.schedules.iter().position(|s| s.id == schedule_id);
            Ok(at.map(|at| config.schedules.remove(at)))
        })?;
        let Some(removed) = removed else {
            return Ok(());
        };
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

    /// Sets how often the server backs up by itself (its "Automatic backup" schedule):
    /// every `hours` (1 to 24), or off for `None` or 0. See [`set_backup_every`].
    pub fn set_backup_every_hours(&self, id: &str, hours: Option<u32>) -> Result<()> {
        self.inner.modify_config(id, |config| {
            set_backup_every(&mut config.schedules, hours);
            Ok(())
        })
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

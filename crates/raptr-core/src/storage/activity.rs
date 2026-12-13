//! Each server's activity log: what happened and when (started, crashed, backed up,
//! files deleted, add-ons changed, players joined…), kept as JSON lines in
//! `<data>/activity/<id>.jsonl`. The most players on each day are kept next to it, in
//! `<id>.peaks.json`.
//!
//! Who did something (the [`Actor`]) comes from the task it happens in: the control API
//! sets it for each request (you, or an AI tool through `raptr mcp`), schedules and
//! automatic jobs set their own, and [`crate::Core::spawn`] carries it into the tasks a
//! request starts.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

use chrono::{DateTime, Duration, FixedOffset, Local, NaiveDate, TimeZone};
use serde::{Deserialize, Serialize};

use crate::storage::paths::Paths;

/// Kept per server; older lines are dropped.
const KEEP: usize = 5000;
/// Days of player peaks kept.
const PEAK_DAYS: usize = 120;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Power,
    Crash,
    Install,
    Settings,
    Backup,
    Files,
    Addons,
    Schedule,
    Players,
    Network,
    /// A database host's alert (disk nearly full, connections near the most) and its
    /// recovery.
    Alert,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Power => "POWER",
            Kind::Crash => "CRASH",
            Kind::Install => "INSTALL",
            Kind::Settings => "SETTINGS",
            Kind::Backup => "BACKUP",
            Kind::Files => "FILES",
            Kind::Addons => "ADD-ONS",
            Kind::Schedule => "SCHEDULE",
            Kind::Players => "PLAYERS",
            Kind::Network => "NETWORK",
            Kind::Alert => "ALERT",
        }
    }

    /// Its name on the wire: "power", "addons"…
    pub fn word(self) -> &'static str {
        match self {
            Kind::Power => "power",
            Kind::Crash => "crash",
            Kind::Install => "install",
            Kind::Settings => "settings",
            Kind::Backup => "backup",
            Kind::Files => "files",
            Kind::Addons => "addons",
            Kind::Schedule => "schedule",
            Kind::Players => "players",
            Kind::Network => "network",
            Kind::Alert => "alert",
        }
    }

    pub fn parse(word: &str) -> Option<Kind> {
        let word = word.trim().to_lowercase();
        Kind::ALL.into_iter().find(|k| k.word() == word)
    }

    /// The server tab an entry of this kind belongs to, unless it says otherwise.
    fn tab(self) -> Option<&'static str> {
        Some(match self {
            Kind::Power | Kind::Crash => "console",
            Kind::Install | Kind::Settings => "settings",
            Kind::Backup => "backups",
            Kind::Files => "files",
            Kind::Addons => "addons",
            Kind::Schedule => "schedules",
            Kind::Players => "players",
            Kind::Network => "network",
            Kind::Alert => return None,
        })
    }

    pub const ALL: [Kind; 11] = [
        Kind::Power,
        Kind::Crash,
        Kind::Install,
        Kind::Settings,
        Kind::Backup,
        Kind::Files,
        Kind::Addons,
        Kind::Schedule,
        Kind::Players,
        Kind::Network,
        Kind::Alert,
    ];
}

// Who did it -------------------------------------------------------------------------------

/// Who did something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Actor {
    /// The person: the app, or the `raptr` command.
    You,
    /// An AI tool, through `raptr mcp`.
    Ai,
    /// One of the server's schedules.
    Schedule,
    /// Something Raptr does by itself: automatic backups and updates, restarting after a
    /// crash, stopping when empty.
    Auto,
    /// Someone through Raptr Cloud: "Ada (operator) via Raptr Cloud (Ada's Mac)".
    Cloud(std::sync::Arc<str>),
}

impl Actor {
    pub fn word(&self) -> &'static str {
        match self {
            Actor::You => "you",
            Actor::Ai => "ai",
            Actor::Schedule => "schedule",
            Actor::Auto => "auto",
            Actor::Cloud(_) => "cloud",
        }
    }

    /// Who exactly, when the word isn't enough (a Raptr Cloud user and device).
    pub fn by(&self) -> Option<String> {
        match self {
            Actor::Cloud(by) => Some(by.to_string()),
            _ => None,
        }
    }

    /// Someone using this machine through Raptr Cloud, from `device`, with their team
    /// `role` when the token names one: "Ada (operator) via Raptr Cloud (Ada's Mac)".
    pub fn cloud(name: &str, device: &str, role: Option<&str>) -> Actor {
        let name = name.trim();
        let mut who = if name.is_empty() { "Someone" } else { name }.to_string();
        if let Some(role) = role.map(str::trim).filter(|r| !r.is_empty()) {
            who.push_str(&format!(" ({role})"));
        }
        let device = device.trim();
        Actor::Cloud(if device.is_empty() {
            format!("{who} via Raptr Cloud").into()
        } else {
            format!("{who} via Raptr Cloud ({device})").into()
        })
    }

    /// The actor for a control connection that said it's `client` in `hello`
    /// ("mcp" or "ai" for AI tools; anything else is the person).
    pub fn of_client(client: Option<&str>) -> Actor {
        match client.map(str::to_ascii_lowercase).as_deref() {
            Some("mcp" | "ai") => Actor::Ai,
            _ => Actor::You,
        }
    }
}

tokio::task_local! {
    static ACTOR: Actor;
    static REASON: String;
}

/// Runs `f` (a start, stop, restart or kill) with the reason the caller gave, so the
/// activity entry it leads to says why.
pub fn with_reason<R>(reason: Option<&str>, f: impl FnOnce() -> R) -> R {
    match reason {
        Some(reason) => REASON.sync_scope(reason.to_string(), f),
        None => f(),
    }
}

/// The reason given for what the current task does, if any.
pub fn current_reason() -> Option<String> {
    REASON.try_with(Clone::clone).ok()
}

/// Who the current task works for, if anyone said.
pub fn current_actor() -> Option<Actor> {
    ACTOR.try_with(Clone::clone).ok()
}

/// Runs `future` on behalf of `actor`.
pub async fn acting_as<F: Future>(actor: Actor, future: F) -> F::Output {
    ACTOR.scope(actor, future).await
}

/// Runs `f` on behalf of `actor` (for synchronous calls like starting a server).
pub fn acting_as_sync<R>(actor: Actor, f: impl FnOnce() -> R) -> R {
    ACTOR.sync_scope(actor, f)
}

/// `future`, run on behalf of whoever the current task works for: for tasks a request
/// spawns.
pub fn keep_actor<F: Future>(future: F) -> impl Future<Output = F::Output> {
    let actor = current_actor();
    async move {
        match actor {
            Some(actor) => ACTOR.scope(actor, future).await,
            None => future.await,
        }
    }
}

// Entries ----------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub time: DateTime<Local>,
    pub kind: Kind,
    pub text: String,
    /// you, ai, schedule, auto or cloud.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    /// Who exactly, for cloud: "Ada via Raptr Cloud (Ada's Mac)".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// More about it: settings changed (old → new), files, a crash's diagnosis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// What happened, for grouping: start, stop, crash, join, backup…
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    /// Who or what it was about: a player, a file, an add-on, a backup.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    /// The server tab it belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
}

/// An entry being written: `Event::new(Kind::Backup, "Backup made").subject(name).record(…)`.
/// The actor is the current task's unless set; the tab is the kind's unless set.
#[derive(Debug, Clone)]
#[must_use = "an activity event does nothing until it's recorded"]
pub struct Event {
    entry: Entry,
    actor_set: bool,
}

impl Event {
    pub fn new(kind: Kind, text: impl Into<String>) -> Self {
        Self {
            entry: Entry {
                time: Local::now(),
                kind,
                text: text.into(),
                actor: None,
                by: None,
                detail: None,
                event: None,
                subject: None,
                tab: kind.tab().map(str::to_string),
            },
            actor_set: false,
        }
    }

    pub fn actor(mut self, actor: Option<Actor>) -> Self {
        self.entry.actor = actor.as_ref().map(|a| a.word().to_string());
        self.entry.by = actor.as_ref().and_then(Actor::by);
        self.actor_set = true;
        self
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        let detail = detail.into();
        self.entry.detail = (!detail.trim().is_empty()).then_some(detail);
        self
    }

    pub fn maybe_detail(self, detail: Option<String>) -> Self {
        match detail {
            Some(d) => self.detail(d),
            None => self,
        }
    }

    pub fn event(mut self, event: &str) -> Self {
        self.entry.event = Some(event.to_string());
        self
    }

    pub fn subject(mut self, subject: impl Into<String>) -> Self {
        let subject = subject.into();
        self.entry.subject = (!subject.trim().is_empty()).then_some(subject);
        self
    }

    pub fn tab(mut self, tab: &str) -> Self {
        self.entry.tab = Some(tab.to_string());
        self
    }

    pub fn kind(&self) -> Kind {
        self.entry.kind
    }

    /// The entry as it will be written.
    pub fn into_entry(mut self) -> Entry {
        if !self.actor_set {
            let actor = current_actor();
            self.entry.actor = actor.as_ref().map(|a| a.word().to_string());
            self.entry.by = actor.as_ref().and_then(Actor::by);
        }
        self.entry
    }

    /// Appends it to the server's log.
    pub fn record(self, paths: &Paths, id: &str) {
        append(paths, id, &self.into_entry());
    }
}

fn path(paths: &Paths, id: &str) -> PathBuf {
    paths.root().join("activity").join(format!("{id}.jsonl"))
}

fn peaks_path(paths: &Paths, id: &str) -> PathBuf {
    paths
        .root()
        .join("activity")
        .join(format!("{id}.peaks.json"))
}

/// Adds a plain line; [`Event`] adds one with more to it.
pub fn record(paths: &Paths, id: &str, kind: Kind, text: impl Into<String>) {
    Event::new(kind, text).record(paths, id);
}

/// Held while a log is appended to or rewritten, so a line added during a rewrite
/// isn't lost. One for every log: writes are small and rare.
static WRITING: Mutex<()> = Mutex::new(());

fn append(paths: &Paths, id: &str, entry: &Entry) {
    let _one_at_a_time = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let path = path(paths, id);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(line) = serde_json::to_string(entry) else {
        return;
    };
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(file, "{line}");
    }
    // Trim now and then, when the file is clearly over the limit.
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > (KEEP as u64) * 400) {
        let all = list(paths, id, usize::MAX);
        rewrite(&path, all.into_iter().take(KEEP).rev().collect());
    }
}

/// Writes `entries` (oldest first) as the whole log.
fn rewrite(path: &std::path::Path, entries: Vec<Entry>) {
    let kept: Vec<String> = entries
        .iter()
        .filter_map(|e| serde_json::to_string(e).ok())
        .collect();
    let tmp = path.with_extension("jsonl.tmp");
    if std::fs::write(&tmp, kept.join("\n") + "\n").is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// Adds `detail` to the newest entry with `event` among the last few, if it has none
/// yet (a crash's diagnosis, which comes in a moment after the crash).
pub fn add_detail(paths: &Paths, id: &str, event: &str, detail: &str) {
    let _one_at_a_time = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let path = path(paths, id);
    let mut all = list(paths, id, usize::MAX);
    let Some(entry) = all
        .iter_mut()
        .take(20)
        .find(|e| e.event.as_deref() == Some(event))
    else {
        return;
    };
    if entry.detail.is_some() {
        return;
    }
    entry.detail = Some(detail.to_string());
    all.reverse();
    rewrite(&path, all);
}

/// Newest first, up to `limit`.
pub fn list(paths: &Paths, id: &str, limit: usize) -> Vec<Entry> {
    let Ok(text) = std::fs::read_to_string(path(paths, id)) else {
        return Vec::new();
    };
    text.lines()
        .rev()
        .filter_map(|line| serde_json::from_str(line).ok())
        .take(limit)
        .collect()
}

/// Which entries [`query`] returns.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// Only older ones.
    pub before: Option<DateTime<FixedOffset>>,
    /// Only these kinds (all when `None`).
    pub kinds: Option<Vec<Kind>>,
    /// Only ones whose text, detail or subject has this, in any case.
    pub search: Option<String>,
}

impl Filter {
    pub fn matches(&self, e: &Entry) -> bool {
        if let Some(before) = self.before
            && e.time >= before
        {
            return false;
        }
        if let Some(kinds) = &self.kinds
            && !kinds.contains(&e.kind)
        {
            return false;
        }
        if let Some(search) = self.search.as_deref().map(str::trim)
            && !search.is_empty()
        {
            let search = search.to_lowercase();
            let has = |s: Option<&str>| s.is_some_and(|s| s.to_lowercase().contains(&search));
            if !(has(Some(&e.text)) || has(e.detail.as_deref()) || has(e.subject.as_deref())) {
                return false;
            }
        }
        true
    }
}

/// Newest first: the first `limit` entries that pass `filter`.
pub fn query(paths: &Paths, id: &str, filter: &Filter, limit: usize) -> Vec<Entry> {
    list(paths, id, usize::MAX)
        .into_iter()
        .filter(|e| filter.matches(e))
        .take(limit)
        .collect()
}

pub fn remove(paths: &Paths, id: &str) {
    let _ = std::fs::remove_file(path(paths, id));
    let _ = std::fs::remove_file(peaks_path(paths, id));
    if let Some(cache) = PEAKS.lock().unwrap().as_mut() {
        cache.retain(|(root, sid), _| !(root == paths.root() && sid == id));
    }
}

// Player peaks -------------------------------------------------------------------------------

/// Today's peak per data folder and server, so the file is only written when it rises.
type PeakCache = HashMap<(PathBuf, String), (NaiveDate, u32)>;
static PEAKS: Mutex<Option<PeakCache>> = Mutex::new(None);

fn read_peaks(paths: &Paths, id: &str) -> BTreeMap<String, u32> {
    std::fs::read_to_string(peaks_path(paths, id))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// The most players on each day (YYYY-MM-DD, local).
pub fn peaks(paths: &Paths, id: &str) -> BTreeMap<String, u32> {
    read_peaks(paths, id)
}

/// Notes how many players are on now, keeping each day's most.
pub fn note_players(paths: &Paths, id: &str, online: u32) {
    let today = Local::now().date_naive();
    let key = (paths.root().to_path_buf(), id.to_string());
    let mut cache = PEAKS.lock().unwrap();
    let cache = cache.get_or_insert_with(HashMap::new);
    let known = match cache.get(&key) {
        Some((day, peak)) if *day == today => Some(*peak),
        _ => read_peaks(paths, id).get(&today.to_string()).copied(),
    };
    if known.is_some_and(|peak| peak >= online) {
        cache.insert(key, (today, known.unwrap_or(0)));
        return;
    }
    cache.insert(key, (today, online));
    let mut all = read_peaks(paths, id);
    all.insert(today.to_string(), online);
    while all.len() > PEAK_DAYS {
        let Some(oldest) = all.keys().next().cloned() else {
            break;
        };
        all.remove(&oldest);
    }
    let path = peaks_path(paths, id);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string(&all) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

// The summary ------------------------------------------------------------------------------

/// Whether an entry started the server (`Some(true)`) or ended a run (`Some(false)`).
/// Reads older entries (written before `event`) by their text.
pub fn power_change(e: &Entry) -> Option<bool> {
    match e.event.as_deref() {
        Some("start") => return Some(true),
        Some("stop" | "restart" | "kill" | "crash") => return Some(false),
        Some(_) => return None,
        None => {}
    }
    match e.kind {
        Kind::Power if e.text == "Started" => Some(true),
        Kind::Power if e.text.starts_with("Stopped") => Some(false),
        Kind::Crash => Some(false),
        _ => None,
    }
}

fn is_start(e: &Entry) -> bool {
    e.event.as_deref() == Some("start")
        || (e.event.is_none() && e.kind == Kind::Power && e.text == "Started")
}

fn is_crash(e: &Entry) -> bool {
    e.event.as_deref() == Some("crash") || (e.event.is_none() && e.kind == Kind::Crash)
}

fn is_backup(e: &Entry) -> bool {
    e.event.as_deref() == Some("backup")
        || (e.event.is_none() && e.kind == Kind::Backup && e.text.contains("backup made"))
}

/// One day of [`summary`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Day {
    pub date: NaiveDate,
    pub uptime_secs: u32,
    pub starts: u32,
    pub crashes: u32,
    pub backups: u32,
    pub peak_players: Option<u32>,
}

/// Seconds running on each of `days` (consecutive, oldest first), from power changes
/// (oldest first; `true` = started). A run still going at the end counts up to `now`
/// when `running_now`; a run the log never saw end (Raptr itself stopped) counts up to
/// the last thing the log saw after it, `last_seen`.
pub fn uptime_per_day<Tz: TimeZone>(
    changes: &[(DateTime<Tz>, bool)],
    days: &[NaiveDate],
    tz: &Tz,
    now: DateTime<Tz>,
    running_now: bool,
    last_seen: Option<DateTime<Tz>>,
) -> Vec<u32> {
    let day_start = |d: NaiveDate| -> DateTime<Tz> {
        let midnight = d.and_hms_opt(0, 0, 0).unwrap_or_default();
        tz.from_local_datetime(&midnight)
            .earliest()
            .unwrap_or_else(|| tz.from_utc_datetime(&midnight))
    };
    let (Some(first), Some(last)) = (days.first(), days.last()) else {
        return Vec::new();
    };
    let window_start = day_start(*first);
    let window_end = day_start(*last + Duration::days(1)).min(now.clone());

    // The running stretches, as [from, to).
    let mut runs: Vec<(DateTime<Tz>, DateTime<Tz>)> = Vec::new();
    let mut since: Option<DateTime<Tz>> = None;
    for (at, started) in changes {
        match (started, &since) {
            (true, None) => since = Some(at.clone()),
            (false, Some(from)) => {
                runs.push((from.clone(), at.clone()));
                since = None;
            }
            _ => {}
        }
    }
    match since {
        Some(from) if running_now => runs.push((from, now.clone())),
        Some(from) => {
            let end = last_seen.filter(|t| *t > from).unwrap_or(from.clone());
            runs.push((from, end));
        }
        // It runs, but the log never saw it start: count from the last change.
        None if running_now => {
            let from = changes
                .last()
                .map(|(at, _)| at.clone())
                .unwrap_or(window_start.clone());
            runs.push((from, now.clone()));
        }
        None => {}
    }

    days.iter()
        .map(|d| {
            let start = day_start(*d).max(window_start.clone());
            let end = day_start(*d + Duration::days(1)).min(window_end.clone());
            if end <= start {
                return 0;
            }
            let secs: i64 = runs
                .iter()
                .map(|(from, to)| {
                    let a = from.clone().max(start.clone());
                    let b = to.clone().min(end.clone());
                    (b - a).num_milliseconds().max(0)
                })
                .sum();
            // Rounded, not cut: a run split at midnight keeps its last second.
            let secs = (secs + 500) / 1000;
            u32::try_from(secs).unwrap_or(u32::MAX)
        })
        .collect()
}

/// The last `days` days (today included, oldest first), and how many entries of each
/// kind the whole log has.
pub fn summary(
    paths: &Paths,
    id: &str,
    days: u32,
    running_now: bool,
) -> (Vec<Day>, BTreeMap<String, u32>) {
    let now = Local::now();
    let mut entries = list(paths, id, usize::MAX);
    entries.reverse(); // oldest first
    summarize(&entries, &read_peaks(paths, id), days, now, running_now)
}

fn summarize(
    entries: &[Entry],
    peaks: &BTreeMap<String, u32>,
    days: u32,
    now: DateTime<Local>,
    running_now: bool,
) -> (Vec<Day>, BTreeMap<String, u32>) {
    let today = now.date_naive();
    let dates: Vec<NaiveDate> = (0..days.max(1))
        .rev()
        .map(|back| today - Duration::days(i64::from(back)))
        .collect();
    let changes: Vec<(DateTime<Local>, bool)> = entries
        .iter()
        .filter_map(|e| power_change(e).map(|c| (e.time, c)))
        .collect();
    let last_seen = entries.last().map(|e| e.time);
    let uptime = uptime_per_day(&changes, &dates, &Local, now, running_now, last_seen);

    let mut out: Vec<Day> = dates
        .iter()
        .zip(uptime)
        .map(|(date, uptime_secs)| Day {
            date: *date,
            uptime_secs,
            starts: 0,
            crashes: 0,
            backups: 0,
            peak_players: peaks.get(&date.to_string()).copied(),
        })
        .collect();
    let mut counts: BTreeMap<String, u32> = Kind::ALL
        .iter()
        .map(|k| (k.word().to_string(), 0))
        .collect();
    for e in entries {
        *counts.entry(e.kind.word().to_string()).or_default() += 1;
        let date = e.time.date_naive();
        let Some(day) = out.iter_mut().find(|d| d.date == date) else {
            continue;
        };
        day.starts += u32::from(is_start(e));
        day.crashes += u32::from(is_crash(e));
        day.backups += u32::from(is_backup(e));
    }
    (out, counts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn records_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        record(&paths, "s", Kind::Power, "Started");
        record(&paths, "s", Kind::Crash, "Crashed (exit code 1)");
        let list = list(&paths, "s", 10);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].kind, Kind::Crash);
        assert_eq!(list[1].text, "Started");
    }

    #[test]
    fn old_lines_still_read_and_new_fields_stay_out_when_empty() {
        let old = r#"{"time":"2026-01-02T03:04:05+00:00","kind":"power","text":"Started"}"#;
        let e: Entry = serde_json::from_str(old).unwrap();
        assert_eq!(e.text, "Started");
        assert!(e.actor.is_none() && e.event.is_none());
        assert_eq!(power_change(&e), Some(true));
        let line = serde_json::to_string(&e).unwrap();
        assert!(!line.contains("actor") && !line.contains("detail"));
    }

    #[test]
    fn events_carry_their_fields_and_the_actor() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        acting_as_sync(Actor::Ai, || {
            Event::new(Kind::Backup, "Backup made")
                .event("backup")
                .subject("2026-12-09 backup")
                .record(&paths, "s");
        });
        Event::new(Kind::Players, "Steve joined")
            .actor(None)
            .event("join")
            .subject("Steve")
            .record(&paths, "s");
        let list = list(&paths, "s", 10);
        assert_eq!(list[0].subject.as_deref(), Some("Steve"));
        assert_eq!(list[0].actor, None);
        assert_eq!(list[0].tab.as_deref(), Some("players"));
        assert_eq!(list[1].actor.as_deref(), Some("ai"));
        assert_eq!(list[1].tab.as_deref(), Some("backups"));
    }

    #[test]
    fn the_actor_follows_spawned_work() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let seen = rt.block_on(acting_as(Actor::Schedule, async {
            tokio::spawn(keep_actor(async { current_actor() }))
                .await
                .unwrap()
        }));
        assert_eq!(seen, Some(Actor::Schedule));
        assert_eq!(current_actor(), None);
        assert_eq!(Actor::of_client(Some("mcp")), Actor::Ai);
        assert_eq!(Actor::of_client(None), Actor::You);
    }

    #[test]
    fn filters_by_time_kind_and_words() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        record(&paths, "s", Kind::Power, "Started");
        Event::new(Kind::Settings, "Changed settings")
            .detail("Max players: 10 → 20")
            .record(&paths, "s");
        Event::new(Kind::Players, "Joined")
            .subject("Notch")
            .record(&paths, "s");
        let all = list(&paths, "s", 10);
        let words = |w: &str| Filter {
            search: Some(w.into()),
            ..Filter::default()
        };
        assert_eq!(query(&paths, "s", &words("MAX PLAYERS"), 10).len(), 1);
        assert_eq!(query(&paths, "s", &words("notch"), 10).len(), 1);
        let power = Filter {
            kinds: Some(vec![Kind::Power, Kind::Players]),
            ..Filter::default()
        };
        assert_eq!(query(&paths, "s", &power, 10).len(), 2);
        assert_eq!(query(&paths, "s", &power, 1).len(), 1);
        let older = Filter {
            before: Some(all[0].time.fixed_offset()),
            ..Filter::default()
        };
        assert!(
            query(&paths, "s", &older, 10)
                .iter()
                .all(|e| e.time < all[0].time)
        );
    }

    #[test]
    fn details_are_added_to_the_last_crash() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        Event::new(Kind::Crash, "Crashed")
            .event("crash")
            .record(&paths, "s");
        record(&paths, "s", Kind::Power, "Something else");
        add_detail(&paths, "s", "crash", "It ran out of memory");
        add_detail(&paths, "s", "crash", "Not this one");
        let list = list(&paths, "s", 10);
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].detail.as_deref(), Some("It ran out of memory"));
    }

    #[test]
    fn peaks_only_rise() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        note_players(&paths, "p", 3);
        note_players(&paths, "p", 1);
        note_players(&paths, "p", 5);
        note_players(&paths, "p", 4);
        let today = Local::now().date_naive().to_string();
        assert_eq!(peaks(&paths, "p").get(&today), Some(&5));
    }

    fn at(day: u32, h: u32, m: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 3, day, h, m, 0).unwrap()
    }

    fn days(from: u32, to: u32) -> Vec<NaiveDate> {
        (from..=to)
            .map(|d| NaiveDate::from_ymd_opt(2026, 3, d).unwrap())
            .collect()
    }

    #[test]
    fn uptime_splits_runs_across_midnight() {
        let changes = [(at(1, 23, 0), true), (at(2, 1, 0), false)];
        let up = uptime_per_day(&changes, &days(1, 3), &Utc, at(3, 12, 0), false, None);
        assert_eq!(up, vec![3600, 3600, 0]);
    }

    #[test]
    fn a_crash_ends_a_run() {
        let changes = [
            (at(2, 10, 0), true),
            (at(2, 10, 30), false), // crashed
            (at(2, 11, 0), true),
            (at(2, 11, 15), false),
        ];
        let up = uptime_per_day(&changes, &days(2, 2), &Utc, at(3, 0, 0), false, None);
        assert_eq!(up, vec![45 * 60]);
    }

    #[test]
    fn a_server_still_running_counts_until_now() {
        let changes = [(at(1, 22, 0), true)];
        let up = uptime_per_day(&changes, &days(2, 3), &Utc, at(3, 6, 0), true, None);
        // Running at the window's start: all of day 2, and today until now.
        assert_eq!(up, vec![86_400, 6 * 3600]);
    }

    #[test]
    fn a_run_the_log_never_saw_end_stops_at_the_last_entry() {
        let changes = [(at(2, 10, 0), true)];
        let up = uptime_per_day(
            &changes,
            &days(2, 2),
            &Utc,
            at(3, 12, 0),
            false,
            Some(at(2, 12, 0)),
        );
        assert_eq!(up, vec![2 * 3600]);
    }

    #[test]
    fn summary_counts_starts_crashes_and_backups() {
        let now = Local::now();
        let entry = |kind, text: &str, event: Option<&str>, ago_min: i64| Entry {
            time: now - Duration::minutes(ago_min),
            kind,
            text: text.into(),
            actor: None,
            by: None,
            detail: None,
            event: event.map(str::to_string),
            subject: None,
            tab: None,
        };
        let entries = vec![
            entry(Kind::Power, "Started", None, 30),
            entry(Kind::Crash, "Crashed: boom", Some("crash"), 20),
            entry(Kind::Power, "Started", Some("start"), 10),
            entry(Kind::Backup, "Automatic backup made (1 MB)", None, 5),
        ];
        let (days, counts) = summarize(&entries, &BTreeMap::new(), 7, now, true);
        assert_eq!(days.len(), 7);
        let today = days.last().unwrap();
        assert_eq!(today.date, now.date_naive());
        // Midnight may have passed in the last 30 minutes; count over the whole week.
        let total = |f: fn(&Day) -> u32| days.iter().map(f).sum::<u32>();
        assert_eq!(total(|d| d.starts), 2);
        assert_eq!(total(|d| d.crashes), 1);
        assert_eq!(total(|d| d.backups), 1);
        assert_eq!(total(|d| d.uptime_secs), 20 * 60);
        assert_eq!(counts["power"], 2);
        assert_eq!(counts["network"], 0);
    }
}

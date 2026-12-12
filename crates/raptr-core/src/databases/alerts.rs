//! A host's activity and alerts (decision 0010, stage 3).
//!
//! Its starts, stops and problems are kept in its activity log (`_db-<host>`, like a
//! server's). Four problems are alerts: it stopped by itself, the disk its data is on is
//! nearly full, its connections stay near the most it takes for a few minutes, and a
//! scheduled backup failed. An alert goes to its activity, to the app (an event it shows
//! as a notice) and to the webhook when its switch in Settings is on.
//!
//! No storms: a problem is told once, and not again within 15 minutes of the last time;
//! once it's fine again, that's told once too. The disk and connections must drop well
//! below the line to count as fine, so a host hovering at it doesn't flap.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::metrics::{Connections, Disk};
use super::{DbHost, HostState, host};
use crate::integrations::alerts::{self as webhook, AlertEvent};
use crate::protocol::DbAlertKind;
use crate::server::Inner;
use crate::storage::activity::{self, Kind};
use crate::storage::backup::human_size;
use crate::{Error, Event};

/// The disk is nearly full from this share used, or under [`DISK_LEAST_FREE`] free…
pub(crate) const DISK_FULL: f64 = 0.90;
pub(crate) const DISK_LEAST_FREE: u64 = 1024 * 1024 * 1024;
/// …and fine again under this share, with twice that free.
pub(crate) const DISK_FINE: f64 = 0.85;
/// Connections are near the most from this share, for [`CONNECTIONS_HOLD`]…
pub(crate) const CONNECTIONS_HIGH: f64 = 0.90;
pub(crate) const CONNECTIONS_HOLD: Duration = Duration::from_secs(3 * 60);
/// …and fine again under this share.
pub(crate) const CONNECTIONS_FINE: f64 = 0.80;
/// The least time between two alerts of one kind for one host.
const QUIET: Duration = Duration::from_secs(15 * 60);

/// Where a host's activity is kept: the same id as its backups, which no server has.
pub fn activity_id(host: &str) -> String {
    super::dumps::backup_id(host)
}

/// One problem of one host, over time.
#[derive(Debug, Default, Clone)]
pub(crate) struct Condition {
    /// Bad since then.
    since: Option<Instant>,
    /// Told, and not yet fine again.
    raised: bool,
    last_raised: Option<Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Change {
    Raise,
    Recover,
}

impl Condition {
    /// The problem is `bad` at `now`: raised once it has been for `hold` (and nothing
    /// was raised in the last 15 minutes), recovered once when it no longer is.
    pub fn observe(&mut self, bad: bool, now: Instant, hold: Duration) -> Option<Change> {
        if !bad {
            self.since = None;
            return std::mem::take(&mut self.raised).then_some(Change::Recover);
        }
        let since = *self.since.get_or_insert(now);
        if self.raised || now.saturating_duration_since(since) < hold {
            return None;
        }
        if self
            .last_raised
            .is_some_and(|t| now.saturating_duration_since(t) < QUIET)
        {
            return None;
        }
        self.raised = true;
        self.last_raised = Some(now);
        Some(Change::Raise)
    }

    pub fn raised(&self) -> bool {
        self.raised
    }

    /// Forgets that it was raised, without telling anyone (the host was stopped).
    fn settle(&mut self) {
        self.since = None;
        self.raised = false;
    }
}

/// Whether the disk counts as nearly full; `raised` when that was already told.
pub(crate) fn disk_bad(d: &Disk, raised: bool) -> bool {
    if d.total == 0 {
        return false;
    }
    if raised {
        d.used_share() >= DISK_FINE || d.free < 2 * DISK_LEAST_FREE
    } else {
        d.used_share() >= DISK_FULL || d.free < DISK_LEAST_FREE
    }
}

/// Whether the connections count as near the most; `raised` as for [`disk_bad`].
pub(crate) fn connections_bad(c: &Connections, raised: bool) -> bool {
    if c.max == 0 {
        return false;
    }
    let share = f64::from(c.current) / f64::from(c.max);
    share
        >= if raised {
            CONNECTIONS_FINE
        } else {
            CONNECTIONS_HIGH
        }
}

/// Each host's conditions, by container name (so per data folder) and kind.
static CONDITIONS: Mutex<Option<HashMap<(String, DbAlertKind), Condition>>> = Mutex::new(None);

/// Looks at one condition: `bad` is told whether it was raised.
fn step(
    inner: &Inner,
    host: &str,
    kind: DbAlertKind,
    bad: impl FnOnce(bool) -> bool,
    hold: Duration,
) -> Option<Change> {
    let mut all = CONDITIONS.lock().unwrap_or_else(|e| e.into_inner());
    let c = all
        .get_or_insert_with(HashMap::new)
        .entry((host::docker_name(&inner.paths, host), kind))
        .or_default();
    let bad = bad(c.raised());
    c.observe(bad, Instant::now(), hold)
}

/// Forgets a deleted host's conditions.
pub(crate) fn forget(inner: &Inner, host: &str) {
    let name = host::docker_name(&inner.paths, host);
    if let Some(all) = CONDITIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
    {
        all.retain(|(n, _), _| *n != name);
    }
}

/// Tells the host's activity, the app, and the webhook when its switch is on.
fn tell(inner: &Inner, h: &DbHost, kind: DbAlertKind, change: Change, text: String) {
    let ok = change == Change::Recover;
    let (log_kind, event) = match (kind, ok) {
        (DbAlertKind::Down, false) => (Kind::Crash, "crash"),
        (DbAlertKind::Down, true) => (Kind::Power, "recovered"),
        (DbAlertKind::Backup, false) => (Kind::Backup, "backup_failed"),
        (DbAlertKind::Backup, true) => (Kind::Backup, "recovered"),
        (_, false) => (Kind::Alert, "alert"),
        (_, true) => (Kind::Alert, "recovered"),
    };
    activity::Event::new(log_kind, text.clone())
        .event(event)
        .actor(None)
        .record(&inner.paths, &activity_id(&h.id));
    inner.emit(Event::DbAlert {
        id: h.id.clone(),
        kind,
        text: text.clone(),
        ok,
    });
    let settings = crate::storage::settings::load(&inner.paths);
    let switch = match kind {
        DbAlertKind::Down => AlertEvent::DbDown,
        DbAlertKind::Disk => AlertEvent::DbDisk,
        DbAlertKind::Connections => AlertEvent::DbConnections,
        DbAlertKind::Backup => AlertEvent::DbBackupFailed,
    };
    if webhook::wanted(&settings, switch) && settings.webhook_url.is_some() {
        let http = inner.http.clone();
        let message = format!("**{}** (database) · {text}", h.name);
        inner
            .rt
            .spawn(async move { webhook::send(&http, &settings, &message).await });
    }
}

/// The alert check's readings of a running host (`None`: not read this time).
pub(crate) fn observe(
    inner: &Inner,
    h: &DbHost,
    disk: Option<Disk>,
    connections: Option<Connections>,
) {
    if let Some(d) = disk {
        let change = step(
            inner,
            &h.id,
            DbAlertKind::Disk,
            |raised| disk_bad(&d, raised),
            Duration::ZERO,
        );
        let free = format!("{} free of {}", human_size(d.free), human_size(d.total));
        match change {
            Some(Change::Raise) => tell(
                inner,
                h,
                DbAlertKind::Disk,
                Change::Raise,
                format!(
                    "The disk its data is on is nearly full: {free}. Free some space, or move the container engine's disk somewhere roomier."
                ),
            ),
            Some(Change::Recover) => tell(
                inner,
                h,
                DbAlertKind::Disk,
                Change::Recover,
                format!("The disk its data is on has room again: {free}."),
            ),
            None => {}
        }
    }
    if let Some(c) = connections {
        let change = step(
            inner,
            &h.id,
            DbAlertKind::Connections,
            |raised| connections_bad(&c, raised),
            CONNECTIONS_HOLD,
        );
        let count = format!("{} of {}", c.current, c.max);
        match change {
            Some(Change::Raise) => tell(
                inner,
                h,
                DbAlertKind::Connections,
                Change::Raise,
                format!(
                    "Its connections have been near the most it takes for a few minutes: {count}. Give it more memory (it takes more connections), or look for a plugin that doesn't close its own."
                ),
            ),
            Some(Change::Recover) => tell(
                inner,
                h,
                DbAlertKind::Connections,
                Change::Recover,
                format!("Its connections are back down: {count}."),
            ),
            None => {}
        }
    }
}

/// A host's state changed (from `host`): its activity, and the "down" alert.
pub(crate) fn on_state(
    inner: &Inner,
    id: &str,
    before: HostState,
    now: HostState,
    error: Option<&str>,
) {
    if before == now {
        return;
    }
    let Ok(h) = host::host(inner, id) else {
        return;
    };
    let log = |kind: Kind, text: String, event: &str| {
        activity::Event::new(kind, text)
            .event(event)
            .record(&inner.paths, &activity_id(id));
    };
    let down = |bad: bool| step(inner, id, DbAlertKind::Down, |_| bad, Duration::ZERO);
    match (before, now) {
        (HostState::Running, HostState::Failed | HostState::NoEngine) => {
            let why = error.unwrap_or("it stopped unexpectedly");
            if down(true) == Some(Change::Raise) {
                tell(
                    inner,
                    &h,
                    DbAlertKind::Down,
                    Change::Raise,
                    format!("Stopped by itself: {why}"),
                );
            } else {
                log(Kind::Crash, format!("Stopped by itself: {why}"), "crash");
            }
        }
        (_, HostState::Running) => {
            log(Kind::Power, "Started".into(), "start");
            if down(false) == Some(Change::Recover) {
                tell(
                    inner,
                    &h,
                    DbAlertKind::Down,
                    Change::Recover,
                    "Running again.".into(),
                );
            }
        }
        (HostState::Starting, HostState::Failed | HostState::NoEngine) => log(
            Kind::Crash,
            format!("Didn't start: {}", error.unwrap_or("see its logs")),
            "start_failed",
        ),
        (_, HostState::Stopped) => {
            log(Kind::Power, "Stopped".into(), "stop");
            settle(inner, id, DbAlertKind::Down);
        }
        (_, HostState::DataGone) => log(
            Kind::Crash,
            error.unwrap_or("Its data is gone.").to_string(),
            "data_gone",
        ),
        _ => {}
    }
}

/// Forgets a raised condition without telling (someone stopped the host: it's dealt
/// with).
fn settle(inner: &Inner, id: &str, kind: DbAlertKind) {
    let name = host::docker_name(&inner.paths, id);
    if let Some(c) = CONDITIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .and_then(|all| all.get_mut(&(name, kind)))
    {
        c.settle();
    }
}

/// A backup of `h` ended: a scheduled one that failed is an alert, the next scheduled
/// one that works its recovery. Every backup goes to the host's activity.
pub(crate) fn on_backup(
    inner: &Arc<Inner>,
    h: &DbHost,
    automatic: bool,
    result: Result<(), &Error>,
) {
    match (automatic, result) {
        (true, Err(e)) => {
            let text = format!("A scheduled backup failed: {e}");
            match step(inner, &h.id, DbAlertKind::Backup, |_| true, Duration::ZERO) {
                Some(Change::Raise) => tell(inner, h, DbAlertKind::Backup, Change::Raise, text),
                _ => activity::Event::new(Kind::Backup, text)
                    .event("backup_failed")
                    .actor(None)
                    .record(&inner.paths, &activity_id(&h.id)),
            }
        }
        (true, Ok(())) => {
            if step(inner, &h.id, DbAlertKind::Backup, |_| false, Duration::ZERO)
                == Some(Change::Recover)
            {
                tell(
                    inner,
                    h,
                    DbAlertKind::Backup,
                    Change::Recover,
                    "Scheduled backups work again.".into(),
                );
            }
        }
        (false, Err(e)) => activity::Event::new(Kind::Backup, format!("Backup failed: {e}"))
            .event("backup_failed")
            .record(&inner.paths, &activity_id(&h.id)),
        (false, Ok(())) => {}
    }
}

impl crate::Core {
    /// What happened to a host, newest first: starts, stops, crashes, backups, alerts.
    pub fn db_host_activity(&self, id: &str, limit: usize) -> crate::Result<Vec<activity::Entry>> {
        host::host(&self.inner, id)?;
        Ok(activity::list(&self.inner.paths, &activity_id(id), limit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1024 * 1024 * 1024;

    #[test]
    fn told_once_after_the_hold_and_recovered_once() {
        let mut c = Condition::default();
        let t = Instant::now();
        let hold = Duration::from_secs(180);
        assert_eq!(c.observe(true, t, hold), None);
        assert_eq!(c.observe(true, t + Duration::from_secs(60), hold), None);
        assert_eq!(
            c.observe(true, t + Duration::from_secs(180), hold),
            Some(Change::Raise)
        );
        // Still bad: nothing more.
        for m in 4..30 {
            assert_eq!(c.observe(true, t + Duration::from_secs(m * 60), hold), None);
        }
        assert_eq!(
            c.observe(false, t + Duration::from_secs(1800), hold),
            Some(Change::Recover)
        );
        assert_eq!(c.observe(false, t + Duration::from_secs(1860), hold), None);
    }

    #[test]
    fn a_blip_shorter_than_the_hold_is_not_told() {
        let mut c = Condition::default();
        let t = Instant::now();
        let hold = Duration::from_secs(180);
        assert_eq!(c.observe(true, t, hold), None);
        assert_eq!(c.observe(false, t + Duration::from_secs(60), hold), None);
        // Bad again: the hold starts over.
        assert_eq!(c.observe(true, t + Duration::from_secs(120), hold), None);
        assert_eq!(c.observe(true, t + Duration::from_secs(240), hold), None);
        assert_eq!(
            c.observe(true, t + Duration::from_secs(300), hold),
            Some(Change::Raise)
        );
    }

    #[test]
    fn flapping_is_quiet_for_15_minutes() {
        let mut c = Condition::default();
        let t = Instant::now();
        let at = |m: u64| t + Duration::from_secs(m * 60);
        assert_eq!(c.observe(true, at(0), Duration::ZERO), Some(Change::Raise));
        assert_eq!(
            c.observe(false, at(1), Duration::ZERO),
            Some(Change::Recover)
        );
        // Down again within 15 minutes: not told (nor its recovery).
        assert_eq!(c.observe(true, at(2), Duration::ZERO), None);
        assert_eq!(c.observe(false, at(3), Duration::ZERO), None);
        assert_eq!(c.observe(true, at(10), Duration::ZERO), None);
        // Still bad once the quiet time is over: told then.
        assert_eq!(c.observe(true, at(16), Duration::ZERO), Some(Change::Raise));
    }

    #[test]
    fn settling_forgets_without_a_recovery() {
        let mut c = Condition::default();
        let t = Instant::now();
        assert_eq!(c.observe(true, t, Duration::ZERO), Some(Change::Raise));
        c.settle();
        assert_eq!(c.observe(false, t, Duration::ZERO), None);
    }

    #[test]
    fn disk_thresholds_with_room_to_settle() {
        let disk = |used_pct: u64, total_gib: u64| Disk {
            total: total_gib * GIB,
            free: total_gib * GIB * (100 - used_pct) / 100,
        };
        assert!(!disk_bad(&disk(50, 100), false));
        assert!(!disk_bad(&disk(89, 100), false));
        assert!(disk_bad(&disk(90, 100), false));
        // Raised: still bad at 87%, fine at 84%.
        assert!(disk_bad(&disk(87, 100), true));
        assert!(!disk_bad(&disk(84, 100), true));
        // A small disk: under 1 GB free is nearly full whatever the share.
        assert!(disk_bad(&disk(80, 4), false));
        assert!(!disk_bad(&disk(50, 4), false));
        // Raised: fine again only with 2 GB free.
        assert!(disk_bad(&disk(60, 4), true));
        // Nothing read: nothing said.
        assert!(!disk_bad(&Disk { total: 0, free: 0 }, false));
    }

    #[test]
    fn connection_thresholds() {
        let c = |current: u32, max: u32| Connections { current, max };
        assert!(!connections_bad(&c(89, 100), false));
        assert!(connections_bad(&c(90, 100), false));
        assert!(connections_bad(&c(85, 100), true));
        assert!(!connections_bad(&c(79, 100), true));
        assert!(!connections_bad(&c(5, 0), false));
    }
}

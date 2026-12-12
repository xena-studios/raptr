//! Database imports and exports that run in the background, and host backups: their
//! progress, and a way to cancel them. Kept in memory only; finished ones stay listed for
//! a while so the app can show how they ended. One at a time per database (per host for
//! backups). Each change is told as [`Event::DatabaseJob`] (progress at most twice a
//! second), so the app follows them without asking.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::time::{Duration, Instant};

use crate::protocol::{DatabaseJob, DatabaseJobKind, DatabaseJobState};
use crate::server::Inner;
use crate::{Error, Event, Result};

/// How long a finished job stays listed.
const KEEP_FINISHED: Duration = Duration::from_secs(10 * 60);
/// Progress is told at most this often.
const TELL_EVERY: Duration = Duration::from_millis(500);

struct Entry {
    job: DatabaseJob,
    cancel: Arc<AtomicBool>,
    finished: Option<Instant>,
}

#[derive(Default)]
struct Registry {
    next: u64,
    entries: Vec<Entry>,
}

impl Registry {
    fn prune(&mut self, now: Instant) {
        self.entries.retain(|e| {
            e.finished
                .is_none_or(|at| now.saturating_duration_since(at) < KEEP_FINISHED)
        });
    }
}

static JOBS: LazyLock<Mutex<Registry>> = LazyLock::new(Mutex::default);

fn registry() -> std::sync::MutexGuard<'static, Registry> {
    JOBS.lock().unwrap_or_else(|e| e.into_inner())
}

/// A running job, held by the task doing it.
#[derive(Clone)]
pub(crate) struct Job {
    pub job: u64,
    cancel: Arc<AtomicBool>,
    /// Where its changes are told.
    events: Option<Weak<Inner>>,
    /// When progress was last told.
    told: Arc<Mutex<Option<Instant>>>,
}

impl Job {
    /// Lists a new running job, unless one is running for that database already.
    pub fn start(database: &str, kind: DatabaseJobKind, file: &str) -> Result<Job> {
        let mut r = registry();
        r.prune(Instant::now());
        if r.entries
            .iter()
            .any(|e| e.finished.is_none() && e.job.database == database)
        {
            return Err(Error::InvalidState(format!(
                "{database} is already being imported or exported. Wait for it to finish."
            )));
        }
        r.next += 1;
        let cancel = Arc::new(AtomicBool::new(false));
        let job = r.next;
        r.entries.push(Entry {
            job: DatabaseJob {
                job,
                database: database.to_string(),
                kind,
                file: file.to_string(),
                step: "Starting…".into(),
                done: 0,
                total: None,
                state: DatabaseJobState::Running,
                error: None,
            },
            cancel: cancel.clone(),
            finished: None,
        });
        Ok(Job {
            job,
            cancel,
            events: None,
            told: Arc::default(),
        })
    }

    /// Tells `inner`'s subscribers of its changes from now on (and that it started).
    pub fn told_to(mut self, inner: &Arc<Inner>) -> Job {
        self.events = Some(Arc::downgrade(inner));
        self.tell(true);
        self
    }

    /// Sends what it's doing now; progress (not `always`) at most twice a second.
    fn tell(&self, always: bool) {
        let Some(inner) = self.events.as_ref().and_then(Weak::upgrade) else {
            return;
        };
        {
            let mut told = self.told.lock().unwrap_or_else(|e| e.into_inner());
            if !always && told.is_some_and(|t| t.elapsed() < TELL_EVERY) {
                return;
            }
            *told = Some(Instant::now());
        }
        let job = registry()
            .entries
            .iter()
            .find(|e| e.job.job == self.job)
            .map(|e| e.job.clone());
        if let Some(job) = job {
            inner.emit(Event::DatabaseJob(job));
        }
    }

    /// Whether someone asked it to stop.
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn update(&self, change: impl FnOnce(&mut DatabaseJob)) {
        if let Some(e) = registry()
            .entries
            .iter_mut()
            .find(|e| e.job.job == self.job && e.finished.is_none())
        {
            change(&mut e.job);
        }
        self.tell(false);
    }

    pub fn step(&self, step: &str) {
        self.update(|j| j.step = step.to_string());
        self.tell(true);
    }

    /// Marks it finished: done, failed, or cancelled (when it was asked to stop). `note`
    /// says why it failed or what happened after.
    pub fn finish(&self, state: DatabaseJobState, note: Option<String>) {
        if let Some(e) = registry()
            .entries
            .iter_mut()
            .find(|e| e.job.job == self.job)
        {
            e.job.state = state;
            e.job.error = note;
            e.job.step = match state {
                DatabaseJobState::Done => "Done".into(),
                DatabaseJobState::Cancelled => "Cancelled".into(),
                _ => "Failed".into(),
            };
            e.finished = Some(Instant::now());
        }
        self.tell(true);
    }
}

/// Jobs, newest first: all, or one database's.
pub fn list(database: Option<&str>) -> Vec<DatabaseJob> {
    let mut r = registry();
    r.prune(Instant::now());
    let mut jobs: Vec<DatabaseJob> = r
        .entries
        .iter()
        .filter(|e| database.is_none_or(|d| e.job.database == d))
        .map(|e| e.job.clone())
        .collect();
    jobs.sort_by_key(|j| std::cmp::Reverse(j.job));
    jobs
}

/// Asks a running job to stop. False if there's no such running job.
pub fn cancel(job: u64) -> bool {
    match registry()
        .entries
        .iter()
        .find(|e| e.job.job == job && e.finished.is_none())
    {
        Some(e) => {
            e.cancel.store(true, Ordering::Relaxed);
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_job_per_database_and_cancel() {
        let a = Job::start("test-jobs/a", DatabaseJobKind::Import, "/x.sql").unwrap();
        assert!(Job::start("test-jobs/a", DatabaseJobKind::Export, "/y").is_err());
        let b = Job::start("test-jobs/b", DatabaseJobKind::Export, "/y").unwrap();
        a.update(|j| j.done = 10);
        assert_eq!(list(Some("test-jobs/a"))[0].done, 10);
        assert!(cancel(a.job));
        assert!(a.cancelled() && !b.cancelled());
        a.finish(DatabaseJobState::Cancelled, None);
        assert!(!cancel(a.job));
        let listed = list(Some("test-jobs/a"));
        assert_eq!(listed[0].state, DatabaseJobState::Cancelled);
        // Finished: another may start.
        let again = Job::start("test-jobs/a", DatabaseJobKind::Export, "/z").unwrap();
        assert_eq!(list(Some("test-jobs/a"))[0].job, again.job);
        again.finish(DatabaseJobState::Done, None);
        b.finish(DatabaseJobState::Done, None);
    }
}

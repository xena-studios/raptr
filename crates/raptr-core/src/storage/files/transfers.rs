//! Transfers into (or out of) a server's files that run in the background (downloads
//! from a link, imports over SFTP, exports): their progress, and a way to cancel them. Kept in memory only;
//! finished ones stay listed for a while so the app can show how they ended.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use schemars::JsonSchema;
use serde::Serialize;

/// How long a finished transfer stays listed.
pub const KEEP_FINISHED: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransferKind {
    /// A download from a web address.
    Link,
    /// An import from another computer over SFTP.
    Sftp,
    /// The whole server packed into a `.zip` ("Export server"): `label` is the file's
    /// name, and `path` once done says where it went (or, for a download, what to pass
    /// export_download).
    Export,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TransferState {
    Running,
    Done,
    Failed,
    Cancelled,
}

/// One transfer and how far it's got.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Transfer {
    /// Pass it to transfer_cancel.
    pub job: u64,
    /// The server it copies into.
    pub id: String,
    pub kind: TransferKind,
    /// Where it comes from: the address, or user@host:path.
    pub label: String,
    /// The folder it copies into, relative to the server's folder.
    pub dir: String,
    /// Bytes copied so far.
    pub done: u64,
    /// Bytes in all, when known.
    pub total: Option<u64>,
    /// Files copied so far (SFTP).
    pub files: Option<u64>,
    /// The file being copied now (for links, the name it gets).
    pub current: Option<String>,
    pub state: TransferState,
    /// Why it failed.
    pub error: Option<String>,
    /// The new file's path, relative to the server's folder (links).
    pub path: Option<String>,
    /// Files already there and left alone (SFTP).
    pub skipped: Option<u64>,
}

struct Entry {
    transfer: Transfer,
    cancel: Arc<AtomicBool>,
    finished: Option<Instant>,
}

/// Every transfer this process knows about.
#[derive(Default)]
pub struct Registry {
    next: u64,
    entries: Vec<Entry>,
}

impl Registry {
    /// Adds a running transfer and returns its number and cancel flag.
    pub fn start(
        &mut self,
        id: &str,
        kind: TransferKind,
        label: &str,
        dir: &str,
        now: Instant,
    ) -> (u64, Arc<AtomicBool>) {
        self.prune(now);
        self.next += 1;
        let cancel = Arc::new(AtomicBool::new(false));
        self.entries.push(Entry {
            transfer: Transfer {
                job: self.next,
                id: id.to_string(),
                kind,
                label: label.to_string(),
                dir: dir.to_string(),
                done: 0,
                total: None,
                files: None,
                current: None,
                state: TransferState::Running,
                error: None,
                path: None,
                skipped: None,
            },
            cancel: cancel.clone(),
            finished: None,
        });
        (self.next, cancel)
    }

    /// Changes a running transfer.
    pub fn update(&mut self, job: u64, change: impl FnOnce(&mut Transfer)) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.transfer.job == job)
            && entry.finished.is_none()
        {
            change(&mut entry.transfer);
        }
    }

    /// Marks a transfer finished: done, or failed (cancelled if it was asked to stop).
    pub fn finish(&mut self, job: u64, error: Option<String>, now: Instant) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.transfer.job == job) {
            let t = &mut entry.transfer;
            t.current = None;
            t.state = match error {
                None => TransferState::Done,
                Some(_) if entry.cancel.load(Ordering::Relaxed) => TransferState::Cancelled,
                Some(e) => {
                    t.error = Some(e);
                    TransferState::Failed
                }
            };
            entry.finished = Some(now);
        }
    }

    /// Asks a running transfer to stop. False if there's no such running transfer.
    pub fn cancel(&mut self, id: &str, job: u64) -> bool {
        match self
            .entries
            .iter()
            .find(|e| e.transfer.job == job && e.transfer.id == id)
        {
            Some(entry) if entry.finished.is_none() => {
                entry.cancel.store(true, Ordering::Relaxed);
                true
            }
            _ => false,
        }
    }

    /// A server's transfers, newest first.
    pub fn list(&mut self, id: &str, now: Instant) -> Vec<Transfer> {
        self.prune(now);
        let mut list: Vec<Transfer> = self
            .entries
            .iter()
            .filter(|e| e.transfer.id == id)
            .map(|e| e.transfer.clone())
            .collect();
        list.sort_by_key(|t| std::cmp::Reverse(t.job));
        list
    }

    /// Forgets transfers that finished more than [`KEEP_FINISHED`] ago.
    fn prune(&mut self, now: Instant) {
        self.entries.retain(|e| {
            e.finished
                .is_none_or(|at| now.saturating_duration_since(at) < KEEP_FINISHED)
        });
    }
}

static TRANSFERS: LazyLock<Mutex<Registry>> = LazyLock::new(Mutex::default);

fn registry() -> std::sync::MutexGuard<'static, Registry> {
    TRANSFERS.lock().unwrap_or_else(|e| e.into_inner())
}

/// A running transfer, held by the task doing it.
#[derive(Clone)]
pub struct Job {
    pub job: u64,
    cancel: Arc<AtomicBool>,
}

impl Job {
    /// Lists a new running transfer.
    pub fn start(id: &str, kind: TransferKind, label: &str, dir: &str) -> Job {
        let (job, cancel) = registry().start(id, kind, label, dir, Instant::now());
        Job { job, cancel }
    }

    /// Whether someone asked it to stop.
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// The flag [`Job::cancelled`] reads, for code that takes an `&AtomicBool`.
    pub fn cancel_flag(&self) -> &AtomicBool {
        &self.cancel
    }

    pub fn update(&self, change: impl FnOnce(&mut Transfer)) {
        registry().update(self.job, change);
    }

    pub fn finish(&self, error: Option<String>) {
        registry().finish(self.job, error, Instant::now());
    }
}

/// A server's transfers, newest first.
pub fn list(id: &str) -> Vec<Transfer> {
    registry().list(id, Instant::now())
}

/// Asks a running transfer to stop.
pub fn cancel(id: &str, job: u64) -> bool {
    registry().cancel(id, job)
}

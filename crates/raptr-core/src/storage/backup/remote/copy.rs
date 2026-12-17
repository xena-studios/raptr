//! Copying backups to destinations in the background, and what Raptr remembers about
//! each destination's copy of a server's backups.
//!
//! Each server keeps `remote/<destination>.json` (when it last copied, the last error,
//! the backups there with their headers, space used) and `remote/<destination>.chunks`
//! (the chunks there, so a copy doesn't have to list them all each time; listed again
//! after an error and on a copy asked for by hand).
//!
//! One job at a time per destination and server: a lock held while copying, pruning,
//! collecting and deleting there, so collecting never races an upload.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

use super::destinations::{self, Saved};
use super::sync;
use crate::protocol::{CopyState, CopyStatus};
use crate::server::Inner;
use crate::storage::activity::Kind;
use crate::storage::backup::{BackupInfo, ManifestHeader};
use crate::storage::paths::Paths;
use crate::{Error, Event, Result};

/// How long a destination's list of backups is trusted before it's listed again.
const STALE: Duration = Duration::from_secs(10 * 60);

/// What Raptr knows about one server's backups at one destination.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub(crate) struct Meta {
    #[serde(default)]
    pub last_copied: Option<DateTime<Local>>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub used_bytes: Option<u64>,
    /// Whether the `.chunks` file matches what's there (false after an error).
    #[serde(default)]
    pub chunks_verified: bool,
    /// When the chunks there were last listed. Listed again after a day, so chunks
    /// removed there by hand are noticed and sent again.
    #[serde(default)]
    pub verified_at: Option<DateTime<Local>>,
    /// Backups to copy on the next run (a copy that failed).
    #[serde(default)]
    pub pending: Vec<String>,
    /// The backups there.
    #[serde(default)]
    pub snapshots: BTreeMap<String, ManifestHeader>,
    /// When `snapshots` was last listed.
    #[serde(default)]
    pub listed_at: Option<DateTime<Local>>,
}

fn remote_dir(paths: &Paths, id: &str) -> PathBuf {
    paths.backups(id).join("remote")
}

fn meta_path(paths: &Paths, id: &str, dest: &str) -> PathBuf {
    remote_dir(paths, id).join(format!("{dest}.json"))
}

fn chunks_path(paths: &Paths, id: &str, dest: &str) -> PathBuf {
    remote_dir(paths, id).join(format!("{dest}.chunks"))
}

/// The file a remote-only backup's manifest is kept in while it's browsed.
pub(crate) fn browse_path(paths: &Paths, id: &str, dest: &str, name: &str) -> PathBuf {
    remote_dir(paths, id)
        .join("browse")
        .join(dest)
        .join(format!("{name}.json"))
}

static META_WRITE: Mutex<()> = Mutex::new(());

pub(crate) fn load_meta(paths: &Paths, id: &str, dest: &str) -> Option<Meta> {
    let bytes = std::fs::read(meta_path(paths, id, dest)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Reads, changes and writes a destination's meta for a server.
pub(crate) fn modify_meta(paths: &Paths, id: &str, dest: &str, change: impl FnOnce(&mut Meta)) {
    let _one = META_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut meta = load_meta(paths, id, dest).unwrap_or_default();
    change(&mut meta);
    let path = meta_path(paths, id, dest);
    let saved = std::fs::create_dir_all(remote_dir(paths, id))
        .map_err(Error::io("create folder", remote_dir(paths, id)))
        .and_then(|()| {
            let json = serde_json::to_vec(&meta).map_err(|e| Error::Other(e.to_string()))?;
            crate::storage::store::write_atomic(&path, &json)
        });
    if let Err(e) = saved {
        tracing::warn!("couldn't save what Raptr knows about {dest}: {e}");
    }
}

fn load_chunks(paths: &Paths, id: &str, dest: &str) -> Option<HashMap<String, u64>> {
    let text = std::fs::read_to_string(chunks_path(paths, id, dest)).ok()?;
    Some(
        text.lines()
            .filter_map(|line| {
                let (name, size) = line.split_once(' ')?;
                Some((name.to_string(), size.parse().ok()?))
            })
            .collect(),
    )
}

fn save_chunks(paths: &Paths, id: &str, dest: &str, known: &HashMap<String, u64>) {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(known.len() * 72);
    for (name, size) in known {
        let _ = writeln!(text, "{name} {size}");
    }
    let _ = std::fs::create_dir_all(remote_dir(paths, id));
    if let Err(e) =
        crate::storage::store::write_atomic(&chunks_path(paths, id, dest), text.as_bytes())
    {
        tracing::warn!("couldn't save the list of chunks at {dest}: {e}");
    }
}

/// Forgets everything about a destination for a server (it was removed).
pub(crate) fn forget(paths: &Paths, id: &str, dest: &str) {
    let _ = std::fs::remove_file(meta_path(paths, id, dest));
    let _ = std::fs::remove_file(chunks_path(paths, id, dest));
    let _ = std::fs::remove_dir_all(remote_dir(paths, id).join("browse").join(dest));
}

// Locks and live progress ----------------------------------------------------------------

type JobKey = (PathBuf, String, String);

fn job_key(paths: &Paths, id: &str, dest: &str) -> JobKey {
    (paths.root().to_path_buf(), dest.to_string(), id.to_string())
}

/// The lock for a server's backups at a destination.
pub(crate) fn repo_lock(paths: &Paths, id: &str, dest: &str) -> Arc<tokio::sync::Mutex<()>> {
    static LOCKS: Mutex<Option<HashMap<JobKey, Arc<tokio::sync::Mutex<()>>>>> = Mutex::new(None);
    LOCKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .entry(job_key(paths, id, dest))
        .or_default()
        .clone()
}

#[derive(Clone, Copy)]
struct Live {
    done: u64,
    total: u64,
    last_event: Option<Instant>,
}

static LIVE: Mutex<Option<HashMap<JobKey, Live>>> = Mutex::new(None);
static REFRESHING: Mutex<Option<HashSet<JobKey>>> = Mutex::new(None);

fn live(paths: &Paths, id: &str, dest: &str) -> Option<Live> {
    LIVE.lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .get(&job_key(paths, id, dest))
        .copied()
}

fn set_live(paths: &Paths, id: &str, dest: &str, live: Option<Live>) {
    let mut all = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_with(HashMap::new);
    match live {
        Some(l) => {
            all.insert(job_key(paths, id, dest), l);
        }
        None => {
            all.remove(&job_key(paths, id, dest));
        }
    }
}

/// Records progress; true when it's time to tell the app (at most about once a second).
fn progress(paths: &Paths, id: &str, dest: &str, done: u64, total: u64) -> bool {
    let mut all = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_with(HashMap::new);
    let live = all.entry(job_key(paths, id, dest)).or_insert(Live {
        done,
        total,
        last_event: None,
    });
    live.done = done;
    live.total = total;
    let due = live
        .last_event
        .is_none_or(|t| t.elapsed() >= Duration::from_secs(1));
    if due {
        live.last_event = Some(Instant::now());
    }
    due
}

/// How copying to a destination is going, for the overview.
pub(crate) fn status(inner: &Inner, id: &str, saved: &Saved) -> CopyStatus {
    let paths = &inner.paths;
    let meta = load_meta(paths, id, &saved.id).unwrap_or_default();
    let keep = inner
        .config(id)
        .map(|c| c.backups.keep_at(&saved.id))
        .unwrap_or(crate::storage::backup::retention::DESTINATION_DEFAULT);
    let now = live(paths, id, &saved.id);
    CopyStatus {
        destination: saved.id.clone(),
        name: saved.name.clone(),
        kind: saved.kind,
        state: match (&now, &meta.error) {
            (Some(_), _) => CopyState::Copying,
            (None, Some(_)) => CopyState::Failed,
            (None, None) => CopyState::Idle,
        },
        done: now.map(|l| l.done).unwrap_or(0),
        total: now.map(|l| l.total).unwrap_or(0),
        keep,
        last_copied: meta.last_copied.map(|t| t.to_rfc3339()),
        error: meta.error,
        used_bytes: meta.used_bytes,
    }
}

// Copying ------------------------------------------------------------------------------

/// After a backup: copies it (and any whose copy failed before) to each of the
/// server's destinations, in the background.
pub(crate) fn after_backup(inner: &Arc<Inner>, id: &str, name: &str) {
    let Ok(config) = inner.config(id) else {
        return;
    };
    let saved = destinations::load(&inner.paths);
    for dest in &config.backups.copy_to {
        if !saved.iter().any(|d| &d.id == dest) {
            continue;
        }
        spawn_copy(inner, id, dest, vec![name.to_string()], false);
    }
}

/// Copies backups to a destination in the background. With `verify`, lists what's
/// there first instead of trusting what Raptr remembers.
pub(crate) fn spawn_copy(
    inner: &Arc<Inner>,
    id: &str,
    dest: &str,
    names: Vec<String>,
    verify: bool,
) {
    let (inner2, id, dest) = (inner.clone(), id.to_string(), dest.to_string());
    inner
        .rt
        .spawn(crate::storage::activity::keep_actor(async move {
            copy(&inner2, &id, &dest, names, verify).await
        }));
}

async fn copy(inner: &Arc<Inner>, id: &str, dest: &str, names: Vec<String>, verify: bool) {
    let paths = &inner.paths;
    let lock = repo_lock(paths, id, dest);
    let _lock = lock.lock().await;
    let Ok(saved) = destinations::find(paths, dest) else {
        return;
    };
    set_live(
        paths,
        id,
        dest,
        Some(Live {
            done: 0,
            total: 0,
            last_event: Some(Instant::now()),
        }),
    );
    inner.emit(Event::BackupsChanged { id: id.into() });

    let meta = load_meta(paths, id, dest).unwrap_or_default();
    let mut todo: Vec<String> = meta.pending.clone();
    for name in names {
        if !todo.contains(&name) {
            todo.push(name);
        }
    }
    // Ones deleted here since (pruned) don't need copying any more.
    todo.retain(|name| {
        crate::storage::backup::checked_name(name).is_ok()
            && crate::storage::backup::manifest_path(paths, id, name).is_file()
    });
    let verify = verify
        || !meta.chunks_verified
        || meta
            .verified_at
            .is_none_or(|t| Local::now() - t > chrono::Duration::days(1));
    let mut headers = meta.snapshots.clone();
    let mut known = HashMap::new();
    let result = run(inner, id, &saved, &todo, verify, &mut headers, &mut known).await;

    let now = Local::now();
    match &result {
        Ok(()) => {
            save_chunks(paths, id, dest, &known);
            let used: u64 = known.values().sum();
            modify_meta(paths, id, dest, |m| {
                m.last_copied = Some(now);
                m.error = None;
                m.chunks_verified = true;
                if verify {
                    m.verified_at = Some(now);
                }
                m.pending.clear();
                m.snapshots = headers;
                m.listed_at = Some(now);
                m.used_bytes = Some(used);
            });
            if !todo.is_empty() {
                inner.say(id, format!("Copied to {}", saved.name));
                inner.log(
                    id,
                    crate::storage::activity::Event::new(
                        Kind::Backup,
                        format!("Copied to {}", saved.name),
                    )
                    .event("backup_copied")
                    .subject(saved.name.as_str())
                    .detail(todo.join("\n")),
                );
            }
        }
        Err(e) => {
            let message = e.to_string();
            modify_meta(paths, id, dest, |m| {
                m.error = Some(message.clone());
                m.chunks_verified = false;
                for name in &todo {
                    if !m.pending.contains(name) {
                        m.pending.push(name.clone());
                    }
                }
            });
            inner.say(id, format!("Copying to {} failed: {message}", saved.name));
            inner.log(
                id,
                crate::storage::activity::Event::new(
                    Kind::Backup,
                    format!("Copying to {} failed: {message}", saved.name),
                )
                .event("backup_copy_failed")
                .subject(saved.name.as_str()),
            );
        }
    }
    set_live(paths, id, dest, None);
    inner.emit(Event::BackupsChanged { id: id.into() });
}

async fn run(
    inner: &Arc<Inner>,
    id: &str,
    saved: &Saved,
    todo: &[String],
    verify: bool,
    headers: &mut BTreeMap<String, ManifestHeader>,
    known: &mut HashMap<String, u64>,
) -> Result<()> {
    let paths = &inner.paths;
    let repo = saved.repo(paths, id)?;
    *known = match (verify, load_chunks(paths, id, &saved.id)) {
        (false, Some(cached)) => cached,
        _ => repo.chunks().await?,
    };
    let tell = {
        let (inner, id, dest) = (inner.clone(), id.to_string(), saved.id.clone());
        move |done: u64, total: u64| {
            if progress(&inner.paths, &id, &dest, done, total) {
                inner.emit(Event::BackupsChanged { id: id.clone() });
            }
        }
    };
    for name in todo {
        sync::upload(paths, id, &repo, name, known, &tell).await?;
        // Saved as it goes, so a failure later doesn't forget what's there now.
        save_chunks(paths, id, &saved.id, known);
        if let Ok(manifest) = crate::storage::backup::read_manifest(
            &crate::storage::backup::manifest_path(paths, id, name),
        ) {
            headers.insert(name.clone(), manifest.header());
        }
    }
    let keep = inner.config(id)?.backups.keep_at(&saved.id);
    sync::prune(&repo, &keep, headers, known).await?;
    Ok(())
}

// Listing ------------------------------------------------------------------------------

/// The destinations that may hold this server's backups: the ones it copies to, and
/// any Raptr has seen its backups at.
pub(crate) fn relevant(inner: &Inner, id: &str) -> Vec<Saved> {
    let copy_to = inner
        .config(id)
        .map(|c| c.backups.copy_to)
        .unwrap_or_default();
    destinations::load(&inner.paths)
        .into_iter()
        .filter(|d| copy_to.contains(&d.id) || meta_path(&inner.paths, id, &d.id).is_file())
        .collect()
}

/// The server's backups at each destination, from what Raptr remembers. Lists a
/// destination again in the background when that's older than 10 minutes (waiting a
/// moment for one never listed).
pub(crate) async fn remote_backups(inner: &Arc<Inner>, id: &str) -> Vec<(String, BackupInfo)> {
    let mut found = Vec::new();
    for saved in relevant(inner, id) {
        let meta = load_meta(&inner.paths, id, &saved.id);
        let stale = meta
            .as_ref()
            .and_then(|m| m.listed_at)
            .is_none_or(|t| (Local::now() - t).to_std().unwrap_or_default() > STALE);
        if stale {
            let refresh = spawn_refresh(inner, id, &saved.id);
            if meta.as_ref().and_then(|m| m.listed_at).is_none()
                && let Some(task) = refresh
            {
                let _ = tokio::time::timeout(Duration::from_secs(3), task).await;
            }
        }
        let meta = load_meta(&inner.paths, id, &saved.id).unwrap_or_default();
        for (name, header) in &meta.snapshots {
            found.push((saved.id.clone(), header.info(name)));
        }
    }
    found
}

/// Lists a destination's backups of the server again, unless that's already happening.
fn spawn_refresh(inner: &Arc<Inner>, id: &str, dest: &str) -> Option<tokio::task::JoinHandle<()>> {
    let key = job_key(&inner.paths, id, dest);
    {
        let mut busy = REFRESHING.lock().unwrap_or_else(|e| e.into_inner());
        if !busy.get_or_insert_with(HashSet::new).insert(key.clone()) {
            return None;
        }
    }
    let (inner2, id, dest) = (inner.clone(), id.to_string(), dest.to_string());
    Some(inner.rt.spawn(async move {
        let changed = refresh(&inner2, &id, &dest).await;
        REFRESHING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashSet::new)
            .remove(&key);
        match changed {
            Ok(true) => inner2.emit(Event::BackupsChanged { id }),
            Ok(false) => {}
            Err(e) => tracing::info!("couldn't list the backups at {dest}: {e}"),
        }
    }))
}

/// Lists a destination's backups of the server. True when the list changed.
pub(crate) async fn refresh(inner: &Arc<Inner>, id: &str, dest: &str) -> Result<bool> {
    let paths = &inner.paths;
    let saved = destinations::find(paths, dest)?;
    let repo = saved.repo(paths, id)?;
    let before = load_meta(paths, id, dest).unwrap_or_default().snapshots;
    let mut headers = before.clone();
    let listed = sync::list(&repo, &mut headers).await;
    let now = Local::now();
    match listed {
        Ok(()) => {
            let changed = headers.keys().ne(before.keys());
            modify_meta(paths, id, dest, |m| {
                m.snapshots = headers;
                m.listed_at = Some(now);
            });
            Ok(changed)
        }
        Err(e) => {
            // Don't ask again for a while; keep showing what was there.
            modify_meta(paths, id, dest, |m| m.listed_at = Some(now));
            Err(e)
        }
    }
}

// Deleting ---------------------------------------------------------------------------

/// Deletes a backup at a destination (and the chunks nothing else there uses).
pub(crate) async fn delete_at(inner: &Arc<Inner>, id: &str, dest: &str, name: &str) -> Result<()> {
    let paths = &inner.paths;
    let lock = repo_lock(paths, id, dest);
    let _lock = lock.lock().await;
    let saved = destinations::find(paths, dest)?;
    let repo = saved.repo(paths, id)?;
    let mut known = HashMap::new();
    let result = sync::delete(&repo, name, &mut known).await;
    match &result {
        Ok(()) => {
            save_chunks(paths, id, dest, &known);
            let used: u64 = known.values().sum();
            modify_meta(paths, id, dest, |m| {
                m.snapshots.remove(name);
                m.pending.retain(|p| p != name);
                m.used_bytes = Some(used);
                m.chunks_verified = true;
            });
        }
        Err(_) => modify_meta(paths, id, dest, |m| m.chunks_verified = false),
    }
    result
}

/// Rewrites a backup's manifest at a destination with a new note.
pub(crate) async fn relabel_at(
    inner: &Arc<Inner>,
    id: &str,
    dest: &str,
    name: &str,
    label: Option<String>,
) -> Result<()> {
    let paths = &inner.paths;
    let lock = repo_lock(paths, id, dest);
    let _lock = lock.lock().await;
    let saved = destinations::find(paths, dest)?;
    let repo = saved.repo(paths, id)?;
    let Some(mut manifest) = repo.get_manifest(name).await? else {
        return Ok(());
    };
    manifest.label = label;
    repo.put_manifest(name, &manifest).await?;
    let header = manifest.header();
    modify_meta(paths, id, dest, |m| {
        m.snapshots.insert(name.to_string(), header);
    });
    let _ = std::fs::remove_file(browse_path(paths, id, dest, name));
    Ok(())
}

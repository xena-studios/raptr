//! Backups: incremental, deduplicated snapshots of the server's folder in
//! `<data>/backups/<id>/`.
//!
//! - `chunks/<2 hex>/<blake3>`: pieces of files, each stored once, zstd-compressed.
//!   Files are cut with content-defined chunking (FastCDC), so when part of a large
//!   file changes (a Minecraft region file) only the pieces around the change are new.
//! - `snapshots/<name>.json`: one manifest per backup listing every file and folder
//!   (path, size, modified time, mode, and the file's chunks in order).
//! - `objects/<2 hex>/<sha256>`: whole files, from backups made before chunking
//!   (manifest version 1). Still read, never written.
//! - `remote/`: what Raptr knows about the copies at each destination (see [`remote`]).
//!
//! A new backup only reads files whose size or modified time changed since the last
//! one, and only stores chunks the store doesn't have yet. Deleting a backup removes
//! the chunks and objects no other backup uses.
//!
//! Names are `2026-12-06_21-30-05` (made by hand) or `…-auto` (scheduled). Only
//! automatic ones are pruned, by [`retention`]. Older versions of Raptr made `.zip`
//! backups; those are still listed, browsed and restored. `raptr.toml` and `raptr.pid`
//! are never included, so restoring never changes the server's settings.
//!
//! A server's backup also holds dumps of its linked databases (decision 0010), as
//! files under [`DATABASES_DIR`] in the same manifest, so they're pruned, copied to
//! destinations and deleted with it. The manifest lists them (and any that were skipped,
//! with why). Browsing and restoring files never sees them.

pub(crate) mod api;
mod chunks;
mod create;
pub(crate) mod remote;
mod restore;
pub(crate) mod retention;

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

use crate::storage::paths::Paths;
use crate::{Error, Result};

#[cfg(test)]
pub(crate) use create::zip_folder;
pub(crate) use create::{create, create_labeled, prune, run_backup_labeled, snapshot_folder};
#[cfg(feature = "fuzzing")]
pub(crate) use restore::clean_entry_path;
pub use restore::{BackupEntry, entries};
pub(crate) use restore::{read_database_dump, restore, restore_all};

/// rustls's crypto for TLS that doesn't pick its own (S3 destinations, and anything
/// else on reqwest 0.13 in this process): ring, as the rest of Raptr uses, so no C
/// toolchain is needed. Once per process; later calls do nothing.
pub(crate) fn install_tls_provider() {
    // ring lacks post-quantum key exchange; that's what the deprecation is about.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let _ = provider.install_default();
}

/// Never backed up or restored: the server's own settings and PID file (and Raptr
/// Desktop's names for them, in servers imported from it), the restore marker and the
/// folder a restore is put together in.
pub(crate) const SKIP: &[&str] = &["raptr.toml", "raptr.pid", RESTORING, RESTORE_STAGING];

/// In the server's folder while a restore is put together, before it replaces the
/// files: on the same disk, so it's moved into place rather than copied. One left at
/// launch is from a restore that never got as far as changing anything.
pub(crate) const RESTORE_STAGING: &str = ".raptr-restore-staging";

/// In the server's folder while a whole backup is put back, holding which one ("Dec 6,
/// 9:30 PM"): one left at launch means Raptr closed part way through.
pub(crate) const RESTORING: &str = ".raptr-restoring";

/// What to say about a server whose restore was cut short, if one was.
pub(crate) fn restore_cut_short(paths: &Paths, id: &str) -> Option<String> {
    let when = std::fs::read_to_string(paths.server(id).join(RESTORING)).ok()?;
    let when = when.trim();
    Some(format!(
        "Raptr closed while restoring the backup of {when}, so some files may not be back. \
         Restore it again, or restore \"Before restoring the backup of {when}\", from the \
         Backups tab."
    ))
}

/// Where a server's backup keeps its databases' dumps: `.raptr-databases/<host>/<name>.sql`
/// (plain SQL, so unchanged parts are stored once across backups). Never one of the
/// server's own files: a folder of that name in the server is left out.
pub(crate) const DATABASES_DIR: &str = ".raptr-databases";

/// Whether a manifest path is one of the databases' dumps.
pub(crate) fn is_database_dump(path: &str) -> bool {
    path == DATABASES_DIR
        || path
            .strip_prefix(DATABASES_DIR)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// A linked database in a server's backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupDatabase {
    /// The database's id: `<host>/<name>`.
    pub id: String,
    /// Its name in the engine.
    pub name: String,
    /// How the server knew it ("luckperms").
    pub label: String,
    pub engine: crate::databases::DbEngine,
    /// Its dump in the backup (under [`DATABASES_DIR`]), unless it was skipped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Why it isn't in the backup ("its host didn't start: …").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped: Option<String>,
    /// When the database was made (RFC 3339), to tell it from one made again later
    /// under the same name. Missing in older backups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
}

/// The dumps to put in a server's backup with its files.
#[derive(Debug, Default)]
pub(crate) struct DatabaseDumps {
    /// (path in the backup, file on disk).
    pub files: Vec<(String, PathBuf)>,
    pub databases: Vec<BackupDatabase>,
}

/// Whether `rel` (`a/b/c`, from the server's folder) is one of the game's own files a
/// recipe's `backup_skip` leaves out, or inside one. `*` matches within a name.
pub(crate) fn left_out(rel: &str, skip: &[String]) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    skip.iter().any(|pattern| {
        let want: Vec<&str> = pattern.trim_matches('/').split('/').collect();
        want.len() <= parts.len() && want.iter().zip(&parts).all(|(w, p)| name_matches(w, p))
    })
}

/// Whether some of `skip` lies inside the folder `rel`, so a restore must go into it
/// rather than replace it whole.
pub(super) fn holds_left_out(rel: &str, skip: &[String]) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    skip.iter().any(|pattern| {
        let want: Vec<&str> = pattern.trim_matches('/').split('/').collect();
        want.len() > parts.len() && want.iter().zip(&parts).all(|(w, p)| name_matches(w, p))
    })
}

/// `*` matches any run of characters within one name.
fn name_matches(pattern: &str, name: &str) -> bool {
    let Some((head, rest)) = pattern.split_once('*') else {
        return pattern == name;
    };
    let Some(mut left) = name.strip_prefix(head) else {
        return false;
    };
    let pieces: Vec<&str> = rest.split('*').collect();
    let (last, middle) = pieces
        .split_last()
        .expect("split yields one piece at least");
    for piece in middle {
        match left.find(piece) {
            Some(i) => left = &left[i + piece.len()..],
            None => return false,
        }
    }
    left.len() >= last.len() && left.ends_with(last)
}
/// 1: whole files in `objects/`. 2: chunks in `chunks/`.
const MANIFEST_VERSION: u32 = 2;
const ZSTD_LEVEL: i32 = 3;

/// Writing to a server's store and collecting its garbage never overlap, so a
/// collection can't remove a chunk a backup in progress just stored. One lock per
/// server: a backup of one never holds up another's.
fn store_lock(id: &str) -> Arc<Mutex<()>> {
    static LOCKS: Mutex<Option<HashMap<String, Arc<Mutex<()>>>>> = Mutex::new(None);
    LOCKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .entry(id.to_string())
        .or_default()
        .clone()
}

#[derive(Debug, Clone)]
pub struct BackupInfo {
    /// The backup's id: `2026-12-06_21-30-05`, or a file name ending in `.zip` for
    /// backups made by older versions.
    pub name: String,
    pub created: DateTime<Local>,
    /// The size of everything in the backup.
    pub size: u64,
    /// How much new data it stored (compressed); the rest was already there.
    pub new_bytes: u64,
    pub automatic: bool,
    /// A `.zip` from an older version.
    pub legacy: bool,
    /// Why Raptr made it, when it says: "Before update to build 130".
    pub label: Option<String>,
    /// The server's linked databases in it (and those skipped).
    pub databases: Vec<BackupDatabase>,
    /// Files that disappeared while it was made, so they aren't in it (a log rotated
    /// meanwhile). Only for a backup just made.
    pub vanished: Vec<String>,
}

// Manifests -------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Manifest {
    version: u32,
    created: DateTime<Local>,
    automatic: bool,
    /// Total size of the files.
    size: u64,
    /// Compressed bytes this backup added to the store.
    new_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    databases: Vec<BackupDatabase>,
    entries: Vec<ManifestEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ManifestEntry {
    path: String,
    is_dir: bool,
    #[serde(default)]
    size: u64,
    /// Modified time, nanoseconds since 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mtime: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mode: Option<u32>,
    /// Version 1: the whole file's content, in `objects/`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sha256: Option<String>,
    /// Version 2: the file's chunks in order, in `chunks/` (empty for an empty file).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chunks: Option<Vec<String>>,
}

impl Manifest {
    /// Whether every file is stored as chunks, so the backup can be copied to a
    /// destination.
    fn is_chunked(&self) -> bool {
        self.entries.iter().all(|e| {
            e.is_dir
                || e.chunks
                    .as_ref()
                    .is_some_and(|c| c.iter().all(|h| is_hash(h)))
        })
    }

    /// Every chunk it uses, once each.
    fn chunk_set(&self) -> HashSet<String> {
        self.entries
            .iter()
            .filter_map(|e| e.chunks.as_ref())
            .flatten()
            .cloned()
            .collect()
    }

    fn header(&self) -> ManifestHeader {
        ManifestHeader {
            created: self.created,
            automatic: self.automatic,
            size: self.size,
            new_bytes: self.new_bytes,
            label: self.label.clone(),
            databases: self.databases.clone(),
        }
    }
}

/// Each snapshots folder's manifest tops, by file name, with the size and modified time
/// they were read at (see [`list`]).
type HeaderCache = HashMap<PathBuf, HashMap<String, ((u64, SystemTime), ManifestHeader)>>;
static HEADERS: std::sync::LazyLock<Mutex<HeaderCache>> =
    std::sync::LazyLock::new(Default::default);

/// Just the top of a manifest, for listing without keeping every entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ManifestHeader {
    created: DateTime<Local>,
    automatic: bool,
    size: u64,
    new_bytes: u64,
    #[serde(default)]
    label: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    databases: Vec<BackupDatabase>,
}

impl ManifestHeader {
    fn info(&self, name: &str) -> BackupInfo {
        BackupInfo {
            name: name.to_string(),
            created: self.created,
            size: self.size,
            new_bytes: self.new_bytes,
            automatic: self.automatic,
            legacy: false,
            label: self.label.clone(),
            databases: self.databases.clone(),
            vanished: Vec::new(),
        }
    }
}

fn snapshots_dir(paths: &Paths, id: &str) -> PathBuf {
    paths.backups(id).join("snapshots")
}

fn objects_dir(paths: &Paths, id: &str) -> PathBuf {
    paths.backups(id).join("objects")
}

fn chunks_dir(paths: &Paths, id: &str) -> PathBuf {
    paths.backups(id).join("chunks")
}

fn manifest_path(paths: &Paths, id: &str, name: &str) -> PathBuf {
    snapshots_dir(paths, id).join(format!("{name}.json"))
}

/// A SHA-256 or BLAKE3 hash in lowercase hex.
fn is_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `<dir>/<first 2 hex>/<hash>`, for objects and chunks alike.
fn object_path(dir: &Path, hash: &str) -> PathBuf {
    dir.join(&hash[..2]).join(hash)
}

fn read_manifest(path: &Path) -> Result<Manifest> {
    let file = File::open(path).map_err(Error::io("open", path))?;
    let manifest: Manifest = serde_json::from_reader(std::io::BufReader::new(file))
        .map_err(|e| Error::Other(format!("the backup is damaged: {e}")))?;
    check_version(manifest.version)?;
    Ok(manifest)
}

/// Refuses a manifest from a newer version of Raptr: this one can't know what it holds,
/// so reading it (to restore, or to see which chunks are still used) could go wrong.
fn check_version(version: u32) -> Result<()> {
    if version > MANIFEST_VERSION {
        return Err(Error::InvalidState(newer_version()));
    }
    Ok(())
}

pub(crate) fn newer_version() -> String {
    "This backup was made by a newer version of Raptr. Update Raptr to use it.".into()
}

/// Writes a manifest through a temporary file, so it appears complete or not at all.
fn write_manifest(path: &Path, manifest: &impl Serialize) -> Result<()> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let part = path.with_file_name(format!(".{name}.part"));
    {
        let file = File::create(&part).map_err(Error::io("create", &part))?;
        let mut writer = std::io::BufWriter::new(file);
        serde_json::to_writer(&mut writer, manifest)
            .map_err(|e| Error::Other(format!("couldn't write the backup: {e}")))?;
        writer
            .into_inner()
            .map_err(|e| Error::io("write", &part)(e.into_error()))?
            .sync_all()
            .map_err(Error::io("write", &part))?;
    }
    std::fs::rename(&part, path).map_err(Error::io("move", path))
}

fn mtime_nanos(meta: &std::fs::Metadata) -> Option<i64> {
    let since = meta
        .modified()
        .ok()?
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()?;
    i64::try_from(since.as_nanos()).ok()
}

#[cfg(unix)]
fn mode_of(meta: &std::fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    Some(meta.permissions().mode() & 0o7777)
}

#[cfg(not(unix))]
fn mode_of(_: &std::fs::Metadata) -> Option<u32> {
    None
}

// Listing ---------------------------------------------------------------------------

pub fn list(paths: &Paths, id: &str) -> Vec<BackupInfo> {
    let mut list = Vec::new();
    // Old `.zip` backups.
    if let Ok(entries) = std::fs::read_dir(paths.backups(id)) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".zip") {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let created: DateTime<Local> = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH).into();
            list.push(BackupInfo {
                automatic: name.ends_with("-auto.zip"),
                name,
                created,
                size: meta.len(),
                new_bytes: meta.len(),
                legacy: true,
                label: None,
                databases: Vec::new(),
                vanished: Vec::new(),
            });
        }
    }
    let dir = snapshots_dir(paths, id);
    if let Ok(entries) = std::fs::read_dir(&dir) {
        // Reading a manifest means parsing all of it (every file's chunks), so each
        // one's top is remembered until the file changes.
        let mut cache = HEADERS.lock().unwrap_or_else(|e| e.into_inner());
        let known = cache.remove(&dir).unwrap_or_default();
        let mut seen = HashMap::new();
        for entry in entries.flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            let Some(name) = file.strip_suffix(".json") else {
                continue;
            };
            if checked_name(name).is_err() {
                continue;
            }
            let stamp = entry
                .metadata()
                .ok()
                .map(|m| (m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
            let header = match (stamp, known.get(&file)) {
                (Some(stamp), Some((was, header))) if *was == stamp => Some(header.clone()),
                _ => File::open(entry.path())
                    .ok()
                    .and_then(|f| serde_json::from_reader(std::io::BufReader::new(f)).ok()),
            };
            let Some(header) = header else {
                tracing::warn!("skipping an unreadable backup manifest: {file}");
                continue;
            };
            list.push(header.info(name));
            if let Some(stamp) = stamp {
                seen.insert(file, (stamp, header));
            }
        }
        cache.insert(dir, seen);
    }
    list.sort_by_key(|b| std::cmp::Reverse(b.created));
    list
}

/// How much space all of the server's backups take on disk.
pub fn disk_usage(paths: &Paths, id: &str) -> u64 {
    crate::storage::files::size_of(&paths.backups(id))
}

fn checked_name(name: &str) -> Result<&str> {
    let legacy = name.ends_with(".zip") && !name.contains(['/', '\\']);
    let snapshot = !name.is_empty()
        && name.len() <= 100
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if (legacy || snapshot) && !name.starts_with('.') {
        Ok(name)
    } else {
        Err(Error::InvalidState(
            "That isn't one of this server's backups.".into(),
        ))
    }
}

fn is_legacy(name: &str) -> bool {
    name.ends_with(".zip")
}

pub fn delete(paths: &Paths, id: &str, name: &str) -> Result<()> {
    let name = checked_name(name)?;
    if is_legacy(name) {
        let path = paths.backups(id).join(name);
        return std::fs::remove_file(&path).map_err(Error::io("delete", &path));
    }
    let path = manifest_path(paths, id, name);
    std::fs::remove_file(&path).map_err(Error::io("delete", &path))?;
    collect_garbage(paths, id)?;
    Ok(())
}

/// Gives a backup a label ("Before update to build 130"), shown next to its date. An
/// empty label removes it.
pub(crate) fn set_label(paths: &Paths, id: &str, name: &str, label: &str) -> Result<()> {
    let name = checked_name(name)?;
    if is_legacy(name) {
        return Err(Error::InvalidState(
            "Backups from older versions of Raptr can't have a note.".into(),
        ));
    }
    let path = manifest_path(paths, id, name);
    // As plain JSON, so whatever this version doesn't know about is kept as it is.
    let file = File::open(&path).map_err(Error::io("open", &path))?;
    let mut manifest: serde_json::Map<String, serde_json::Value> =
        serde_json::from_reader(std::io::BufReader::new(file))
            .map_err(|e| Error::Other(format!("the backup is damaged: {e}")))?;
    let version = manifest
        .get("version")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| Error::Other("the backup is damaged: it has no version".into()))?;
    check_version(u32::try_from(version).unwrap_or(u32::MAX))?;
    let label = label.trim();
    if label.is_empty() {
        manifest.remove("label");
    } else {
        manifest.insert(
            "label".into(),
            serde_json::Value::String(label.chars().take(200).collect()),
        );
    }
    write_manifest(&path, &manifest)
}

/// Removes chunks and objects no snapshot uses. Returns how many bytes it freed. Does
/// nothing if a manifest can't be read, so a damaged one never costs other backups data.
pub(crate) fn collect_garbage(paths: &Paths, id: &str) -> Result<u64> {
    let lock = store_lock(id);
    let _lock = lock.lock().unwrap_or_else(|e| e.into_inner());
    let mut objects_used: HashSet<String> = HashSet::new();
    let mut chunks_used: HashSet<String> = HashSet::new();
    if let Ok(entries) = std::fs::read_dir(snapshots_dir(paths, id)) {
        for entry in entries.flatten() {
            let path = entry.path();
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            if hidden || path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let manifest = read_manifest(&path)?;
            for e in manifest.entries {
                objects_used.extend(e.sha256);
                chunks_used.extend(e.chunks.into_iter().flatten());
            }
        }
    }
    Ok(sweep(&objects_dir(paths, id), &objects_used) + sweep(&chunks_dir(paths, id), &chunks_used))
}

/// Deletes the files in `<dir>/<shard>/` that aren't in `used` (leftovers from an
/// interrupted backup too). Call it holding the store lock.
fn sweep(dir: &Path, used: &HashSet<String>) -> u64 {
    let mut freed = 0;
    let Ok(shards) = std::fs::read_dir(dir) else {
        return 0;
    };
    for shard in shards.flatten() {
        let Ok(files) = std::fs::read_dir(shard.path()) else {
            continue;
        };
        for file in files.flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            if used.contains(&name) {
                continue;
            }
            let size = file.metadata().map(|m| m.len()).unwrap_or(0);
            if std::fs::remove_file(file.path()).is_ok() {
                freed += size;
            }
        }
        let _ = std::fs::remove_dir(shard.path()); // only when empty
    }
    freed
}

// Reading a backup ------------------------------------------------------------------

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests;

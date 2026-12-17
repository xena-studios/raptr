//! Reading a backup: browsing its files and restoring all of it or a few paths.

use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::server::Inner;
use crate::storage::paths::Paths;
use crate::{Error, Event, Result};

use super::create::run_backup_labeled;
use super::{
    Manifest, RESTORE_STAGING, SKIP, checked_name, chunks, chunks_dir, disk_usage, is_hash,
    is_legacy, list, manifest_path, object_path, objects_dir, read_manifest,
};

/// One file or folder inside a backup, for browsing it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupEntry {
    /// Relative to the server folder, with `/` separators.
    pub path: String,
    pub is_dir: bool,
    /// Uncompressed size (0 for folders).
    pub size: u64,
    /// Modified time, nanoseconds since 1970 (snapshots only).
    pub mtime: Option<i64>,
}

impl BackupEntry {
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

/// A zip entry's or manifest's path as a clean relative path ("world/level.dat"), or
/// `None` when it is absolute, climbs out, or is otherwise unsafe.
pub(crate) fn clean_entry_path(enclosed: &Path) -> Option<String> {
    use std::path::Component;
    let mut parts: Vec<String> = Vec::new();
    for component in enclosed.components() {
        match component {
            Component::Normal(part) => {
                let part = part.to_str()?;
                if part.contains(['/', '\\', '\0']) {
                    return None;
                }
                parts.push(part.to_string());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Whether a backup path is one Raptr never restores (the server's own settings), or
/// inside one.
fn is_skipped(path: &str) -> bool {
    SKIP.contains(&path.split('/').next().unwrap_or(path))
}

/// Something in a backup that can be put back.
struct Item {
    /// Index in the zip or the manifest.
    key: usize,
    path: String,
    is_dir: bool,
    size: u64,
    /// Unix permissions; only restored on Unix.
    #[cfg_attr(not(unix), allow(dead_code))]
    mode: Option<u32>,
    mtime: Option<i64>,
}

/// A backup opened for reading: an old zip or a snapshot.
enum Source {
    Zip(zip::ZipArchive<std::io::BufReader<File>>),
    Snapshot {
        manifest: Manifest,
        objects: PathBuf,
        chunks: PathBuf,
    },
}

impl Source {
    fn open(paths: &Paths, id: &str, name: &str) -> Result<Self> {
        let name = checked_name(name)?;
        let gone = || Error::InvalidState("That backup doesn't exist any more.".into());
        if is_legacy(name) {
            let archive = paths.backups(id).join(name);
            let file = File::open(&archive).map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => gone(),
                _ => Error::io("open", &archive)(e),
            })?;
            let zip = zip::ZipArchive::new(std::io::BufReader::new(file))
                .map_err(|e| Error::Other(format!("the backup is damaged: {e}")))?;
            Ok(Source::Zip(zip))
        } else {
            let path = manifest_path(paths, id, name);
            if !path.is_file() {
                return Err(gone());
            }
            Ok(Self::of(paths, id, read_manifest(&path)?))
        }
    }

    /// A snapshot from its manifest, with its content in the server's store.
    fn of(paths: &Paths, id: &str, manifest: Manifest) -> Self {
        Source::Snapshot {
            manifest,
            objects: objects_dir(paths, id),
            chunks: chunks_dir(paths, id),
        }
    }

    /// Everything safe to put back; unsafe names and links are left out.
    fn items(&mut self) -> Vec<Item> {
        let mut items = Vec::new();
        match self {
            Source::Zip(zip) => {
                for key in 0..zip.len() {
                    let Ok(entry) = zip.by_index_raw(key) else {
                        continue;
                    };
                    if entry.is_symlink() {
                        continue;
                    }
                    let Some(path) = entry.enclosed_name().as_deref().and_then(clean_entry_path)
                    else {
                        continue;
                    };
                    let is_dir = entry.is_dir();
                    items.push(Item {
                        key,
                        path,
                        is_dir,
                        size: if is_dir { 0 } else { entry.size() },
                        mode: entry.unix_mode().map(|m| m & 0o777),
                        mtime: None,
                    });
                }
            }
            Source::Snapshot { manifest, .. } => {
                for (key, entry) in manifest.entries.iter().enumerate() {
                    let Some(path) = clean_entry_path(Path::new(&entry.path)) else {
                        continue;
                    };
                    let stored = match &entry.chunks {
                        Some(names) => names.iter().all(|n| is_hash(n)),
                        None => entry.sha256.as_deref().is_some_and(is_hash),
                    };
                    if !entry.is_dir && !stored {
                        continue;
                    }
                    items.push(Item {
                        key,
                        path,
                        is_dir: entry.is_dir,
                        size: entry.size,
                        mode: entry.mode.map(|m| m & 0o777),
                        mtime: entry.mtime,
                    });
                }
            }
        }
        items.retain(|i| !is_skipped(&i.path) && !super::is_database_dump(&i.path));
        items
    }

    /// A database's dump in a snapshot, by its path in the backup.
    fn database_item(&self, path: &str) -> Option<Item> {
        let Source::Snapshot { manifest, .. } = self else {
            return None;
        };
        let (key, entry) = manifest
            .entries
            .iter()
            .enumerate()
            .find(|(_, e)| !e.is_dir && e.path == path && super::is_database_dump(&e.path))?;
        entry
            .chunks
            .as_ref()?
            .iter()
            .all(|n| is_hash(n))
            .then(|| Item {
                key,
                path: entry.path.clone(),
                is_dir: false,
                size: entry.size,
                mode: None,
                mtime: None,
            })
    }

    /// Checks every piece the items' files are stored in is still there, so a restore
    /// can refuse before it deletes anything. A zip is checked as it's read.
    fn check_complete(&self, items: &[Item]) -> Result<()> {
        let Source::Snapshot {
            manifest,
            objects,
            chunks,
        } = self
        else {
            return Ok(());
        };
        for item in items.iter().filter(|i| !i.is_dir) {
            let entry = &manifest.entries[item.key];
            let present = match &entry.chunks {
                Some(names) => names.iter().all(|n| object_path(chunks, n).is_file()),
                None => entry
                    .sha256
                    .as_deref()
                    .is_some_and(|h| object_path(objects, h).is_file()),
            };
            if !present {
                return Err(Error::Other(format!(
                    "the backup is damaged: part of {} is missing",
                    item.path
                )));
            }
        }
        Ok(())
    }

    /// Writes a file item's content to `out`.
    fn copy(&mut self, item: &Item, out: &mut impl Write) -> Result<()> {
        let damaged =
            |e: &dyn std::fmt::Display| Error::Other(format!("the backup is damaged: {e}"));
        match self {
            Source::Zip(zip) => {
                let mut entry = zip.by_index(item.key).map_err(|e| damaged(&e))?;
                std::io::copy(&mut entry, out).map_err(|e| damaged(&e))?;
            }
            Source::Snapshot {
                manifest, chunks, ..
            } if manifest.entries[item.key].chunks.is_some() => {
                let mut copied = 0u64;
                for name in manifest.entries[item.key].chunks.iter().flatten() {
                    let data = chunks::unpack(name, &chunks::read(chunks, name)?)?;
                    out.write_all(&data)
                        .map_err(|e| Error::Other(format!("couldn't write {}: {e}", item.path)))?;
                    copied += data.len() as u64;
                }
                if copied != item.size {
                    return Err(damaged(&format!("{} has the wrong size", item.path)));
                }
            }
            Source::Snapshot {
                manifest, objects, ..
            } => {
                let hash = manifest.entries[item.key]
                    .sha256
                    .as_deref()
                    .filter(|h| is_hash(h))
                    .ok_or_else(|| damaged(&"a file has no content"))?;
                let path = object_path(objects, hash);
                let file = File::open(&path)
                    .map_err(|_| damaged(&format!("the content of {} is missing", item.path)))?;
                let mut decoder = zstd::stream::Decoder::new(file).map_err(|e| damaged(&e))?;
                let copied = std::io::copy(&mut decoder, out).map_err(|e| damaged(&e))?;
                if copied != item.size {
                    return Err(damaged(&format!("{} has the wrong size", item.path)));
                }
            }
        }
        Ok(())
    }
}

/// Everything in a backup, without unpacking it (a zip's central directory or a
/// snapshot's manifest). Folders implied by their files are listed too. Sorted by path.
pub fn entries(paths: &Paths, id: &str, name: &str) -> Result<Vec<BackupEntry>> {
    Ok(entries_of(Source::open(paths, id, name)?))
}

/// [`entries`] of a manifest read from somewhere else (a destination).
pub(super) fn manifest_entries(paths: &Paths, id: &str, manifest: Manifest) -> Vec<BackupEntry> {
    entries_of(Source::of(paths, id, manifest))
}

fn entries_of(mut source: Source) -> Vec<BackupEntry> {
    let mut found: BTreeMap<String, BackupEntry> = BTreeMap::new();
    for item in source.items() {
        // Every folder above it, even when the backup has no entry of its own for it.
        let mut parent = item.path.as_str();
        while let Some((up, _)) = parent.rsplit_once('/') {
            found.entry(up.to_string()).or_insert_with(|| BackupEntry {
                path: up.to_string(),
                is_dir: true,
                size: 0,
                mtime: None,
            });
            parent = up;
        }
        found.insert(
            item.path.clone(),
            BackupEntry {
                path: item.path,
                is_dir: item.is_dir,
                size: item.size,
                mtime: item.mtime,
            },
        );
    }
    found.into_values().collect()
}

/// "Dec 6, 9:30 PM", for the activity log.
fn backup_when(paths: &Paths, id: &str, name: &str) -> String {
    list(paths, id)
        .into_iter()
        .find(|b| b.name == name)
        .map(|b| b.created.format("%b %-d, %-I:%M %p").to_string())
        .unwrap_or_else(|| name.trim_end_matches(".zip").to_string())
}

fn is_under(path: &str, folder: &str) -> bool {
    path == folder
        || path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Writes items from a backup into `root`, never outside it (links in the way are
/// checked). Existing files at those paths are replaced.
fn write_items(source: &mut Source, items: &[Item], root: &Path) -> Result<()> {
    let real_root = root.canonicalize().map_err(Error::io("open", root))?;
    for item in items {
        let target = root.join(&item.path);
        let folder = if item.is_dir {
            target.clone()
        } else {
            target
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| root.to_path_buf())
        };
        crate::storage::files::ensure_inside(&real_root, &folder)?;
        std::fs::create_dir_all(&folder).map_err(Error::io("create folder", &folder))?;
        // Check again now it exists: a link in the way could point anywhere.
        crate::storage::files::ensure_inside(&real_root, &folder)?;
        if item.is_dir {
            continue;
        }
        if let Ok(meta) = std::fs::symlink_metadata(&target) {
            if meta.is_dir() {
                return Err(Error::InvalidState(format!(
                    "{} is a folder now. Move it out of the way first.",
                    item.path
                )));
            }
            std::fs::remove_file(&target).map_err(Error::io("replace", &target))?;
        }
        let file = File::create(&target).map_err(Error::io("create", &target))?;
        let mut out = std::io::BufWriter::new(file);
        source.copy(item, &mut out)?;
        let file = out
            .into_inner()
            .map_err(|e| Error::io("write", &target)(e.into_error()))?;
        // The same modified time means the next backup won't need to read it again.
        if let Some(nanos) = item.mtime.and_then(|n| u64::try_from(n).ok()) {
            let _ = file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_nanos(nanos));
        }
        #[cfg(unix)]
        if let Some(mode) = item.mode.filter(|m| *m != 0) {
            use std::os::unix::fs::PermissionsExt;
            let _ = file.set_permissions(std::fs::Permissions::from_mode(mode | 0o200));
        }
        // On disk before anything it replaces is removed.
        file.sync_all().map_err(Error::io("write", &target))?;
    }
    Ok(())
}

/// Makes a folder's entries (names added, removed or renamed) last through a power cut.
/// Windows has no such call for folders; there it does nothing.
fn sync_dir(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(Error::io("write", dir))?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

/// [`sync_dir`] for `dir` and every folder in it.
fn sync_dirs(dir: &Path) -> Result<()> {
    for entry in walkdir::WalkDir::new(dir).contents_first(true) {
        let entry =
            entry.map_err(|e| Error::Other(format!("couldn't read {}: {e}", dir.display())))?;
        if entry.file_type().is_dir() {
            sync_dir(entry.path())?;
        }
    }
    Ok(())
}

/// A restore put together in [`RESTORE_STAGING`] in the folder it's for, every piece of
/// it read back and checked, and on disk: nothing in the folder has changed yet. Removed
/// when dropped.
struct Staged {
    dir: PathBuf,
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Writes `items` from the backup into the staging folder in `folder`. Every chunk is
/// decompressed and checked against its hash on the way, and every file and folder is
/// synced, so a damaged backup or a full disk fails here, before anything is removed.
fn stage(source: &mut Source, items: &[Item], folder: &Path) -> Result<Staged> {
    let dir = folder.join(RESTORE_STAGING);
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(Error::io("delete", &dir)(e)),
    }
    std::fs::create_dir(&dir).map_err(Error::io("create folder", &dir))?;
    let staged = Staged { dir };
    write_items(source, items, &staged.dir)?;
    sync_dirs(&staged.dir)?;
    Ok(staged)
}

impl Staged {
    /// Moves everything staged into `folder` (renames on the same disk). A folder
    /// already there (one holding what restores leave alone) is gone into; anything else
    /// there is replaced. Then syncs every folder it changed.
    fn move_into(self, folder: &Path) -> Result<()> {
        let real_root = folder.canonicalize().map_err(Error::io("open", folder))?;
        move_tree(&self.dir, folder, &real_root)?;
        sync_dir(folder)
    }
}

fn move_tree(from: &Path, to: &Path, real_root: &Path) -> Result<()> {
    for entry in std::fs::read_dir(from)
        .map_err(Error::io("read", from))?
        .flatten()
    {
        let source = entry.path();
        let target = to.join(entry.file_name());
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        // Following links: one to a folder is gone into, if it stays in the folder.
        match std::fs::metadata(&target) {
            Ok(meta) if meta.is_dir() && is_dir => {
                crate::storage::files::ensure_inside(real_root, &target)?;
                move_tree(&source, &target, real_root)?;
                sync_dir(&target)?;
                continue;
            }
            Ok(meta) if meta.is_dir() => {
                // A folder of the game's own (left out of backups) where the backup has
                // a file: the folder stays, as everything restores leave alone does.
                tracing::warn!(
                    "kept {} rather than restore a file over it",
                    target.display()
                );
                continue;
            }
            Ok(_) => std::fs::remove_file(&target).map_err(Error::io("replace", &target))?,
            // Nothing there, or a link to nothing (replaced).
            Err(_) => {
                if std::fs::symlink_metadata(&target).is_ok() {
                    std::fs::remove_file(&target).map_err(Error::io("replace", &target))?;
                }
            }
        }
        std::fs::rename(&source, &target).map_err(Error::io("move", &target))?;
    }
    Ok(())
}

/// Reads every chunk a backup's files are stored in (except `known`, checked already),
/// decompressing it and checking its hash. Returns the chunks it checked.
pub(super) fn verify(
    paths: &Paths,
    id: &str,
    name: &str,
    known: &HashSet<String>,
) -> Result<HashSet<String>> {
    let manifest = read_manifest(&manifest_path(paths, id, checked_name(name)?))?;
    let dir = chunks_dir(paths, id);
    let mut checked = HashSet::new();
    for hash in manifest.chunk_set() {
        if known.contains(&hash) || !is_hash(&hash) {
            continue;
        }
        chunks::unpack(&hash, &chunks::read(&dir, &hash)?)?;
        checked.insert(hash);
    }
    Ok(checked)
}

/// The chunks a snapshot's items are stored in (none for a zip).
fn chunks_of(source: &Source, items: &[Item]) -> HashSet<String> {
    let Source::Snapshot { manifest, .. } = source else {
        return HashSet::new();
    };
    items
        .iter()
        .filter_map(|i| manifest.entries[i.key].chunks.as_ref())
        .flatten()
        .cloned()
        .collect()
}

/// Puts chosen files and folders back from a backup. Each chosen path is a file or a
/// folder (everything under it comes back). Whatever is at that path now goes to the
/// trash first, so this can be undone. Returns how many chosen items came back.
pub(crate) fn restore_paths(
    paths: &Paths,
    id: &str,
    name: &str,
    chosen: &[String],
) -> Result<usize> {
    // Clean the choices, and drop ones inside another chosen folder.
    let mut wanted: Vec<String> = Vec::new();
    for path in chosen {
        let clean = clean_entry_path(Path::new(path.trim_matches('/')))
            .ok_or_else(|| Error::InvalidState(format!("{path} isn't a path in this backup.")))?;
        if is_skipped(&clean) {
            return Err(Error::InvalidState(format!(
                "{clean} isn't part of backups."
            )));
        }
        wanted.push(clean);
    }
    wanted.sort();
    wanted.dedup();
    let wanted: Vec<String> = wanted
        .iter()
        .filter(|p| !wanted.iter().any(|other| *p != other && is_under(p, other)))
        .cloned()
        .collect();
    if wanted.is_empty() {
        return Err(Error::InvalidState("Choose something to restore.".into()));
    }

    let mut source = Source::open(paths, id, name)?;
    let picked: Vec<Item> = source
        .items()
        .into_iter()
        .filter(|item| wanted.iter().any(|w| is_under(&item.path, w)))
        .collect();
    if let Some(missing) = wanted
        .iter()
        .find(|w| !picked.iter().any(|item| is_under(&item.path, w)))
    {
        return Err(Error::InvalidState(format!(
            "{missing} isn't in this backup."
        )));
    }
    source.check_complete(&picked)?;
    // Put together and checked first, so a damaged backup changes nothing.
    let folder = paths.server(id);
    let staged = stage(&mut source, &picked, &folder)?;

    // What's there now goes to the trash (one entry each, so each can be put back).
    for w in &wanted {
        let current = crate::storage::files::resolve(paths, id, w)?;
        if std::fs::symlink_metadata(&current).is_ok() {
            crate::storage::trash::delete(paths, id, std::slice::from_ref(w))?;
        }
    }
    staged.move_into(&folder)?;
    Ok(wanted.len())
}

/// Replaces everything in `folder` with a backup, except the server's own settings and
/// the game's own files backups leave out (`skip`, from its recipe), which stay as they
/// are.
///
/// The backup is put together beside the files first, every piece checked, and only then
/// swapped in: a damaged backup (or a full disk) leaves the files as they were.
pub(crate) fn restore_all(
    paths: &Paths,
    id: &str,
    name: &str,
    folder: &Path,
    skip: &[String],
) -> Result<()> {
    restore_all_checked(paths, id, name, folder, skip, |_| Ok(()))
}

/// [`restore_all`], calling `before_swap` with the chunks already checked once the backup
/// is staged, just before the folder is cleared: an error from it changes nothing.
pub(super) fn restore_all_checked(
    paths: &Paths,
    id: &str,
    name: &str,
    folder: &Path,
    skip: &[String],
    before_swap: impl FnOnce(&HashSet<String>) -> Result<()>,
) -> Result<()> {
    let mut source = Source::open(paths, id, name)?;
    let mut items = source.items();
    // What the game's own files leave out stays as it is, even in a backup made before.
    items.retain(|i| !super::left_out(&i.path, skip));
    source.check_complete(&items)?;
    let staged = stage(&mut source, &items, folder)?;
    before_swap(&chunks_of(&source, &items))?;
    clear(folder, "", skip)?;
    staged.move_into(folder)
}

/// Writes the dump of `database` (its id) in one of a server's backups to `out`. An
/// error says when the backup doesn't hold it.
pub(crate) fn read_database_dump(
    paths: &Paths,
    id: &str,
    name: &str,
    database: &str,
    out: &mut impl Write,
) -> Result<()> {
    let mut source = Source::open(paths, id, name)?;
    let not_in = || Error::InvalidState(format!("The backup {name} doesn't hold {database}."));
    let file = match &source {
        Source::Snapshot { manifest, .. } => manifest
            .databases
            .iter()
            .find(|d| d.id == database)
            .and_then(|d| d.file.clone())
            .ok_or_else(not_in)?,
        Source::Zip(_) => return Err(not_in()),
    };
    let item = source.database_item(&file).ok_or_else(not_in)?;
    source.check_complete(std::slice::from_ref(&item))?;
    source.copy(&item, out)
}

/// Removes what's in `dir` (`rel` from the server's folder), keeping the server's own
/// settings and what `skip` leaves out; folders holding some of that are gone into.
fn clear(dir: &Path, rel: &str, skip: &[String]) -> Result<()> {
    for entry in std::fs::read_dir(dir)
        .map_err(Error::io("read", dir))?
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        if rel.is_empty() && SKIP.contains(&name.as_str()) {
            continue;
        }
        let here = if rel.is_empty() {
            name
        } else {
            format!("{rel}/{name}")
        };
        if super::left_out(&here, skip) {
            continue;
        }
        let path = entry.path();
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        if is_dir && super::holds_left_out(&here, skip) {
            clear(&path, &here, skip)?;
            continue;
        }
        let removed = if is_dir {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        removed.map_err(Error::io("delete", &path))?;
    }
    Ok(())
}

/// The databases of a server's backup to put back: `wanted` (ids), or all it holds when
/// `None`. Only a database still linked to `server`, and the same one (not deleted and
/// made again under its name since): one that isn't is left out when all are put back,
/// with why (the second list), and refused when asked for.
pub(crate) fn pick_databases(
    state: &crate::databases::store::DbState,
    server: &str,
    held: Vec<super::BackupDatabase>,
    wanted: Option<&[String]>,
) -> Result<(Vec<super::BackupDatabase>, Vec<String>)> {
    let held: Vec<super::BackupDatabase> = held.into_iter().filter(|d| d.file.is_some()).collect();
    if let Some(want) = wanted
        && let Some(missing) = want.iter().find(|w| !held.iter().any(|d| &d.id == *w))
    {
        return Err(Error::InvalidState(format!(
            "The backup doesn't hold the database {missing}."
        )));
    }
    let mut chosen = Vec::new();
    let mut left = Vec::new();
    for d in held {
        if wanted.is_some_and(|w| !w.contains(&d.id)) {
            continue;
        }
        let why = match state.database(&d.id) {
            None => Some(format!(
                "The database {} isn't in Raptr any more, so it can't be put back.",
                d.name
            )),
            Some(now) if d.created.as_ref().is_some_and(|c| *c != now.created) => Some(format!(
                "The database {} was deleted and made again since this backup: it's another \
                 database now, so it's left as it is.",
                d.name
            )),
            Some(_) if !state.servers_of(&d.id).iter().any(|l| l.server == server) => {
                Some(format!(
                    "The database {} isn't linked to this server any more, so it's left as \
                     it is.",
                    d.name
                ))
            }
            Some(_) => None,
        };
        match why {
            None => chosen.push(d),
            Some(why) if wanted.is_some() => {
                return Err(Error::InvalidState(format!("{why} Restore without it.")));
            }
            Some(why) => left.push(why),
        }
    }
    Ok((chosen, left))
}

/// Replaces the server's files with a backup's, after backing up the current ones, and
/// puts back the linked databases it holds: `databases` (ids), or all of them when
/// `None` (see [`pick_databases`]). Returns the databases put back.
pub(crate) async fn restore(
    inner: &Arc<Inner>,
    id: &str,
    name: &str,
    databases: Option<Vec<String>>,
) -> Result<Vec<String>> {
    let name = checked_name(name)?.to_string();
    // The databases to put back, checked before anything changes: in the backup, and
    // not in use by a running server.
    let chosen = {
        let (paths, server, name) = (inner.paths.clone(), id.to_string(), name.clone());
        let held: Vec<super::BackupDatabase> = tokio::task::spawn_blocking(move || {
            list(&paths, &server)
                .into_iter()
                .find(|b| b.name == name)
                .map(|b| b.databases)
                .unwrap_or_default()
        })
        .await
        .unwrap_or_default();
        let state = inner.dbs.snapshot();
        let (chosen, left) = pick_databases(&state, id, held, databases.as_deref())?;
        for why in left {
            inner.say(id, why);
        }
        for d in &chosen {
            let users: Vec<String> = state
                .servers_of(&d.id)
                .iter()
                .map(|l| l.server.clone())
                .filter(|s| s.as_str() != id)
                .collect();
            crate::databases::host::require_stopped(
                &crate::databases::host::running_of(inner, &users),
                &format!("restore the backup with {}", d.name),
            )?;
        }
        chosen
    };
    // One busy state for the whole job (the pre-restore backup too), claimed together
    // with the check that the server is stopped, so nothing can start in between.
    inner.claim_stopped(
        id,
        "Restoring a backup…",
        "Stop the server before restoring a backup.",
    )?;
    let result = restore_claimed(inner, id, &name).await;
    // Then each database, while the server is still held stopped.
    let mut restored = Vec::new();
    let mut failed = Vec::new();
    if result.is_ok() {
        let from = crate::databases::dumps::DumpSource::Server {
            server: id.to_string(),
            backup: name.clone(),
        };
        for d in &chosen {
            inner.say(id, format!("Restoring the database {}…", d.name));
            match crate::databases::dumps::restore_database(inner, &d.id, &from).await {
                Ok(()) => {
                    inner.say(id, format!("Restored the database {}.", d.name));
                    inner.log(
                        id,
                        crate::storage::activity::Event::new(
                            crate::storage::activity::Kind::Backup,
                            format!("Restored the database {} from the backup", d.name),
                        )
                        .event("restore_database")
                        .subject(d.name.as_str()),
                    );
                    restored.push(d.id.clone());
                }
                Err(e) => {
                    inner.say(id, format!("{e}"));
                    failed.push(e.to_string());
                }
            }
        }
    }
    let _ = inner.set_busy(id, None);
    inner.emit(Event::BackupsChanged { id: id.into() });
    result?;
    if !failed.is_empty() {
        return Err(Error::Other(format!(
            "The files were restored, but not every database: {}",
            failed.join(" ")
        )));
    }
    Ok(restored)
}

impl Inner {
    /// What the server's backups leave out (its recipe's `backup_skip`).
    pub(crate) fn backup_skip(&self, id: &str) -> Vec<String> {
        self.config(id)
            .ok()
            .and_then(|c| self.recipe(&c.recipe))
            .map(|r| r.backup_skip)
            .unwrap_or_default()
    }
}

async fn restore_claimed(inner: &Arc<Inner>, id: &str, name: &str) -> Result<()> {
    let name = name.to_string();
    // Opening it first checks it exists and can be read, with every piece there. Off
    // the runtime's threads: it reads whole manifests.
    let when = {
        let (paths, id, name) = (inner.paths.clone(), id.to_string(), name.clone());
        tokio::task::spawn_blocking(move || {
            let mut source = Source::open(&paths, &id, &name)?;
            let items = source.items();
            source.check_complete(&items)?;
            Ok::<_, Error>(backup_when(&paths, &id, &name))
        })
        .await
        .map_err(|e| Error::Other(format!("restore task failed: {e}")))??
    };
    inner.say(id, "Backing up the current files before restoring…".into());
    let safety = run_backup_labeled(
        inner,
        id,
        false,
        Some(format!("Before restoring the backup of {when}")),
    )
    .await?;

    inner.say(id, format!("Restoring the backup of {when}…"));
    let marker = inner.paths.server(id).join(super::RESTORING);
    let result = {
        let (paths, id, name) = (inner.paths.clone(), id.to_string(), name.clone());
        let folder = inner.paths.server(&id);
        let skip = inner.backup_skip(&id);
        let (marker_at, label) = (marker.clone(), when.clone());
        tokio::task::spawn_blocking(move || {
            restore_all_checked(&paths, &id, &name, &folder, &skip, |checked| {
                // The backup just made shares chunks with older ones (files that didn't
                // change aren't stored again): it's only a way back if those are sound
                // too. Checked before the current files go.
                verify(&paths, &id, &safety.name, checked).map_err(|e| {
                    Error::Other(format!(
                        "The backup of the current files can't be read back ({}), so \
                         nothing was changed",
                        e.to_string().trim_end_matches('.')
                    ))
                })?;
                // Kept if Raptr closes (or the swap fails) part way, to say so at launch.
                crate::storage::store::write_atomic(&marker_at, label.as_bytes())
            })
        })
        .await
        .map_err(|e| Error::Other(format!("restore task failed: {e}")))
        .and_then(|r| r)
        .map_err(|e| {
            // No marker: it stopped before the files were touched.
            if !marker.exists() {
                return e;
            }
            Error::Other(format!(
                "{}. If files are missing now, restore the backup \"Before restoring \
                     the backup of {when}\" from the Backups tab.",
                e.to_string().trim_end_matches('.')
            ))
        })
    };
    match &result {
        Ok(()) => {
            let _ = std::fs::remove_file(&marker);
            inner.say(id, "Restored.".into());
            inner.log(
                id,
                crate::storage::activity::Event::new(
                    crate::storage::activity::Kind::Backup,
                    format!("Restored the backup of {when}"),
                )
                .event("restore")
                .subject(name.as_str()),
            );
        }
        Err(e) => inner.say(id, format!("Restore failed: {e}")),
    }
    result
}

impl crate::Core {
    /// Everything in one of the server's backups, for browsing it.
    pub fn backup_entries(&self, id: &str, name: &str) -> Result<Vec<BackupEntry>> {
        entries(&self.inner.paths, id, name)
    }

    /// How much space the server's backups take on disk, all together.
    pub fn backups_disk_usage(&self, id: &str) -> u64 {
        disk_usage(&self.inner.paths, id)
    }

    /// Puts chosen files and folders back from a backup, while the server is stopped.
    /// What's at those paths now goes to the trash first. Returns how many came back.
    pub fn restore_from_backup(
        &self,
        id: &str,
        name: &str,
        paths: Vec<String>,
    ) -> impl std::future::Future<Output = Result<usize>> + 'static {
        let inner = self.inner.clone();
        let (id, name) = (id.to_string(), name.to_string());
        self.spawn(async move { restore_some(&inner, &id, &name, paths).await })
    }
}

async fn restore_some(
    inner: &Arc<Inner>,
    id: &str,
    name: &str,
    chosen: Vec<String>,
) -> Result<usize> {
    inner.claim_stopped(
        id,
        "Restoring files from a backup…",
        "Stop the server to restore files.",
    )?;
    let chosen_list = (!chosen.is_empty()).then(|| chosen.join("\n"));
    let result = {
        let (paths, id, name) = (inner.paths.clone(), id.to_string(), name.to_string());
        tokio::task::spawn_blocking(move || restore_paths(&paths, &id, &name, &chosen))
            .await
            .map_err(|e| Error::Other(format!("restore task failed: {e}")))
            .and_then(|r| r)
    };
    let _ = inner.set_busy(id, None);
    let when = backup_when(&inner.paths, id, name);
    let text = match &result {
        Ok(1) => format!("Restored 1 item from the backup of {when}"),
        Ok(n) => format!("Restored {n} items from the backup of {when}"),
        Err(e) => format!("Restoring files from the backup of {when} failed: {e}"),
    };
    let mut event =
        crate::storage::activity::Event::new(crate::storage::activity::Kind::Backup, text)
            .event(if result.is_ok() {
                "restore_files"
            } else {
                "restore_failed"
            })
            .subject(name);
    if let Some(chosen) = chosen_list {
        event = event.detail(chosen);
    }
    inner.log(id, event);
    result
}

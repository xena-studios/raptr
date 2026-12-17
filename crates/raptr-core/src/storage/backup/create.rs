//! Making a backup: snapshotting the folder into the chunk store, pruning old
//! automatic backups.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use chrono::Local;

use crate::protocol::Retention;
use crate::server::Inner;
use crate::storage::paths::Paths;
use crate::{Error, Event, Result};

use super::{
    BackupInfo, DatabaseDumps, MANIFEST_VERSION, Manifest, ManifestEntry, SKIP, chunks, chunks_dir,
    collect_garbage, delete, human_size, list, manifest_path, mode_of, mtime_nanos, object_path,
    read_manifest, snapshots_dir, store_lock, write_manifest,
};

/// Makes a backup. If the server runs, its recipe's pause commands (`save-off`,
/// `save-all flush`) go first and its resume commands after, so the world on disk is
/// consistent while it's copied.
pub(crate) async fn create(inner: &Arc<Inner>, id: &str, automatic: bool) -> Result<BackupInfo> {
    create_labeled(inner, id, automatic, None).await
}

/// [`create`], with a note shown next to it.
pub(crate) async fn create_labeled(
    inner: &Arc<Inner>,
    id: &str,
    automatic: bool,
    label: Option<String>,
) -> Result<BackupInfo> {
    inner.set_busy(id, Some("Backing up…".into()))?;
    let result = run_backup_labeled(inner, id, automatic, label).await;
    let _ = inner.set_busy(id, None);
    inner.emit(Event::BackupsChanged { id: id.into() });
    result
}

/// A backup, with a note, its console lines and activity entry. The caller holds the
/// busy state. Once it's made, it's copied to the server's destinations in the
/// background.
pub(crate) async fn run_backup_labeled(
    inner: &Arc<Inner>,
    id: &str,
    automatic: bool,
    label: Option<String>,
) -> Result<BackupInfo> {
    inner.say(id, "Backing up…".into());
    let result = create_inner(inner, id, automatic, label).await;
    match &result {
        Ok(info) => {
            let sizes = format!(
                "{}, {} new",
                human_size(info.size),
                human_size(info.new_bytes)
            );
            inner.say(id, format!("Backup made: {sizes}"));
            if !info.vanished.is_empty() {
                let shown: Vec<&str> = info.vanished.iter().take(5).map(String::as_str).collect();
                let more = info.vanished.len() - shown.len();
                inner.say(
                    id,
                    format!(
                        "Left out because they disappeared while backing up: {}{}",
                        shown.join(", "),
                        if more > 0 {
                            format!(" and {more} more")
                        } else {
                            String::new()
                        }
                    ),
                );
            }
            let mut event = crate::storage::activity::Event::new(
                crate::storage::activity::Kind::Backup,
                format!(
                    "{} backup made ({sizes})",
                    if automatic { "Automatic" } else { "Manual" },
                ),
            )
            .event("backup")
            .subject(info.name.as_str());
            if !info.vanished.is_empty() {
                event = event.detail(format!(
                    "Left out, gone while backing up:\n{}",
                    info.vanished.join("\n")
                ));
            }
            inner.log(id, event);
            super::remote::copy::after_backup(inner, id, &info.name);
        }
        Err(e) => {
            inner.say(id, format!("Backup failed: {e}"));
            inner.log(
                id,
                crate::storage::activity::Event::new(
                    crate::storage::activity::Kind::Backup,
                    format!("Backup failed: {e}"),
                )
                .event("backup_failed"),
            );
        }
    }
    result
}

async fn create_inner(
    inner: &Arc<Inner>,
    id: &str,
    automatic: bool,
    label: Option<String>,
) -> Result<BackupInfo> {
    let config = inner.config(id)?;
    let recipe = inner.recipe(&config.recipe);
    let process = inner
        .process(id)
        .filter(|_| inner.state(id).is_ok_and(|s| s.accepts_commands()));
    let pause = recipe
        .as_ref()
        .and_then(|r| r.backup.clone())
        .filter(|_| process.is_some());

    // The linked databases first (each consistent by itself), then the files. The
    // folder is named with this process, so a later launch can clear one left behind.
    let dumps_dir = inner.paths.temp().join(format!(
        "backup-{}-{id}-{}",
        std::process::id(),
        random_suffix()
    ));
    let dumps = if config.backups.include_databases {
        crate::databases::dumps::dump_for_server(inner, id, &dumps_dir).await
    } else {
        DatabaseDumps::default()
    };
    for d in &dumps.databases {
        if let Some(why) = &d.skipped {
            let text = format!("The database {} isn't in this backup: {why}", d.name);
            inner.say(id, text.clone());
            inner.log(
                id,
                crate::storage::activity::Event::new(crate::storage::activity::Kind::Backup, text)
                    .event("backup_database_skipped")
                    .subject(d.name.as_str()),
            );
        }
    }

    if let (Some(process), Some(pause)) = (&process, &pause) {
        let mut lines = process.lines.subscribe();
        for command in &pause.pause {
            let _ = process.stdin.send(command.clone());
        }
        if let Some(wait_for) = &pause.wait_for {
            let wait = async {
                while let Ok(line) = lines.recv().await {
                    if line.contains(wait_for.as_str()) {
                        break;
                    }
                }
            };
            if tokio::time::timeout(Duration::from_secs(30), wait)
                .await
                .is_err()
            {
                inner.say(
                    id,
                    "The server didn't confirm it saved; backing up anyway.".into(),
                );
            }
        }
    }

    let made = {
        let (paths, id) = (inner.paths.clone(), id.to_string());
        let source = inner.paths.server(&id);
        let skip = recipe.map(|r| r.backup_skip).unwrap_or_default();
        tokio::task::spawn_blocking(move || {
            snapshot_labeled(&paths, &id, &source, &skip, automatic, label, dumps)
        })
        .await
        .map_err(|e| Error::Other(format!("backup task failed: {e}")))
        .and_then(|r| r)
    };
    let _ = std::fs::remove_dir_all(&dumps_dir);

    if let (Some(process), Some(pause)) = (&process, &pause) {
        for command in &pause.resume {
            let _ = process.stdin.send(command.clone());
        }
    }
    let info = made?;

    if automatic {
        // Deleting old backups reads manifests and removes files: not on an async worker.
        let (paths, id, keep) = (inner.paths.clone(), id.to_string(), config.backups.keep);
        let _ = tokio::task::spawn_blocking(move || prune(&paths, &id, &keep)).await;
    }
    Ok(info)
}

/// The newest snapshot's manifest, to reuse the chunks of files that didn't change.
fn latest_manifest(paths: &Paths, id: &str) -> Option<Manifest> {
    let latest = list(paths, id).into_iter().find(|b| !b.legacy)?;
    read_manifest(&manifest_path(paths, id, &latest.name)).ok()
}

/// Copies the server's folder into the store as a new snapshot.
#[cfg(test)]
pub(crate) fn snapshot(
    paths: &Paths,
    id: &str,
    source: &Path,
    automatic: bool,
) -> Result<BackupInfo> {
    snapshot_labeled(
        paths,
        id,
        source,
        &[],
        automatic,
        None,
        DatabaseDumps::default(),
    )
}

/// [`snapshot`], leaving out the game's own files (`skip`, from its recipe).
#[cfg(test)]
pub(crate) fn snapshot_skipping(
    paths: &Paths,
    id: &str,
    source: &Path,
    skip: &[String],
) -> Result<BackupInfo> {
    snapshot_labeled(
        paths,
        id,
        source,
        skip,
        false,
        None,
        DatabaseDumps::default(),
    )
}

/// [`snapshot`], with databases' dumps.
#[cfg(test)]
pub(crate) fn snapshot_with_dumps(
    paths: &Paths,
    id: &str,
    source: &Path,
    dumps: DatabaseDumps,
) -> Result<BackupInfo> {
    snapshot_labeled(paths, id, source, &[], false, None, dumps)
}

/// Copies any folder into the store under `id` as a new snapshot (a database host's
/// dump, under `db-<host>`).
pub(crate) fn snapshot_folder(
    paths: &Paths,
    id: &str,
    source: &Path,
    automatic: bool,
    label: Option<String>,
) -> Result<BackupInfo> {
    snapshot_labeled(
        paths,
        id,
        source,
        &[],
        automatic,
        label,
        DatabaseDumps::default(),
    )
}

/// A short random suffix for temporary folders.
fn random_suffix() -> String {
    let mut bytes = [0u8; 6];
    getrandom::fill(&mut bytes).expect("the system has a random number source");
    hex::encode(bytes)
}

fn snapshot_labeled(
    paths: &Paths,
    id: &str,
    source: &Path,
    skip: &[String],
    automatic: bool,
    label: Option<String>,
    dumps: DatabaseDumps,
) -> Result<BackupInfo> {
    let snapshots = snapshots_dir(paths, id);
    let chunk_dir = chunks_dir(paths, id);
    std::fs::create_dir_all(&snapshots).map_err(Error::io("create folder", &snapshots))?;
    std::fs::create_dir_all(&chunk_dir).map_err(Error::io("create folder", &chunk_dir))?;

    let previous: HashMap<String, ManifestEntry> = latest_manifest(paths, id)
        .map(|m| {
            m.entries
                .into_iter()
                .filter(|e| !e.is_dir && e.chunks.is_some())
                .map(|e| (e.path.clone(), e))
                .collect()
        })
        .unwrap_or_default();

    let lock = store_lock(id);
    let _lock = lock.lock().unwrap_or_else(|e| e.into_inner());
    let (mut entries, mut size, mut new_bytes, vanished) =
        walk(source, skip, |rel_name, path, meta| {
            let mtime = mtime_nanos(meta);
            let reused = previous.get(rel_name).and_then(|prev| {
                let names = prev.chunks.as_ref()?;
                (prev.size == meta.len()
                    && mtime.is_some()
                    && prev.mtime == mtime
                    && names
                        .iter()
                        .all(|n| super::is_hash(n) && object_path(&chunk_dir, n).is_file()))
                .then(|| names.clone())
            });
            Ok(match reused {
                Some(names) => (FileContent::Chunks(names), meta.len(), 0),
                None => {
                    let (names, size, added) = chunks::store_file(path, &chunk_dir)?;
                    (FileContent::Chunks(names), size, added)
                }
            })
        })?;
    // The databases' dumps, with the folders above them.
    let mut folders: Vec<String> = Vec::new();
    for (rel, file) in &dumps.files {
        let mut up = rel.as_str();
        while let Some((parent, _)) = up.rsplit_once('/') {
            if !folders.iter().any(|f| f == parent) {
                folders.push(parent.to_string());
            }
            up = parent;
        }
        let (names, file_size, added) = chunks::store_file(file, &chunk_dir)?;
        let meta = std::fs::metadata(file).map_err(Error::io("read", file))?;
        size += file_size;
        new_bytes += added;
        entries.push(ManifestEntry {
            path: rel.clone(),
            is_dir: false,
            size: file_size,
            mtime: mtime_nanos(&meta),
            mode: None,
            sha256: None,
            chunks: Some(names),
        });
    }
    folders.sort();
    entries.extend(folders.into_iter().map(|path| ManifestEntry {
        path,
        is_dir: true,
        size: 0,
        mtime: None,
        mode: None,
        sha256: None,
        chunks: None,
    }));
    let mut info = finish(
        paths,
        id,
        automatic,
        label,
        dumps.databases,
        entries,
        size,
        new_bytes,
        MANIFEST_VERSION,
    )?;
    info.vanished = vanished;
    Ok(info)
}

/// How a file's content is stored.
pub(super) enum FileContent {
    Chunks(Vec<String>),
    #[cfg(test)]
    Object(String),
}

/// Whether an error is a file or folder that isn't there (any more).
fn is_gone(e: &Error) -> bool {
    matches!(e, Error::Io { source, .. } if source.kind() == std::io::ErrorKind::NotFound)
}

/// Walks the server's folder (minus what's never backed up), storing each file with
/// `store`, which returns (content, size, bytes added). Returns (entries, total size,
/// bytes added, the files that disappeared meanwhile and were left out).
pub(super) fn walk(
    source: &Path,
    skip: &[String],
    mut store: impl FnMut(&str, &Path, &std::fs::Metadata) -> Result<(FileContent, u64, u64)>,
) -> Result<(Vec<ManifestEntry>, u64, u64, Vec<String>)> {
    let mut vanished = Vec::new();
    let mut entries = Vec::new();
    let (mut size, mut new_bytes) = (0u64, 0u64);
    let rel_of = |path: &Path| {
        path.strip_prefix(source)
            .map(|r| r.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default()
    };
    for entry in walkdir::WalkDir::new(source)
        .min_depth(1)
        .sort_by_file_name()
        .into_iter()
        // The game's own files: not into them at all.
        .filter_entry(|e| !super::left_out(&rel_of(e.path()), skip))
    {
        // Gone between listing its folder and reading it (a log rotated meanwhile): left
        // out, and said so, rather than failing the whole backup.
        let entry = match entry {
            Ok(entry) => entry,
            Err(e)
                if e.io_error()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                if let Some(path) = e.path() {
                    vanished.push(rel_of(path));
                }
                continue;
            }
            Err(e) => {
                return Err(Error::Other(format!(
                    "couldn't read the server's files: {e}"
                )));
            }
        };
        let rel = entry
            .path()
            .strip_prefix(source)
            .expect("walkdir stays under source");
        let rel_name = rel.to_string_lossy().replace('\\', "/");
        if rel.components().count() == 1 && SKIP.contains(&rel_name.as_str()) {
            continue;
        }
        // Where the databases' dumps go in the backup: never the server's own.
        if super::is_database_dump(&rel_name) {
            continue;
        }
        // Minecraft holds this lock while running; copying it isn't needed or allowed on Windows.
        if rel_name.ends_with("session.lock") {
            continue;
        }
        let file_type = entry.file_type();
        if !file_type.is_dir() && !file_type.is_file() {
            continue; // links, sockets, pipes
        }
        let meta = match entry.metadata() {
            Ok(meta) => meta,
            Err(e)
                if e.io_error()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                vanished.push(rel_name);
                continue;
            }
            Err(e) => return Err(Error::Other(format!("couldn't read {rel_name}: {e}"))),
        };
        if file_type.is_dir() {
            entries.push(ManifestEntry {
                path: rel_name,
                is_dir: true,
                size: 0,
                mtime: mtime_nanos(&meta),
                mode: mode_of(&meta),
                sha256: None,
                chunks: None,
            });
            continue;
        }
        let (content, file_size, added) = match store(&rel_name, entry.path(), &meta) {
            Ok(stored) => stored,
            Err(e) if is_gone(&e) => {
                vanished.push(rel_name);
                continue;
            }
            Err(e) => return Err(e),
        };
        new_bytes += added;
        size += file_size;
        let (sha256, chunks) = match content {
            FileContent::Chunks(names) => (None, Some(names)),
            #[cfg(test)]
            FileContent::Object(hash) => (Some(hash), None),
        };
        entries.push(ManifestEntry {
            path: rel_name,
            is_dir: false,
            size: file_size,
            mtime: mtime_nanos(&meta),
            mode: mode_of(&meta),
            sha256,
            chunks,
        });
    }
    if !vanished.is_empty() {
        tracing::warn!("left out of the backup, gone while it was made: {vanished:?}");
    }
    Ok((entries, size, new_bytes, vanished))
}

/// Names the snapshot and writes its manifest.
#[allow(clippy::too_many_arguments)]
fn finish(
    paths: &Paths,
    id: &str,
    automatic: bool,
    label: Option<String>,
    databases: Vec<super::BackupDatabase>,
    entries: Vec<ManifestEntry>,
    size: u64,
    new_bytes: u64,
    version: u32,
) -> Result<BackupInfo> {
    let snapshots = snapshots_dir(paths, id);
    let stamp = Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    let suffix = if automatic { "-auto" } else { "" };
    let name = (1..)
        .map(|n| {
            if n == 1 {
                format!("{stamp}{suffix}")
            } else {
                format!("{stamp}-{n}{suffix}")
            }
        })
        .find(|name| !snapshots.join(format!("{name}.json")).exists())
        .expect("some name is free");
    let created = Local::now();
    let label = label
        .map(|l| l.trim().chars().take(200).collect::<String>())
        .filter(|l| !l.is_empty());
    let manifest = Manifest {
        version,
        created,
        automatic,
        size,
        new_bytes,
        label: label.clone(),
        databases: databases.clone(),
        entries,
    };
    write_manifest(&snapshots.join(format!("{name}.json")), &manifest)?;
    Ok(BackupInfo {
        name,
        created,
        size,
        new_bytes,
        automatic,
        legacy: false,
        label,
        databases,
        vanished: Vec::new(),
    })
}

/// A snapshot in the old format (version 1: whole files in `objects/`), as older
/// versions of Raptr made them. For tests of reading old backups.
#[cfg(test)]
pub(crate) fn snapshot_v1(
    paths: &Paths,
    id: &str,
    source: &Path,
    automatic: bool,
) -> Result<BackupInfo> {
    let objects = super::objects_dir(paths, id);
    std::fs::create_dir_all(snapshots_dir(paths, id)).unwrap();
    std::fs::create_dir_all(&objects).unwrap();
    let (entries, size, new_bytes, _) = walk(source, &[], |_, path, _| {
        use sha2::{Digest, Sha256};
        let data = std::fs::read(path).map_err(Error::io("read", path))?;
        let hash = hex::encode(Sha256::digest(&data));
        let dest = object_path(&objects, &hash);
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        let compressed = zstd::bulk::compress(&data, super::ZSTD_LEVEL).unwrap();
        std::fs::write(&dest, &compressed).unwrap();
        Ok((
            FileContent::Object(hash),
            data.len() as u64,
            compressed.len() as u64,
        ))
    })?;
    finish(
        paths,
        id,
        automatic,
        None,
        Vec::new(),
        entries,
        size,
        new_bytes,
        1,
    )
}

/// Deletes the automatic backups `keep` doesn't keep. Manual backups always stay.
/// Returns the names deleted.
pub(crate) fn prune(paths: &Paths, id: &str, keep: &Retention) -> Vec<String> {
    // Rules that keep nothing (`keep = 0` from an old or hand-edited config) would delete
    // every automatic backup, the one just made too: those mean "don't prune".
    if super::retention::keeps_nothing(keep) {
        tracing::warn!("{id}'s backup settings keep no automatic backups; none were deleted");
        return Vec::new();
    }
    let backups = list(paths, id);
    let kept = super::retention::keep(
        backups
            .iter()
            .filter(|b| b.automatic)
            .map(|b| (b.name.as_str(), b.created)),
        keep,
    );
    let mut removed_snapshot = false;
    let mut deleted = Vec::new();
    for old in backups
        .iter()
        .filter(|b| b.automatic && !kept.contains(b.name.as_str()))
    {
        let removed = if old.legacy {
            delete(paths, id, &old.name)
        } else {
            removed_snapshot = true;
            let path = manifest_path(paths, id, &old.name);
            std::fs::remove_file(&path).map_err(Error::io("delete", &path))
        };
        match removed {
            Ok(()) => deleted.push(old.name.clone()),
            Err(e) => tracing::warn!("couldn't delete old backup {}: {e}", old.name),
        }
    }
    if removed_snapshot && let Err(e) = collect_garbage(paths, id) {
        tracing::warn!("couldn't clean up old backup data: {e}");
    }
    deleted
}

/// Zips a folder, as backups were once kept (tests make old backups with it). Writes
/// `dest.zip.part` first. Exports have their own ([`crate::server::export`]).
#[cfg(test)]
pub(crate) fn zip_folder(source: &Path, dest: &Path, skip: &[&str]) -> Result<()> {
    use std::fs::File;
    use std::io::{Read, Write};
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(Error::io("create folder", parent))?;
    }
    let part = dest.with_extension("zip.part");
    let file = File::create(&part).map_err(Error::io("create", &part))?;
    let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    let mut buf = vec![0u8; 256 * 1024];
    for entry in walkdir::WalkDir::new(source).min_depth(1) {
        let entry =
            entry.map_err(|e| Error::Other(format!("couldn't read the server's files: {e}")))?;
        let rel = entry
            .path()
            .strip_prefix(source)
            .expect("walkdir stays under source");
        let rel_name = rel.to_string_lossy().replace('\\', "/");
        if rel.components().count() == 1 && skip.contains(&rel_name.as_str()) {
            continue;
        }
        if rel_name.ends_with("session.lock") {
            continue;
        }
        if entry.file_type().is_dir() {
            zip.add_directory(format!("{rel_name}/"), options)
                .map_err(|e| Error::Other(e.to_string()))?;
        } else if entry.file_type().is_file() {
            zip.start_file(rel_name, options)
                .map_err(|e| Error::Other(e.to_string()))?;
            let mut f = File::open(entry.path()).map_err(Error::io("read", entry.path()))?;
            loop {
                let n = f.read(&mut buf).map_err(Error::io("read", entry.path()))?;
                if n == 0 {
                    break;
                }
                zip.write_all(&buf[..n])
                    .map_err(Error::io("write", &part))?;
            }
        }
    }
    zip.finish().map_err(|e| Error::Other(e.to_string()))?;
    std::fs::rename(&part, dest).map_err(Error::io("move", dest))
}

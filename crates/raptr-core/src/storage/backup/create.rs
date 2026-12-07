//! Making a backup: snapshotting the folder into the object store, pruning old
//! automatic backups, and zipping a folder for export.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use chrono::Local;
use sha2::{Digest, Sha256};

use crate::server::Inner;
use crate::storage::paths::Paths;
use crate::{Error, Event, Result};

use super::{
    BackupInfo, MANIFEST_VERSION, Manifest, ManifestEntry, SKIP, ZSTD_LEVEL, collect_garbage,
    delete, human_size, is_hash, list, mode_of, mtime_nanos, object_path, objects_dir,
    read_manifest, snapshots_dir, store_lock,
};

/// Makes a backup. If the server runs, its recipe's pause commands (`save-off`,
/// `save-all flush`) go first and its resume commands after, so the world on disk is
/// consistent while it's copied.
pub(crate) async fn create(inner: &Arc<Inner>, id: &str, automatic: bool) -> Result<BackupInfo> {
    inner.set_busy(id, Some("Backing up…".into()))?;
    let result = run_backup(inner, id, automatic).await;
    let _ = inner.set_busy(id, None);
    inner.emit(Event::BackupsChanged { id: id.into() });
    result
}

/// A backup, with its console lines and activity entry. The caller holds the busy state.
pub(crate) async fn run_backup(
    inner: &Arc<Inner>,
    id: &str,
    automatic: bool,
) -> Result<BackupInfo> {
    inner.say(id, "Backing up…".into());
    let result = create_inner(inner, id, automatic).await;
    match &result {
        Ok(info) => {
            let sizes = format!(
                "{}, {} new",
                human_size(info.size),
                human_size(info.new_bytes)
            );
            inner.say(id, format!("Backup made: {sizes}"));
            inner.record(
                id,
                crate::storage::activity::Kind::Backup,
                format!(
                    "{} backup made ({sizes})",
                    if automatic { "Automatic" } else { "Manual" },
                ),
            );
        }
        Err(e) => {
            inner.say(id, format!("Backup failed: {e}"));
            inner.record(
                id,
                crate::storage::activity::Kind::Backup,
                format!("Backup failed: {e}"),
            );
        }
    }
    result
}

async fn create_inner(inner: &Arc<Inner>, id: &str, automatic: bool) -> Result<BackupInfo> {
    let config = inner.config(id)?;
    let recipe = inner.recipe(&config.recipe);
    let process = inner
        .process(id)
        .filter(|_| inner.state(id).is_ok_and(|s| s.accepts_commands()));
    let pause = recipe
        .as_ref()
        .and_then(|r| r.backup.clone())
        .filter(|_| process.is_some());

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
        tokio::task::spawn_blocking(move || snapshot(&paths, &id, &source, automatic))
            .await
            .map_err(|e| Error::Other(format!("backup task failed: {e}")))
            .and_then(|r| r)
    };

    if let (Some(process), Some(pause)) = (&process, &pause) {
        for command in &pause.resume {
            let _ = process.stdin.send(command.clone());
        }
    }
    let info = made?;

    if automatic {
        // Deleting old backups reads manifests and removes files: not on an async worker.
        let (paths, id, keep) = (inner.paths.clone(), id.to_string(), config.backups.keep);
        let _ = tokio::task::spawn_blocking(move || prune(&paths, &id, keep)).await;
    }
    Ok(info)
}

/// The newest snapshot's manifest, to reuse hashes of files that didn't change.
fn latest_manifest(paths: &Paths, id: &str) -> Option<Manifest> {
    let latest = list(paths, id).into_iter().find(|b| !b.legacy)?;
    read_manifest(&snapshots_dir(paths, id).join(format!("{}.json", latest.name))).ok()
}

/// Copies the server's folder into the store as a new snapshot.
pub(crate) fn snapshot(
    paths: &Paths,
    id: &str,
    source: &Path,
    automatic: bool,
) -> Result<BackupInfo> {
    let snapshots = snapshots_dir(paths, id);
    let objects = objects_dir(paths, id);
    std::fs::create_dir_all(&snapshots).map_err(Error::io("create folder", &snapshots))?;
    std::fs::create_dir_all(&objects).map_err(Error::io("create folder", &objects))?;

    let previous: HashMap<String, ManifestEntry> = latest_manifest(paths, id)
        .map(|m| {
            m.entries
                .into_iter()
                .filter(|e| !e.is_dir)
                .map(|e| (e.path.clone(), e))
                .collect()
        })
        .unwrap_or_default();

    let lock = store_lock(id);
    let _lock = lock.lock().unwrap_or_else(|e| e.into_inner());
    let mut entries = Vec::new();
    let (mut size, mut new_bytes) = (0u64, 0u64);
    let mut buf = vec![0u8; 256 * 1024];
    for entry in walkdir::WalkDir::new(source)
        .min_depth(1)
        .sort_by_file_name()
    {
        let entry =
            entry.map_err(|e| Error::Other(format!("couldn't read the server's files: {e}")))?;
        let rel = entry
            .path()
            .strip_prefix(source)
            .expect("walkdir stays under source");
        let rel_name = rel.to_string_lossy().replace('\\', "/");
        if rel.components().count() == 1 && SKIP.contains(&rel_name.as_str()) {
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
        let meta = entry
            .metadata()
            .map_err(|e| Error::Other(format!("couldn't read {rel_name}: {e}")))?;
        if file_type.is_dir() {
            entries.push(ManifestEntry {
                path: rel_name,
                is_dir: true,
                size: 0,
                mtime: mtime_nanos(&meta),
                mode: mode_of(&meta),
                sha256: None,
            });
            continue;
        }
        let mtime = mtime_nanos(&meta);
        let reused = previous.get(&rel_name).and_then(|prev| {
            let hash = prev.sha256.as_ref()?;
            (prev.size == meta.len()
                && mtime.is_some()
                && prev.mtime == mtime
                && is_hash(hash)
                && object_path(&objects, hash).is_file())
            .then(|| hash.clone())
        });
        let (hash, file_size) = match reused {
            Some(hash) => (hash, meta.len()),
            None => {
                let (hash, file_size, stored) = store_file(entry.path(), &objects, &mut buf)?;
                new_bytes += stored;
                (hash, file_size)
            }
        };
        size += file_size;
        entries.push(ManifestEntry {
            path: rel_name,
            is_dir: false,
            size: file_size,
            mtime,
            mode: mode_of(&meta),
            sha256: Some(hash),
        });
    }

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
    let manifest = Manifest {
        version: MANIFEST_VERSION,
        created,
        automatic,
        size,
        new_bytes,
        label: None,
        entries,
    };
    let dest = snapshots.join(format!("{name}.json"));
    let part = snapshots.join(format!(".{name}.json.part"));
    {
        let file = File::create(&part).map_err(Error::io("create", &part))?;
        let mut writer = std::io::BufWriter::new(file);
        serde_json::to_writer(&mut writer, &manifest)
            .map_err(|e| Error::Other(format!("couldn't write the backup: {e}")))?;
        writer
            .into_inner()
            .map_err(|e| Error::io("write", &part)(e.into_error()))?
            .sync_all()
            .map_err(Error::io("write", &part))?;
    }
    std::fs::rename(&part, &dest).map_err(Error::io("move", &dest))?;
    Ok(BackupInfo {
        name,
        created,
        size,
        new_bytes,
        automatic,
        legacy: false,
        label: None,
    })
}

/// Hashes and compresses a file in one read, keeping the result if the store doesn't
/// have that content yet. Returns (hash, size, bytes newly stored).
fn store_file(path: &Path, objects: &Path, buf: &mut [u8]) -> Result<(String, u64, u64)> {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp_dir = objects.join("tmp");
    std::fs::create_dir_all(&tmp_dir).map_err(Error::io("create folder", &tmp_dir))?;
    let tmp = tmp_dir.join(format!(
        "{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let written = (|| {
        let mut input = File::open(path).map_err(Error::io("read", path))?;
        let out = File::create(&tmp).map_err(Error::io("create", &tmp))?;
        let mut encoder = zstd::stream::Encoder::new(std::io::BufWriter::new(out), ZSTD_LEVEL)
            .map_err(Error::io("compress", path))?;
        let mut hasher = Sha256::new();
        let mut size = 0u64;
        loop {
            let n = input.read(buf).map_err(Error::io("read", path))?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            encoder
                .write_all(&buf[..n])
                .map_err(Error::io("write", &tmp))?;
            size += n as u64;
        }
        encoder
            .finish()
            .map_err(Error::io("write", &tmp))?
            .into_inner()
            .map_err(|e| Error::io("write", &tmp)(e.into_error()))?
            .sync_all()
            .map_err(Error::io("write", &tmp))?;
        Ok((hex::encode(hasher.finalize()), size))
    })();
    let (hash, size) = match written {
        Ok(done) => done,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
    };
    let dest = object_path(objects, &hash);
    if dest.is_file() {
        let _ = std::fs::remove_file(&tmp);
        return Ok((hash, size, 0));
    }
    let shard = dest.parent().expect("objects have a shard folder");
    std::fs::create_dir_all(shard).map_err(Error::io("create folder", shard))?;
    let stored = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
    std::fs::rename(&tmp, &dest).map_err(Error::io("move", &dest))?;
    Ok((hash, size, stored))
}

/// Deletes the oldest automatic backups beyond `keep`.
pub(super) fn prune(paths: &Paths, id: &str, keep: u32) {
    let automatic: Vec<BackupInfo> = list(paths, id)
        .into_iter()
        .filter(|b| b.automatic)
        .collect();
    let mut removed_snapshot = false;
    for old in automatic.iter().skip(keep as usize) {
        let removed = if old.legacy {
            delete(paths, id, &old.name)
        } else {
            removed_snapshot = true;
            let path = snapshots_dir(paths, id).join(format!("{}.json", old.name));
            std::fs::remove_file(&path).map_err(Error::io("delete", &path))
        };
        if let Err(e) = removed {
            tracing::warn!("couldn't delete old backup {}: {e}", old.name);
        }
    }
    if removed_snapshot && let Err(e) = collect_garbage(paths, id) {
        tracing::warn!("couldn't clean up old backup data: {e}");
    }
}

/// Zips a folder (used for exporting a server). Writes `dest.zip.part` first.
pub(crate) fn zip_folder(source: &Path, dest: &Path, skip: &[&str]) -> Result<()> {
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

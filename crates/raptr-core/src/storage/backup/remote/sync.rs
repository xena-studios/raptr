//! Moving backups between this computer and a destination: uploading one (only the
//! chunks the destination lacks, manifest last), downloading one, applying the
//! destination's retention and collecting its unused chunks. The caller holds the
//! destination's lock for the server (see [`super::copy`]), so nothing else writes
//! there meanwhile.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use futures_util::future::BoxFuture;
use futures_util::{FutureExt, StreamExt};

use super::repo::Repo;
use crate::protocol::Retention;
use crate::storage::backup::{
    Manifest, ManifestHeader, checked_name, chunks, chunks_dir, is_legacy, manifest_path,
    object_path, read_manifest, retention, store_lock, write_manifest,
};
use crate::storage::paths::Paths;
use crate::{Error, Result};

/// Chunks moved at once.
const CONCURRENCY: usize = 4;

/// Why a backup can't be copied, when it can't.
pub(crate) fn not_copyable() -> Error {
    Error::InvalidState(
        "This backup was made by an older version of Raptr, so it stays on this computer. \
         Backups made from now on can be copied."
            .into(),
    )
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| Error::Other(format!("a background task failed: {e}")))?
}

/// A local backup's manifest, if it can be copied.
pub(crate) async fn copyable(paths: &Paths, id: &str, name: &str) -> Result<Manifest> {
    let name = checked_name(name)?.to_string();
    if is_legacy(&name) {
        return Err(not_copyable());
    }
    let path = manifest_path(paths, id, &name);
    let manifest = blocking(move || {
        if !path.is_file() {
            return Err(Error::InvalidState(
                "That backup isn't on this computer any more.".into(),
            ));
        }
        read_manifest(&path)
    })
    .await?;
    if !manifest.is_chunked() {
        return Err(not_copyable());
    }
    Ok(manifest)
}

/// Uploads a backup: the chunks not in `known` (remote name → size; updated as they
/// go), then its manifest. `progress` gets (bytes done, bytes to send).
pub(crate) async fn upload(
    paths: &Paths,
    id: &str,
    repo: &Repo,
    name: &str,
    known: &mut HashMap<String, u64>,
    progress: &(dyn Fn(u64, u64) + Send + Sync),
) -> Result<()> {
    let manifest = copyable(paths, id, name).await?;
    repo.ensure().await?;
    let dir = chunks_dir(paths, id);
    let mut needed: Vec<(String, String, u64)> = Vec::new();
    for hash in manifest.chunk_set() {
        let remote = repo.remote_name(&hash);
        if known.contains_key(&remote) {
            continue;
        }
        let size = tokio::fs::metadata(object_path(&dir, &hash))
            .await
            .map(|m| m.len())
            .unwrap_or(0);
        needed.push((hash, remote, size));
    }
    let total: u64 = needed.iter().map(|n| n.2).sum();
    let mut done = 0u64;
    progress(0, total);

    let mut uploads = futures_util::stream::iter(needed.into_iter().map(|(hash, remote, size)| {
        let path = chunks::path(&dir, &hash);
        async move {
            let compressed = tokio::fs::read(&path).await.map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    Error::InvalidState(
                        "Part of the backup was deleted on this computer while it was being \
                         copied."
                            .into(),
                    )
                } else {
                    Error::io("read", &path)(e)
                }
            })?;
            let stored = repo.seal(compressed);
            let stored_len = stored.len() as u64;
            repo.put_chunk(&remote, stored).await?;
            Ok::<_, Error>((remote, stored_len, size))
        }
        .boxed()
    }))
    .buffer_unordered(CONCURRENCY);
    while let Some(sent) = uploads.next().await {
        let (remote, stored_len, size) = sent?;
        known.insert(remote, stored_len);
        done += size;
        progress(done, total);
    }
    drop(uploads);
    repo.put_manifest(name, &manifest).await
}

/// Where downloaded chunks wait until they're moved into the store together.
fn staging(paths: &Paths, id: &str, name: &str) -> PathBuf {
    let mut nonce = [0u8; 4];
    getrandom::fill(&mut nonce).expect("random numbers");
    paths
        .backups(id)
        .join("incoming")
        .join(format!("{name}-{}", hex::encode(nonce)))
}

/// Downloads a backup's manifest and, with `with_chunks`, the chunks this computer
/// doesn't have, so it's a local backup too. Returns the manifest.
pub(crate) async fn download(
    paths: &Paths,
    id: &str,
    repo: &Repo,
    name: &str,
    with_chunks: bool,
) -> Result<Manifest> {
    let name = checked_name(name)?.to_string();
    let manifest = repo.get_manifest(&name).await?.ok_or_else(|| {
        Error::InvalidState("That backup isn't at the destination any more.".into())
    })?;
    if !with_chunks {
        return Ok(manifest);
    }
    let dir = chunks_dir(paths, id);
    let stage = staging(paths, id, &name);
    let result = async {
        // A chunk seen here could be collected before the manifest lands (if the only
        // backup using it is deleted meanwhile), so the move re-checks and this repeats.
        for _ in 0..3 {
            let missing: Vec<String> = manifest
                .chunk_set()
                .into_iter()
                .filter(|h| !object_path(&dir, h).is_file())
                .collect();
            let mut fetches = futures_util::stream::iter(missing.into_iter().map(|hash| {
                let stage = stage.clone();
                async move {
                    let compressed = repo.get_chunk(&hash).await?;
                    blocking(move || chunks::put(&stage, &hash, &compressed).map(|_| ())).await
                }
                .boxed()
            }))
            .buffer_unordered(CONCURRENCY);
            while let Some(fetched) = fetches.next().await {
                fetched?;
            }
            drop(fetches);
            let (paths, id, name, stage, manifest) = (
                paths.clone(),
                id.to_string(),
                name.clone(),
                stage.clone(),
                manifest.clone(),
            );
            let complete = blocking(move || settle(&paths, &id, &name, &stage, &manifest)).await?;
            if complete {
                return Ok(());
            }
        }
        Err(Error::Other(
            "the backups on this computer kept changing while downloading; try again".into(),
        ))
    }
    .await;
    let _ = std::fs::remove_dir_all(&stage);
    result.map(|()| manifest)
}

/// Moves staged chunks into the store and writes the manifest, holding the store lock,
/// once every chunk is there. False when some are missing.
fn settle(
    paths: &Paths,
    id: &str,
    name: &str,
    stage: &std::path::Path,
    manifest: &Manifest,
) -> Result<bool> {
    let lock = store_lock(id);
    let _lock = lock.lock().unwrap_or_else(|e| e.into_inner());
    let dir = chunks_dir(paths, id);
    for hash in manifest.chunk_set() {
        let staged = object_path(stage, &hash);
        let dest = object_path(&dir, &hash);
        if staged.is_file() && !dest.is_file() {
            let shard = dest.parent().expect("chunks have a shard folder");
            std::fs::create_dir_all(shard).map_err(Error::io("create folder", shard))?;
            std::fs::rename(&staged, &dest).map_err(Error::io("move", &dest))?;
        }
    }
    if manifest
        .chunk_set()
        .iter()
        .any(|h| !object_path(&dir, h).is_file())
    {
        return Ok(false);
    }
    let path = manifest_path(paths, id, name);
    if !path.is_file() {
        let folder = path.parent().expect("manifests have a folder");
        std::fs::create_dir_all(folder).map_err(Error::io("create folder", folder))?;
        write_manifest(&path, manifest)?;
    }
    Ok(true)
}

/// The backups at the destination with their headers, reading the manifests not in
/// `headers` yet (and dropping ones that are gone).
pub(crate) async fn list(
    repo: &Repo,
    headers: &mut BTreeMap<String, ManifestHeader>,
) -> Result<()> {
    let names: HashSet<String> = repo.snapshots().await?.into_iter().collect();
    headers.retain(|name, _| names.contains(name));
    for name in names {
        if headers.contains_key(&name) {
            continue;
        }
        if let Some(manifest) = repo.get_manifest(&name).await? {
            headers.insert(name, manifest.header());
        }
    }
    Ok(())
}

/// Deletes the destination's automatic backups `keep` doesn't keep, then its unused
/// chunks. Returns the names deleted.
pub(crate) async fn prune(
    repo: &Repo,
    keep: &Retention,
    headers: &mut BTreeMap<String, ManifestHeader>,
    known: &mut HashMap<String, u64>,
) -> Result<Vec<String>> {
    list(repo, headers).await?;
    // Rules that keep nothing would empty the destination: they mean "don't prune".
    if retention::keeps_nothing(keep) {
        return Ok(Vec::new());
    }
    let kept: HashSet<String> = retention::keep(
        headers
            .iter()
            .filter(|(_, h)| h.automatic)
            .map(|(n, h)| (n.as_str(), h.created)),
        keep,
    )
    .into_iter()
    .map(str::to_string)
    .collect();
    let old: Vec<String> = headers
        .iter()
        .filter(|(n, h)| h.automatic && !kept.contains(*n))
        .map(|(n, _)| n.clone())
        .collect();
    for name in &old {
        repo.delete_manifest(name).await?;
        headers.remove(name);
    }
    if !old.is_empty() {
        collect_garbage(repo, known).await?;
    }
    Ok(old)
}

/// Deletes one backup there, and the chunks nothing else uses.
pub(crate) async fn delete(
    repo: &Repo,
    name: &str,
    known: &mut HashMap<String, u64>,
) -> Result<()> {
    let name = checked_name(name)?;
    repo.delete_manifest(name).await?;
    collect_garbage(repo, known).await
}

/// Deletes the chunks no backup there uses. Reads every manifest first; if one can't
/// be read, nothing is deleted. `known` becomes what's there afterwards.
pub(crate) async fn collect_garbage(repo: &Repo, known: &mut HashMap<String, u64>) -> Result<()> {
    let mut used: HashSet<String> = HashSet::new();
    for name in repo.snapshots().await? {
        // Gone since listing (deleted meanwhile): nothing to keep for it.
        if let Some(manifest) = repo.get_manifest(&name).await? {
            used.extend(manifest.chunk_set().iter().map(|h| repo.remote_name(h)));
        }
    }
    let present = repo.chunks().await?;
    let unused: Vec<String> = present
        .keys()
        .filter(|name| !used.contains(*name))
        .cloned()
        .collect();
    let deletes: Vec<BoxFuture<'_, Result<()>>> = unused
        .iter()
        .map(|name| repo.delete_chunk(name).boxed())
        .collect();
    let mut deletes = futures_util::stream::iter(deletes).buffer_unordered(CONCURRENCY);
    while let Some(deleted) = deletes.next().await {
        deleted?;
    }
    drop(deletes);
    *known = present;
    for name in &unused {
        known.remove(name);
    }
    Ok(())
}

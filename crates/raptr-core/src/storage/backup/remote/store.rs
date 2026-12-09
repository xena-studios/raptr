//! Where a destination's files go: a folder, or S3-compatible storage. A small async
//! interface over both: keys are `/`-separated paths relative to the destination's root.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use futures_util::future::BoxFuture;
use futures_util::{FutureExt, StreamExt};
use object_store::path::Path as ObjectPath;
use object_store::{ObjectStore, ObjectStoreExt, PutPayload};

use crate::{Error, Result};

/// One stored object: its key and size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Listed {
    pub key: String,
    pub size: u64,
}

pub(crate) trait Store: Send + Sync {
    /// The object's bytes, or `None` when there's none at `key`.
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>>>;
    /// Writes an object whole (replacing one already there).
    fn put<'a>(&'a self, key: &'a str, data: Vec<u8>) -> BoxFuture<'a, Result<()>>;
    /// Every object under `prefix` (a folder, without the trailing `/`; "" for all).
    fn list<'a>(&'a self, prefix: &'a str) -> BoxFuture<'a, Result<Vec<Listed>>>;
    /// The folders directly under `prefix` ("" for the root), by name.
    fn folders<'a>(&'a self, prefix: &'a str) -> BoxFuture<'a, Result<Vec<String>>>;
    /// Deletes an object; nothing there is fine.
    fn delete<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<()>>;
    fn exists<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<bool>>;
}

fn join(prefix: &str, key: &str) -> String {
    match (prefix.is_empty(), key.is_empty()) {
        (true, _) => key.to_string(),
        (_, true) => prefix.to_string(),
        _ => format!("{prefix}/{key}"),
    }
}

/// A key as a relative path, refusing anything that could leave the root.
fn safe_key(key: &str) -> Result<&str> {
    let ok = !key.starts_with('/')
        && !key.contains('\\')
        && key
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..");
    if ok || key.is_empty() {
        Ok(key)
    } else {
        Err(Error::Other(format!(
            "not a usable name in the backup: {key}"
        )))
    }
}

// A folder ------------------------------------------------------------------------------

/// A folder on this computer (an external drive, a mounted NAS, a synced folder).
pub(crate) struct FolderStore {
    root: PathBuf,
}

impl FolderStore {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    fn path(&self, key: &str) -> Result<PathBuf> {
        Ok(self.root.join(safe_key(key)?))
    }
}

fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T> + Send + 'static,
) -> BoxFuture<'static, Result<T>> {
    async move {
        tokio::task::spawn_blocking(f)
            .await
            .map_err(|e| Error::Other(format!("a background task failed: {e}")))?
    }
    .boxed()
}

impl Store for FolderStore {
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>>> {
        let path = self.path(key);
        blocking(move || {
            let path = path?;
            match std::fs::read(&path) {
                Ok(bytes) => Ok(Some(bytes)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(Error::io("read", &path)(e)),
            }
        })
    }

    fn put<'a>(&'a self, key: &'a str, data: Vec<u8>) -> BoxFuture<'a, Result<()>> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let path = self.path(key);
        blocking(move || {
            let path = path?;
            let parent = path.parent().expect("keys have a parent");
            std::fs::create_dir_all(parent).map_err(Error::io("create folder", parent))?;
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let tmp = parent.join(format!(
                ".{name}.{}-{}.tmp",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            let written = std::fs::File::create(&tmp).and_then(|mut f| {
                std::io::Write::write_all(&mut f, &data).and_then(|()| f.sync_all())
            });
            if let Err(e) = written {
                let _ = std::fs::remove_file(&tmp);
                return Err(Error::io("write", &tmp)(e));
            }
            std::fs::rename(&tmp, &path).map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                Error::io("write", &path)(e)
            })
        })
    }

    fn list<'a>(&'a self, prefix: &'a str) -> BoxFuture<'a, Result<Vec<Listed>>> {
        let (root, start) = (self.root.clone(), self.path(prefix));
        blocking(move || {
            let start = start?;
            if !start.exists() {
                return Ok(Vec::new());
            }
            let mut found = Vec::new();
            for entry in walkdir::WalkDir::new(&start).min_depth(1) {
                let entry = entry.map_err(|e| Error::Other(format!("couldn't read {e}")))?;
                let name = entry.file_name().to_string_lossy();
                if !entry.file_type().is_file() || name.starts_with('.') {
                    continue;
                }
                let rel = entry.path().strip_prefix(&root).expect("under the root");
                found.push(Listed {
                    key: rel.to_string_lossy().replace('\\', "/"),
                    size: entry.metadata().map(|m| m.len()).unwrap_or(0),
                });
            }
            Ok(found)
        })
    }

    fn folders<'a>(&'a self, prefix: &'a str) -> BoxFuture<'a, Result<Vec<String>>> {
        let start = self.path(prefix);
        blocking(move || {
            let start = start?;
            let entries = match std::fs::read_dir(&start) {
                Ok(entries) => entries,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
                Err(e) => return Err(Error::io("read", &start)(e)),
            };
            Ok(entries
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| !n.starts_with('.'))
                .collect())
        })
    }

    fn delete<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<()>> {
        let path = self.path(key);
        // Only a chunk's shard folder is tidied away, never anything higher up (the
        // chosen folder itself must stay even when empty).
        let parts: Vec<&str> = key.split('/').collect();
        let shard = parts.len() == 4 && parts[1] == "chunks";
        blocking(move || {
            let path = path?;
            match std::fs::remove_file(&path) {
                Ok(()) => {
                    // The shard folder goes when it's the last one in it (fails otherwise).
                    if shard && let Some(parent) = path.parent() {
                        let _ = std::fs::remove_dir(parent);
                    }
                    Ok(())
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(Error::io("delete", &path)(e)),
            }
        })
    }

    fn exists<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<bool>> {
        let path = self.path(key);
        blocking(move || Ok(path?.is_file()))
    }
}

// S3 and the like ------------------------------------------------------------------------

/// An [`ObjectStore`] (S3-compatible storage; in tests, one in memory) with everything
/// under `prefix`.
pub(crate) struct ObjectStoreBackend {
    inner: Arc<dyn ObjectStore>,
    prefix: String,
}

impl ObjectStoreBackend {
    pub fn new(inner: Arc<dyn ObjectStore>, prefix: &str) -> Self {
        Self {
            inner,
            prefix: prefix.trim_matches('/').to_string(),
        }
    }

    fn location(&self, key: &str) -> Result<ObjectPath> {
        let full = join(&self.prefix, safe_key(key)?);
        ObjectPath::parse(&full).map_err(|e| Error::Other(format!("not a usable name: {e}")))
    }

    fn prefix_location(&self, prefix: &str) -> Result<Option<ObjectPath>> {
        let full = join(&self.prefix, safe_key(prefix)?);
        if full.is_empty() {
            return Ok(None);
        }
        ObjectPath::parse(&full)
            .map(Some)
            .map_err(|e| Error::Other(format!("not a usable name: {e}")))
    }

    /// A key relative to the prefix.
    fn key_of(&self, location: &ObjectPath) -> String {
        let full = location.as_ref();
        if self.prefix.is_empty() {
            full.to_string()
        } else {
            full.strip_prefix(&self.prefix)
                .map(|rest| rest.trim_start_matches('/'))
                .unwrap_or(full)
                .to_string()
        }
    }
}

impl Store for ObjectStoreBackend {
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>>> {
        async move {
            let location = self.location(key)?;
            match self.inner.get(&location).await {
                Ok(found) => {
                    let bytes = found.bytes().await.map_err(s3_error)?;
                    Ok(Some(bytes.to_vec()))
                }
                Err(object_store::Error::NotFound { .. }) => Ok(None),
                Err(e) => Err(s3_error(e)),
            }
        }
        .boxed()
    }

    fn put<'a>(&'a self, key: &'a str, data: Vec<u8>) -> BoxFuture<'a, Result<()>> {
        async move {
            let location = self.location(key)?;
            self.inner
                .put(&location, PutPayload::from(data))
                .await
                .map_err(s3_error)?;
            Ok(())
        }
        .boxed()
    }

    fn list<'a>(&'a self, prefix: &'a str) -> BoxFuture<'a, Result<Vec<Listed>>> {
        async move {
            let location = self.prefix_location(prefix)?;
            let mut stream = self.inner.list(location.as_ref());
            let mut found = Vec::new();
            while let Some(meta) = stream.next().await {
                let meta = meta.map_err(s3_error)?;
                found.push(Listed {
                    key: self.key_of(&meta.location),
                    size: meta.size,
                });
            }
            Ok(found)
        }
        .boxed()
    }

    fn folders<'a>(&'a self, prefix: &'a str) -> BoxFuture<'a, Result<Vec<String>>> {
        async move {
            let location = self.prefix_location(prefix)?;
            let listed = self
                .inner
                .list_with_delimiter(location.as_ref())
                .await
                .map_err(s3_error)?;
            Ok(listed
                .common_prefixes
                .iter()
                .filter_map(|p| p.filename().map(str::to_string))
                .collect())
        }
        .boxed()
    }

    fn delete<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<()>> {
        async move {
            let location = self.location(key)?;
            match self.inner.delete(&location).await {
                Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
                Err(e) => Err(s3_error(e)),
            }
        }
        .boxed()
    }

    fn exists<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<bool>> {
        async move {
            let location = self.location(key)?;
            match self.inner.head(&location).await {
                Ok(_) => Ok(true),
                Err(object_store::Error::NotFound { .. }) => Ok(false),
                Err(e) => Err(s3_error(e)),
            }
        }
        .boxed()
    }
}

/// An S3 error as a sentence for the user, for the failures people actually hit.
pub(crate) fn s3_error(e: object_store::Error) -> Error {
    Error::InvalidState(s3_message(&e))
}

fn s3_message(e: &object_store::Error) -> String {
    // The service's answer (XML with a <Code>) is somewhere in the chain of sources.
    let mut text = e.to_string();
    let mut source = std::error::Error::source(e);
    while let Some(s) = source {
        text.push_str(" / ");
        text.push_str(&s.to_string());
        source = s.source();
    }
    let has = |needle: &str| text.contains(needle);
    if has("SignatureDoesNotMatch") || has("InvalidAccessKeyId") || has("InvalidToken") {
        "The storage service didn't accept these keys. Check the access key ID and the secret \
         key (copy them again; they're easy to cut short)."
            .into()
    } else if has("NoSuchBucket") {
        "There's no bucket by that name here. Check the bucket's name, and that the endpoint \
         is in the bucket's region."
            .into()
    } else if has("AccessDenied")
        || has("status code: 403")
        || matches!(
            e,
            object_store::Error::PermissionDenied { .. }
                | object_store::Error::Unauthenticated { .. }
        )
    {
        "The keys work, but aren't allowed to read and write in this bucket. Give them read, \
         write and delete access to it (and listing)."
            .into()
    } else if has("AuthorizationHeaderMalformed") || has("region") && has("wrong") {
        "The region doesn't match the bucket's. Check the region (or leave it out so Raptr \
         works it out from the endpoint)."
            .into()
    } else if has("error sending request")
        || has("dns error")
        || has("Connect")
        || has("connect")
        || has("timed out")
        || has("Timeout")
    {
        "Raptr couldn't reach the storage service. Check the endpoint's address and your \
         internet connection."
            .into()
    } else {
        format!("The storage service said: {}", e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_cant_escape() {
        assert!(safe_key("a/b").is_ok());
        assert!(safe_key("").is_ok());
        assert!(safe_key("../x").is_err());
        assert!(safe_key("/x").is_err());
        assert!(safe_key("a//b").is_err());
        assert!(safe_key("a\\b").is_err());
    }

    async fn round_trip(store: &dyn Store) {
        assert_eq!(store.get("s/repo.json").await.unwrap(), None);
        assert!(!store.exists("s/repo.json").await.unwrap());
        store.put("s/repo.json", b"{}".to_vec()).await.unwrap();
        store.put("s/chunks/ab/abc", b"x".to_vec()).await.unwrap();
        store.put("t/repo.json", b"{}".to_vec()).await.unwrap();
        assert!(store.exists("s/repo.json").await.unwrap());
        assert_eq!(
            store.get("s/repo.json").await.unwrap().as_deref(),
            Some(&b"{}"[..])
        );
        let mut keys: Vec<String> = store
            .list("s")
            .await
            .unwrap()
            .into_iter()
            .map(|l| l.key)
            .collect();
        keys.sort();
        assert_eq!(keys, ["s/chunks/ab/abc", "s/repo.json"]);
        let mut folders = store.folders("").await.unwrap();
        folders.sort();
        assert_eq!(folders, ["s", "t"]);
        store.delete("s/chunks/ab/abc").await.unwrap();
        store.delete("s/chunks/ab/abc").await.unwrap();
        assert_eq!(store.list("s/chunks").await.unwrap(), []);
    }

    #[tokio::test]
    async fn folder_and_object_stores_agree() {
        let dir = tempfile::tempdir().unwrap();
        round_trip(&FolderStore::new(dir.path().to_path_buf())).await;
        let memory = Arc::new(object_store::memory::InMemory::new());
        round_trip(&ObjectStoreBackend::new(memory, "raptr")).await;
    }
}

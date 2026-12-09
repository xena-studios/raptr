//! One server's backups at a destination:
//!
//! ```text
//! <root>/<server-id>/repo.json
//! <root>/<server-id>/snapshots/<name>.json      the manifest, zstd (and encrypted)
//! <root>/<server-id>/chunks/<2 hex>/<name>      a chunk, zstd (and encrypted)
//! ```
//!
//! A chunk's name is its BLAKE3 hash, or on an encrypted destination a keyed hash of
//! it. Manifests list plaintext hashes either way (they're encrypted there too).

use std::collections::HashMap;
use std::sync::Arc;

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

use super::crypto::Key;
use super::store::Store;
use crate::storage::backup::{Manifest, ZSTD_LEVEL, checked_name, is_hash};
use crate::{Error, Result};

pub(crate) const REPO_FILE: &str = "repo.json";

/// `repo.json`: says what the folder is.
#[derive(Debug, Serialize, Deserialize)]
struct RepoFile {
    format: String,
    version: u32,
    server: String,
    encrypted: bool,
    created: DateTime<Local>,
}

pub(crate) struct Repo {
    pub store: Arc<dyn Store>,
    /// The server's id: the folder at the destination.
    pub server: String,
    pub key: Option<Key>,
}

impl Repo {
    pub fn new(store: Arc<dyn Store>, server: &str, key: Option<Key>) -> Self {
        Self {
            store,
            server: server.to_string(),
            key,
        }
    }

    fn key_of(&self, rest: &str) -> String {
        format!("{}/{rest}", self.server)
    }

    /// The chunk's name at the destination.
    pub fn remote_name(&self, hash: &str) -> String {
        match &self.key {
            Some(key) => key.chunk_name(hash),
            None => hash.to_string(),
        }
    }

    pub fn chunk_key(&self, remote_name: &str) -> String {
        self.key_of(&format!("chunks/{}/{remote_name}", &remote_name[..2]))
    }

    fn manifest_key(&self, name: &str) -> String {
        self.key_of(&format!("snapshots/{name}.json"))
    }

    /// Compressed bytes as stored at the destination.
    pub fn seal(&self, compressed: Vec<u8>) -> Vec<u8> {
        match &self.key {
            Some(key) => key.seal(&compressed),
            None => compressed,
        }
    }

    /// Back to compressed bytes.
    pub fn open(&self, stored: Vec<u8>) -> Result<Vec<u8>> {
        match &self.key {
            Some(key) => key.open(&stored),
            None => Ok(stored),
        }
    }

    /// Writes `repo.json` if it isn't there, and checks it matches when it is.
    pub async fn ensure(&self) -> Result<()> {
        let key = self.key_of(REPO_FILE);
        match self.store.get(&key).await? {
            Some(bytes) => {
                let file: RepoFile = serde_json::from_slice(&bytes)
                    .map_err(|_| Error::Other(format!("{key} at the destination is damaged")))?;
                if file.encrypted != self.key.is_some() {
                    return Err(Error::InvalidState(if file.encrypted {
                        "This server's backups there are encrypted, but this destination isn't \
                         set up with a password. Add it again with the password."
                            .into()
                    } else {
                        "This server's backups there aren't encrypted, but this destination is. \
                         Use another folder or prefix for encrypted backups."
                            .into()
                    }));
                }
                Ok(())
            }
            None => {
                let file = RepoFile {
                    format: "raptr-backups".into(),
                    version: 1,
                    server: self.server.clone(),
                    encrypted: self.key.is_some(),
                    created: Local::now(),
                };
                let json = serde_json::to_vec_pretty(&file).expect("serializes");
                self.store.put(&key, json).await
            }
        }
    }

    pub async fn put_manifest(&self, name: &str, manifest: &Manifest) -> Result<()> {
        let json = serde_json::to_vec(manifest).expect("manifests serialize");
        let compressed =
            zstd::bulk::compress(&json, ZSTD_LEVEL).map_err(|e| Error::Other(e.to_string()))?;
        self.store
            .put(&self.manifest_key(name), self.seal(compressed))
            .await
    }

    pub async fn get_manifest(&self, name: &str) -> Result<Option<Manifest>> {
        let Some(stored) = self.store.get(&self.manifest_key(name)).await? else {
            return Ok(None);
        };
        let compressed = self.open(stored)?;
        let json = zstd::stream::decode_all(&compressed[..])
            .map_err(|e| Error::Other(format!("a backup at the destination is damaged: {e}")))?;
        let manifest: Manifest = serde_json::from_slice(&json)
            .map_err(|e| Error::Other(format!("a backup at the destination is damaged: {e}")))?;
        if !manifest.is_chunked() {
            return Err(Error::Other(
                "a backup at the destination is damaged: it lists files without their content"
                    .into(),
            ));
        }
        Ok(Some(manifest))
    }

    pub async fn delete_manifest(&self, name: &str) -> Result<()> {
        self.store.delete(&self.manifest_key(name)).await
    }

    /// The backups there, by name.
    pub async fn snapshots(&self) -> Result<Vec<String>> {
        let listed = self.store.list(&self.key_of("snapshots")).await?;
        Ok(listed
            .into_iter()
            .filter_map(|l| {
                let file = l.key.rsplit('/').next()?;
                let name = file.strip_suffix(".json")?;
                checked_name(name).ok().map(str::to_string)
            })
            .collect())
    }

    /// The chunks there: remote name → stored size.
    pub async fn chunks(&self) -> Result<HashMap<String, u64>> {
        let listed = self.store.list(&self.key_of("chunks")).await?;
        Ok(listed
            .into_iter()
            .filter_map(|l| {
                let name = l.key.rsplit('/').next()?;
                is_hash(name).then(|| (name.to_string(), l.size))
            })
            .collect())
    }

    pub async fn put_chunk(&self, remote_name: &str, stored: Vec<u8>) -> Result<()> {
        self.store.put(&self.chunk_key(remote_name), stored).await
    }

    /// A chunk's compressed bytes (decrypted), checked against its hash.
    pub async fn get_chunk(&self, hash: &str) -> Result<Vec<u8>> {
        let remote = self.remote_name(hash);
        let stored = self
            .store
            .get(&self.chunk_key(&remote))
            .await?
            .ok_or_else(|| {
                Error::Other(
                    "the backup at the destination is damaged: a piece of it is missing".into(),
                )
            })?;
        let compressed = self.open(stored)?;
        crate::storage::backup::chunks::unpack(hash, &compressed)?;
        Ok(compressed)
    }

    pub async fn delete_chunk(&self, remote_name: &str) -> Result<()> {
        self.store.delete(&self.chunk_key(remote_name)).await
    }

    /// Deletes everything of this server's there.
    pub async fn delete_all(&self) -> Result<()> {
        // Manifests first, so a half-finished delete never leaves backups whose chunks
        // are gone; repo.json last.
        for name in self.snapshots().await? {
            self.delete_manifest(&name).await?;
        }
        for listed in self.store.list(&self.server).await? {
            if !listed.key.ends_with(REPO_FILE) {
                self.store.delete(&listed.key).await?;
            }
        }
        self.store.delete(&self.key_of(REPO_FILE)).await
    }
}

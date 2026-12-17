//! One server's backups at a destination, in a folder of the computer that made them,
//! so computers sharing a destination never prune or delete each other's backups:
//!
//! ```text
//! <root>/<machine-id>/<server-id>/repo.json
//! <root>/<machine-id>/<server-id>/snapshots/<name>.json   the manifest, zstd (and encrypted)
//! <root>/<machine-id>/<server-id>/chunks/<2 hex>/<name>   a chunk, zstd (and encrypted)
//! ```
//!
//! The machine id is this data folder's own ([`machine_id`]). A chunk's name is its
//! BLAKE3 hash, or on an encrypted destination a keyed hash of it. Manifests list
//! plaintext hashes either way (they're encrypted there too).

use std::collections::HashMap;
use std::sync::Arc;

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

use super::crypto::Key;
use super::store::Store;
use crate::storage::backup::{Manifest, ZSTD_LEVEL, checked_name, is_hash};
use crate::{Error, Result};

pub(crate) const REPO_FILE: &str = "repo.json";

/// The `repo.json` version this one writes and understands.
const REPO_VERSION: u32 = 1;

/// The file in the data folder holding this computer's id at destinations.
const MACHINE_ID_FILE: &str = "machine-id";

/// This computer's id at destinations: random, made once and kept in the data folder
/// (`machine-id`). Its backups there live under it, and it only ever prunes or deletes
/// what's under it.
pub(crate) fn machine_id(paths: &crate::storage::paths::Paths) -> Result<String> {
    static CACHE: std::sync::Mutex<Option<(std::path::PathBuf, String)>> =
        std::sync::Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((root, id)) = cache.as_ref()
        && root == paths.root()
    {
        return Ok(id.clone());
    }
    let path = paths.root().join(MACHINE_ID_FILE);
    let id = match read_machine_id(&path)? {
        Some(id) => id,
        None => {
            let mut bytes = [0u8; 8];
            getrandom::fill(&mut bytes).expect("the system has a random number source");
            let id = hex::encode(bytes);
            std::fs::create_dir_all(paths.root())
                .map_err(Error::io("create folder", paths.root()))?;
            // Written whole beside it, then linked into place only if it still isn't
            // there: two processes starting at once agree on one id.
            let tmp = path.with_file_name(format!(".{MACHINE_ID_FILE}.{id}.tmp"));
            crate::storage::store::write_atomic(&tmp, format!("{id}\n").as_bytes())?;
            let linked = std::fs::hard_link(&tmp, &path);
            let _ = std::fs::remove_file(&tmp);
            match linked {
                Ok(()) => id,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => read_machine_id(&path)?
                    .ok_or_else(|| Error::Other("the machine id disappeared".into()))?,
                Err(e) => return Err(Error::io("create", &path)(e)),
            }
        }
    };
    *cache = Some((paths.root().to_path_buf(), id.clone()));
    Ok(id)
}

fn read_machine_id(path: &std::path::Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) if is_machine_id(text.trim()) => Ok(Some(text.trim().to_string())),
        Ok(_) => Err(Error::Other(format!(
            "{} is damaged, so Raptr can't tell which backups at destinations are this \
             computer's. Delete it to start a new set of backups there.",
            path.display()
        ))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::io("read", path)(e)),
    }
}

/// 16 lowercase hex digits.
pub(crate) fn is_machine_id(text: &str) -> bool {
    text.len() == 16 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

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
    /// The folder at the destination: `<machine-id>/<server-id>`.
    pub folder: String,
    /// The server's id.
    pub server: String,
    pub key: Option<Key>,
}

impl Repo {
    /// The backups of `server` made by the computer `machine`.
    pub fn new(store: Arc<dyn Store>, machine: &str, server: &str, key: Option<Key>) -> Self {
        Self {
            store,
            folder: format!("{machine}/{server}"),
            server: server.to_string(),
            key,
        }
    }

    fn key_of(&self, rest: &str) -> String {
        format!("{}/{rest}", self.folder)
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
                if file.format != "raptr-backups" {
                    return Err(Error::Other(format!(
                        "{key} at the destination isn't Raptr's"
                    )));
                }
                if file.version > REPO_VERSION {
                    return Err(Error::InvalidState(
                        "This server's backups there were made by a newer version of Raptr. \
                         Update Raptr to copy to them."
                            .into(),
                    ));
                }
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
                    version: REPO_VERSION,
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
        crate::storage::backup::check_version(manifest.version)?;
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
        for listed in self.store.list(&self.folder).await? {
            if !listed.key.ends_with(REPO_FILE) {
                self.store.delete(&listed.key).await?;
            }
        }
        self.store.delete(&self.key_of(REPO_FILE)).await
    }
}

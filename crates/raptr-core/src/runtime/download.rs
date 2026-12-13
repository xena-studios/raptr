use std::path::Path;

use futures_util::StreamExt;
use sha2::{Digest, Sha256};

/// What a download is checked against, when the source publishes a hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checksum {
    Sha512(String),
    Sha256(String),
    Sha1(String),
    Md5(String),
}

enum Hasher {
    Sha512(sha2::Sha512),
    Sha256(Sha256),
    Sha1(sha1::Sha1),
    Md5(md5::Md5),
    None,
}

impl Hasher {
    fn for_checksum(c: Option<&Checksum>) -> Self {
        match c {
            Some(Checksum::Sha512(_)) => Hasher::Sha512(sha2::Sha512::new()),
            Some(Checksum::Sha256(_)) => Hasher::Sha256(Sha256::new()),
            Some(Checksum::Sha1(_)) => Hasher::Sha1(sha1::Sha1::new()),
            Some(Checksum::Md5(_)) => Hasher::Md5(md5::Md5::new()),
            None => Hasher::None,
        }
    }

    fn update(&mut self, data: &[u8]) {
        match self {
            Hasher::Sha512(h) => h.update(data),
            Hasher::Sha256(h) => h.update(data),
            Hasher::Sha1(h) => h.update(data),
            Hasher::Md5(h) => h.update(data),
            Hasher::None => {}
        }
    }

    fn finish(self) -> Option<String> {
        match self {
            Hasher::Sha512(h) => Some(hex::encode(h.finalize())),
            Hasher::Sha256(h) => Some(hex::encode(h.finalize())),
            Hasher::Sha1(h) => Some(hex::encode(h.finalize())),
            Hasher::Md5(h) => Some(hex::encode(h.finalize())),
            Hasher::None => None,
        }
    }
}
use tokio::io::AsyncWriteExt;

use crate::{Error, Result};

/// One async lock per key, so parallel installs of the same runtime (every autostart
/// server wanting Java 21) download it once instead of corrupting each other's temp files.
pub(crate) fn lock_for(key: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    static LOCKS: Mutex<Option<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = Mutex::new(None);
    LOCKS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .entry(key.to_string())
        .or_default()
        .clone()
}

/// Progress of a download, for "Downloading Java 21 (48 of 52 MB)".
#[derive(Debug, Clone, Copy)]
pub struct Progress {
    pub done: u64,
    pub total: Option<u64>,
}

/// Downloads `url` to `dest`, checking it against `checksum` when given.
///
/// Writes to `dest.part` first and renames on success, so a half-finished download
/// never looks complete.
pub async fn download(
    http: &reqwest::Client,
    url: &str,
    checksum: Option<&Checksum>,
    dest: &Path,
    mut on_progress: impl FnMut(Progress),
) -> Result<()> {
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(Error::io("create folder", parent))?;
    }
    // Appended to the whole name: `a.json` and `a.toml` must not share a `.part` file.
    let mut part_name = dest.as_os_str().to_owned();
    part_name.push(".part");
    let part = std::path::PathBuf::from(part_name);
    let response = http.get(url).send().await?.error_for_status()?;
    let total = response.content_length();
    // However it fails, the half-written `.part` goes.
    let written = async {
        // A new file only: never write through something already there (a symlink).
        let _ = tokio::fs::remove_file(&part).await;
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part)
            .await
            .map_err(Error::io("create", &part))?;
        let mut hasher = Hasher::for_checksum(checksum);
        let mut done = 0u64;
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            hasher.update(&chunk);
            file.write_all(&chunk)
                .await
                .map_err(Error::io("write", &part))?;
            done += chunk.len() as u64;
            on_progress(Progress { done, total });
        }
        file.flush().await.map_err(Error::io("write", &part))?;
        drop(file);

        if let (
            Some(actual),
            Some(
                Checksum::Sha512(expected)
                | Checksum::Sha256(expected)
                | Checksum::Sha1(expected)
                | Checksum::Md5(expected),
            ),
        ) = (hasher.finish(), checksum)
            && !actual.eq_ignore_ascii_case(expected.trim())
        {
            return Err(Error::Checksum(url.to_string()));
        }
        Ok(())
    }
    .await;
    if let Err(e) = written {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(e);
    }
    tokio::fs::rename(&part, dest)
        .await
        .map_err(Error::io("move", dest))?;
    Ok(())
}

/// [`download`] into the server folder `root`: `dest`'s folder is made there and must
/// really be inside it, so a symlinked folder the server planted can't send the file
/// elsewhere. (The file itself is renamed into place, which replaces a symlink rather
/// than writing through it.)
pub async fn download_inside(
    http: &reqwest::Client,
    url: &str,
    checksum: Option<&Checksum>,
    root: &Path,
    dest: &Path,
    on_progress: impl FnMut(Progress),
) -> Result<()> {
    let real_root = root.canonicalize().map_err(Error::io("open", root))?;
    crate::storage::files::make_dir_inside(&real_root, dest.parent().unwrap_or(root))?;
    download(http, url, checksum, dest, on_progress).await
}

/// Throttles progress reports to whole-percent (or whole-MB) steps.
pub(crate) struct ProgressGate {
    last: Option<u64>,
    last_message: String,
}

impl ProgressGate {
    pub fn new() -> Self {
        Self {
            last: None,
            last_message: String::new(),
        }
    }

    /// Returns a message when progress moved enough to be worth printing.
    pub fn step(&mut self, label: &str, p: Progress) -> Option<String> {
        const MB: u64 = 1024 * 1024;
        let bucket = match p.total {
            Some(total) if total > 0 => p.done * 10 / total, // every 10%
            _ => p.done / (5 * MB),
        };
        if self.last == Some(bucket) {
            return None;
        }
        self.last = Some(bucket);
        let message = match p.total {
            Some(total) => format!("{label}: {} of {} MB", p.done / MB, total.div_ceil(MB)),
            None => format!("{label}: {} MB", p.done / MB),
        };
        if message == self.last_message {
            return None;
        }
        self.last_message = message.clone();
        Some(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_lock_per_key() {
        assert!(std::sync::Arc::ptr_eq(
            &lock_for("java-21"),
            &lock_for("java-21")
        ));
        assert!(!std::sync::Arc::ptr_eq(
            &lock_for("java-21"),
            &lock_for("java-17")
        ));
    }
}

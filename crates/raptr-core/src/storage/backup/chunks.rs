//! Chunks: files cut into pieces at content-defined boundaries (FastCDC 2020), each
//! named by its BLAKE3 hash and stored once, zstd-compressed.
//!
//! Cut points depend on the bytes around them, not on offsets, so changing the middle
//! of a file only changes the chunks around the change; the rest keep their names and
//! aren't stored again.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{Error, Result};

use super::{ZSTD_LEVEL, object_path};

pub(super) const MIN_SIZE: usize = 128 * 1024;
pub(super) const AVG_SIZE: usize = 512 * 1024;
pub(super) const MAX_SIZE: usize = 2 * 1024 * 1024;

/// A chunk's name: its content's BLAKE3 hash in hex.
pub(super) fn hash(data: &[u8]) -> String {
    blake3::hash(data).to_hex().to_string()
}

/// Cuts a file into chunks and stores the ones `dir` doesn't have yet. Returns the
/// chunk names in order, the file's size and how many compressed bytes were added.
pub(super) fn store_file(path: &Path, dir: &Path) -> Result<(Vec<String>, u64, u64)> {
    let file = File::open(path).map_err(Error::io("read", path))?;
    let mut names = Vec::new();
    let (mut size, mut added) = (0u64, 0u64);
    for chunk in fastcdc::v2020::StreamCDC::new(file, MIN_SIZE, AVG_SIZE, MAX_SIZE) {
        let chunk = chunk.map_err(|e| match e {
            fastcdc::v2020::Error::IoError(e) => Error::io("read", path)(e),
            other => Error::Other(format!("couldn't read {}: {other}", path.display())),
        })?;
        let name = hash(&chunk.data);
        size += chunk.data.len() as u64;
        if !object_path(dir, &name).is_file() {
            let compressed = zstd::bulk::compress(&chunk.data, ZSTD_LEVEL)
                .map_err(Error::io("compress", path))?;
            if put(dir, &name, &compressed)? {
                added += compressed.len() as u64;
            }
        }
        names.push(name);
    }
    Ok((names, size, added))
}

/// Stores a chunk's compressed bytes as `<dir>/<shard>/<name>`, through a temporary
/// file. False when it was already there.
pub(super) fn put(dir: &Path, name: &str, compressed: &[u8]) -> Result<bool> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dest = object_path(dir, name);
    if dest.is_file() {
        return Ok(false);
    }
    let shard = dest.parent().expect("chunks have a shard folder");
    std::fs::create_dir_all(shard).map_err(Error::io("create folder", shard))?;
    let tmp = shard.join(format!(
        ".{name}.{}-{}.tmp",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let written =
        File::create(&tmp).and_then(|mut f| f.write_all(compressed).and_then(|()| f.sync_all()));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(Error::io("write", &tmp)(e));
    }
    std::fs::rename(&tmp, &dest).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        Error::io("move", &dest)(e)
    })?;
    Ok(true)
}

pub(super) fn path(dir: &Path, name: &str) -> PathBuf {
    object_path(dir, name)
}

/// A stored chunk's compressed bytes.
pub(super) fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    let path = object_path(dir, name);
    std::fs::read(&path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => {
            Error::Other("the backup is damaged: a piece of it is missing".into())
        }
        _ => Error::io("read", &path)(e),
    })
}

/// Decompresses a chunk and checks it's the content its name says.
pub(super) fn unpack(name: &str, compressed: &[u8]) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    zstd::stream::Decoder::new(compressed)
        .and_then(|mut d| d.read_to_end(&mut data))
        .map_err(|e| Error::Other(format!("the backup is damaged: {e}")))?;
    if hash(&data) != name {
        return Err(Error::Other(
            "the backup is damaged: a piece of it doesn't match its checksum".into(),
        ));
    }
    Ok(data)
}

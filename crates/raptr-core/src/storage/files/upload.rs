//! Files sent in chunks, for a machine that can't read a path on the sender's computer:
//! uploads into a server's folder or the engine's staging folder (an archive to import),
//! and downloads read a piece at a time.
//!
//! An upload is written to `tmp/upload-<id>.part` in the data folder, in order. A chunk
//! may repeat bytes already received (a retry after a broken connection), which are
//! skipped. At the end its size and SHA-256 are checked and it's renamed into place,
//! which swaps out (never writes through) a symlink there. An upload with no chunk for
//! [`IDLE`] is dropped. Half-finished ones left by a crash (`*.part`) and staged files
//! (`tmp/staged-<id>/`) are removed when Raptr starts, and staged files after a day.

use std::collections::HashMap;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use sha2::{Digest as _, Sha256};

use crate::protocol::CHUNK_BYTES;
use crate::storage::paths::Paths;
use crate::{Error, Result};

/// An upload with no chunk for this long is dropped.
pub const IDLE: Duration = Duration::from_secs(10 * 60);
/// At most this many uploads at once.
pub const MAX_OPEN: usize = 16;
/// Staged files are removed after this long.
pub const STAGED_KEEP: Duration = Duration::from_secs(24 * 60 * 60);
/// The biggest upload taken.
pub const MAX_SIZE: u64 = 256 * 1024 * 1024 * 1024;
/// Room kept free on the disk beyond an upload's size.
pub const FREE_MARGIN: u64 = 512 * 1024 * 1024;

/// Where a finished upload goes.
#[derive(Debug, Clone)]
enum Target {
    /// A file in a server's folder.
    Server { id: String, rel: String },
    /// The engine's staging folder.
    Staged { path: PathBuf },
}

#[derive(Debug)]
struct Upload {
    /// Who began it: only they may send its chunks, finish or stop it.
    owner: String,
    target: Target,
    temp: PathBuf,
    size: u64,
    received: u64,
    overwrite: bool,
    touched: Instant,
}

/// The uploads in progress. Each has its own lock, so writing one upload's chunk never
/// holds up another's.
#[derive(Debug, Default)]
pub struct Uploads {
    open: Mutex<HashMap<String, Arc<Mutex<Upload>>>>,
}

fn new_id() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("the system has a random number source");
    hex::encode(bytes)
}

fn gone() -> Error {
    Error::InvalidState(
        "That upload isn't going on (it finished, was stopped, or waited too long). Start it again."
            .into(),
    )
}

/// Refuses replacing a file unless asked to, and anything that isn't a plain file.
fn check_dest(dest: &Path, overwrite: bool) -> Result<()> {
    match std::fs::symlink_metadata(dest) {
        Ok(meta) if meta.is_dir() => Err(Error::InvalidState("There's a folder there.".into())),
        Ok(_) if !overwrite => Err(Error::InvalidState(
            "There's already a file there. Upload again to replace it.".into(),
        )),
        _ => Ok(()),
    }
}

/// Refuses an upload too big for the limit or for the disk it's written to.
fn check_room(paths: &Paths, size: u64) -> Result<()> {
    if size > MAX_SIZE {
        return Err(Error::InvalidState(format!(
            "That's too big to upload (the most is {} GB).",
            MAX_SIZE / (1024 * 1024 * 1024)
        )));
    }
    if let Some(free) = crate::server::tools::free_space(&paths.temp())
        && free < size.saturating_add(FREE_MARGIN)
    {
        return Err(Error::InvalidState(format!(
            "There isn't room for that on this machine: it needs {} MB and {} MB are free.",
            size.saturating_add(FREE_MARGIN) / (1024 * 1024),
            free / (1024 * 1024)
        )));
    }
    Ok(())
}

impl Uploads {
    fn start(
        &self,
        paths: &Paths,
        owner: &str,
        target: Target,
        size: u64,
        overwrite: bool,
    ) -> Result<String> {
        self.sweep(paths);
        std::fs::create_dir_all(paths.temp()).map_err(Error::io("create folder", paths.temp()))?;
        check_room(paths, size)?;
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        if open.len() >= MAX_OPEN {
            return Err(Error::InvalidState(
                "Too many uploads at once. Wait for one to finish.".into(),
            ));
        }
        let id = new_id();
        let temp = paths.temp().join(format!("upload-{id}.part"));
        std::fs::File::create(&temp).map_err(Error::io("create", &temp))?;
        open.insert(
            id.clone(),
            Arc::new(Mutex::new(Upload {
                owner: owner.to_string(),
                target,
                temp,
                size,
                received: 0,
                overwrite,
                touched: Instant::now(),
            })),
        );
        Ok(id)
    }

    /// The upload `owner` began with this id.
    fn get(&self, owner: &str, upload: &str) -> Result<Arc<Mutex<Upload>>> {
        let open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        let up = open.get(upload).ok_or_else(gone)?;
        // Someone else's upload reads as no upload: ids aren't a way to find others'.
        if up.lock().unwrap_or_else(|e| e.into_inner()).owner != owner {
            return Err(gone());
        }
        Ok(up.clone())
    }

    /// Starts an upload of `size` bytes to `rel` in server `id`'s folder. Returns its id.
    pub fn begin(
        &self,
        paths: &Paths,
        owner: &str,
        id: &str,
        rel: &str,
        size: u64,
        overwrite: bool,
    ) -> Result<String> {
        if rel.trim_matches(['/', '.', ' ']).is_empty() {
            return Err(Error::InvalidState("Say where the file goes.".into()));
        }
        let dest = super::resolve(paths, id, rel)?;
        super::not_settings(paths, id, &dest)?;
        check_dest(&dest, overwrite)?;
        let target = Target::Server {
            id: id.to_string(),
            rel: rel.to_string(),
        };
        self.start(paths, owner, target, size, overwrite)
    }

    /// Starts an upload of a file called `name` to the staging folder. Returns its id
    /// and the absolute path it will have.
    pub fn begin_staged(
        &self,
        paths: &Paths,
        owner: &str,
        name: &str,
        size: u64,
    ) -> Result<(String, PathBuf)> {
        let name = super::check_name(name)?;
        let folder = paths.temp().join(format!("staged-{}", new_id()));
        let path = super::join_inside(&folder, name)?;
        let id = self.start(
            paths,
            owner,
            Target::Staged { path: path.clone() },
            size,
            false,
        )?;
        Ok((id, path))
    }

    /// Writes `bytes` at `offset`. Bytes before what's already arrived are skipped.
    /// Returns how much has arrived.
    pub fn chunk(&self, owner: &str, upload: &str, offset: u64, bytes: &[u8]) -> Result<u64> {
        if bytes.len() as u64 > CHUNK_BYTES {
            return Err(Error::InvalidState(format!(
                "A chunk holds at most {CHUNK_BYTES} bytes."
            )));
        }
        let up = self.get(owner, upload)?;
        let mut up = up.lock().unwrap_or_else(|e| e.into_inner());
        up.touched = Instant::now();
        if offset > up.received {
            return Err(Error::InvalidState(format!(
                "That chunk starts at {offset}, but only {} bytes have arrived: send from there.",
                up.received
            )));
        }
        let skip = (up.received - offset).min(bytes.len() as u64) as usize;
        let new = &bytes[skip..];
        if new.is_empty() {
            return Ok(up.received);
        }
        if up.received + new.len() as u64 > up.size {
            return Err(Error::InvalidState(format!(
                "That's more than the {} bytes this upload said it has.",
                up.size
            )));
        }
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open(&up.temp)
            .map_err(Error::io("open", &up.temp))?;
        file.seek(SeekFrom::Start(up.received))
            .and_then(|_| file.write_all(new))
            .map_err(Error::io("write", &up.temp))?;
        up.received += new.len() as u64;
        Ok(up.received)
    }

    /// Finishes an upload: checks its size and SHA-256 and puts it in place. Returns
    /// where it is: relative to the server's folder, or a staged file's absolute path.
    pub fn end(&self, paths: &Paths, owner: &str, upload: &str, sha256: &str) -> Result<String> {
        let up = self.get(owner, upload)?;
        {
            let up = up.lock().unwrap_or_else(|e| e.into_inner());
            if up.received != up.size {
                return Err(Error::InvalidState(format!(
                    "Only {} of {} bytes have arrived.",
                    up.received, up.size
                )));
            }
        }
        // Gone from the list before it's checked, so no chunk can land meanwhile.
        if self
            .open
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(upload)
            .is_none()
        {
            return Err(gone());
        }
        let up = up.lock().unwrap_or_else(|e| e.into_inner());
        let result = finish(paths, &up, sha256);
        let _ = std::fs::remove_file(&up.temp);
        result
    }

    /// Stops an upload and throws away what arrived; false if there was none.
    pub fn abort(&self, owner: &str, upload: &str) -> bool {
        if self.get(owner, upload).is_err() {
            return false;
        }
        let up = self
            .open
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(upload);
        match up {
            Some(up) => {
                let temp = up.lock().unwrap_or_else(|e| e.into_inner()).temp.clone();
                let _ = std::fs::remove_file(&temp);
                true
            }
            None => false,
        }
    }

    /// Drops uploads idle longer than [`IDLE`], and staged files older than
    /// [`STAGED_KEEP`].
    pub fn sweep(&self, paths: &Paths) {
        self.sweep_older(paths, IDLE, STAGED_KEEP);
    }

    fn sweep_older(&self, paths: &Paths, idle: Duration, staged: Duration) {
        let stale: Vec<PathBuf> = {
            let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
            // An upload whose chunk is being written right now isn't idle.
            let ids: Vec<String> = open
                .iter()
                .filter(|(_, u)| u.try_lock().is_ok_and(|u| u.touched.elapsed() >= idle))
                .map(|(id, _)| id.clone())
                .collect();
            ids.iter()
                .filter_map(|id| open.remove(id))
                .map(|u| u.lock().unwrap_or_else(|e| e.into_inner()).temp.clone())
                .collect()
        };
        for temp in stale {
            let _ = std::fs::remove_file(&temp);
        }
        let Ok(entries) = std::fs::read_dir(paths.temp()) else {
            return;
        };
        for entry in entries.flatten() {
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| SystemTime::now().duration_since(t).ok())
                .is_some_and(|age| age >= staged);
            if old && entry.file_name().to_string_lossy().starts_with("staged-") {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }

    #[cfg(test)]
    fn received(&self, upload: &str) -> Option<u64> {
        let open = self.open.lock().unwrap();
        open.get(upload).map(|u| u.lock().unwrap().received)
    }
}

/// Whether `path` is a staged upload (`tmp/staged-<id>/<name>` in this data folder).
pub fn is_staged(paths: &Paths, path: &Path) -> bool {
    let (Ok(path), Ok(temp)) = (path.canonicalize(), paths.temp().canonicalize()) else {
        return false;
    };
    path.parent()
        .filter(|folder| folder.parent() == Some(temp.as_path()))
        .and_then(|folder| folder.file_name())
        .is_some_and(|n| n.to_string_lossy().starts_with("staged-"))
}

/// A new place in the staging folder for a file called `name` that the engine makes
/// (an export, to download in pieces): `tmp/staged-<id>/<name>`, removed after a day
/// like staged uploads. Returns its path and how [`download_staged`] names it.
pub fn new_staged(paths: &Paths, name: &str) -> Result<(PathBuf, String)> {
    let name = super::check_name(name)?;
    let folder_name = format!("staged-{}", new_id());
    let folder = paths.temp().join(&folder_name);
    std::fs::create_dir_all(&folder).map_err(Error::io("create folder", &folder))?;
    let path = super::join_inside(&folder, name)?;
    Ok((path, format!("{folder_name}/{name}")))
}

/// The file [`new_staged`] called `reference` ("staged-<id>/<name>"), if it's there.
fn staged_file(paths: &Paths, reference: &str) -> Result<PathBuf> {
    let missing = || {
        Error::InvalidState(
            "That export isn't there any more (exports are kept for a day). Export it again."
                .into(),
        )
    };
    let (folder, name) = reference.split_once('/').ok_or_else(missing)?;
    let id = folder.strip_prefix("staged-").ok_or_else(missing)?;
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(missing());
    }
    let name = super::check_name(name).map_err(|_| missing())?;
    let path = paths.temp().join(folder).join(name);
    if !is_staged(paths, &path) || !path.is_file() {
        return Err(missing());
    }
    Ok(path)
}

/// Reads a piece of a file [`new_staged`] made, as [`download`] does.
pub fn download_staged(
    paths: &Paths,
    reference: &str,
    offset: u64,
    length: Option<u64>,
) -> Result<Piece> {
    let path = staged_file(paths, reference)?;
    read_piece(&path, offset, length)
}

/// Removes a staged upload once it's been used (its folder with it).
pub fn remove_staged(paths: &Paths, path: &Path) {
    if is_staged(paths, path)
        && let Some(folder) = path.parent()
    {
        let _ = std::fs::remove_dir_all(folder);
    }
}

fn file_sha256(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path).map_err(Error::io("read", path))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(Error::io("read", path))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Renames `from` to `to`, copying when they're on different disks. The copy goes to
/// a new file beside `to` (never one that's there, nor through a link), then is
/// renamed over it.
fn move_file(from: &Path, to: &Path) -> Result<()> {
    match std::fs::rename(from, to) {
        Ok(()) => return Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {}
        Err(e) => return Err(Error::io("move", to)(e)),
    }
    let tmp = to.with_file_name(format!(
        ".{}.{}.raptr-upload",
        to.file_name().unwrap_or_default().to_string_lossy(),
        super::unique_suffix()
    ));
    let copied = (|| {
        let mut source = std::fs::File::open(from)?;
        let mut dest = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        std::io::copy(&mut source, &mut dest)?;
        dest.sync_all()
    })();
    if let Err(e) = copied {
        let _ = std::fs::remove_file(&tmp);
        return Err(Error::io("copy", &tmp)(e));
    }
    std::fs::rename(&tmp, to).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        Error::io("move", to)(e)
    })
}

fn finish(paths: &Paths, up: &Upload, sha256: &str) -> Result<String> {
    let actual = file_sha256(&up.temp)?;
    if !actual.eq_ignore_ascii_case(sha256.trim()) {
        return Err(Error::Checksum(
            "the upload (its SHA-256 doesn't match: send it again)".into(),
        ));
    }
    match &up.target {
        Target::Server { id, rel } => {
            // Checked again: the folder may have changed while it uploaded.
            let dest = super::resolve(paths, id, rel)?;
            super::not_settings(paths, id, &dest)?;
            check_dest(&dest, up.overwrite)?;
            let root = paths.server(id);
            let real_root = root.canonicalize().map_err(Error::io("open", &root))?;
            super::make_dir_inside(&real_root, dest.parent().unwrap_or(&root))?;
            move_file(&up.temp, &dest)?;
            Ok(rel.clone())
        }
        Target::Staged { path } => {
            let folder = path.parent().expect("staged files are in a folder");
            std::fs::create_dir_all(folder).map_err(Error::io("create folder", folder))?;
            move_file(&up.temp, path)?;
            Ok(path.display().to_string())
        }
    }
}

/// What [`download`] read.
#[derive(Debug)]
pub struct Piece {
    pub bytes: Vec<u8>,
    /// The whole file's size.
    pub size: u64,
    pub eof: bool,
}

/// Reads up to `length` bytes (at most [`CHUNK_BYTES`]) of `rel` in server `id`'s
/// folder, from `offset`.
pub fn download(
    paths: &Paths,
    id: &str,
    rel: &str,
    offset: u64,
    length: Option<u64>,
) -> Result<Piece> {
    let path = super::resolve(paths, id, rel)?;
    // Checked before opening: opening a pipe (FIFO) would wait forever.
    let kind = std::fs::metadata(&path).map_err(Error::io("read", &path))?;
    if kind.is_dir() {
        return Err(Error::InvalidState(
            "That's a folder: compress it first, then download the archive.".into(),
        ));
    }
    if !kind.is_file() {
        return Err(Error::InvalidState(
            "That isn't a file Raptr can download.".into(),
        ));
    }
    read_piece(&path, offset, length)
}

fn read_piece(path: &Path, offset: u64, length: Option<u64>) -> Result<Piece> {
    let mut file = std::fs::File::open(path).map_err(Error::io("read", path))?;
    let size = file.metadata().map_err(Error::io("read", path))?.len();
    let length = length.unwrap_or(CHUNK_BYTES).min(CHUNK_BYTES);
    let mut bytes = Vec::with_capacity(length.min(size.saturating_sub(offset)) as usize);
    file.seek(SeekFrom::Start(offset.min(size)))
        .and_then(|_| (&mut file).take(length).read_to_end(&mut bytes))
        .map_err(Error::io("read", path))?;
    let eof = offset + bytes.len() as u64 >= size;
    Ok(Piece { bytes, size, eof })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "owner";

    fn setup() -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        std::fs::create_dir_all(paths.server("smp")).unwrap();
        (dir, paths)
    }

    fn sha(bytes: &[u8]) -> String {
        hex::encode(Sha256::digest(bytes))
    }

    #[test]
    fn an_upload_resumes_after_a_retry_and_lands_in_place() {
        let (_dir, paths) = setup();
        let uploads = Uploads::default();
        let data = b"hello, world";
        let up = uploads
            .begin(&paths, ME, "smp", "plugins/a.jar", data.len() as u64, false)
            .unwrap();
        assert_eq!(uploads.chunk(ME, &up, 0, &data[..5]).unwrap(), 5);
        // The connection broke: ask where to carry on, then resend overlapping bytes.
        assert_eq!(uploads.chunk(ME, &up, 0, b"").unwrap(), 5);
        assert_eq!(uploads.chunk(ME, &up, 3, &data[3..9]).unwrap(), 9);
        assert!(uploads.chunk(ME, &up, 11, &data[11..]).is_err(), "no gaps");
        assert!(
            uploads.end(&paths, ME, &up, &sha(data)).is_err(),
            "not all there"
        );
        assert_eq!(uploads.chunk(ME, &up, 9, &data[9..]).unwrap(), 12);
        assert!(
            uploads.chunk(ME, &up, 12, b"more").is_err(),
            "no more than its size"
        );
        assert_eq!(
            uploads.end(&paths, ME, &up, &sha(data)).unwrap(),
            "plugins/a.jar"
        );
        assert_eq!(
            std::fs::read(paths.server("smp").join("plugins/a.jar")).unwrap(),
            data
        );
        assert!(uploads.chunk(ME, &up, 0, b"").is_err(), "finished");
        assert!(!paths.temp().join(format!("upload-{up}.part")).exists());
    }

    #[test]
    fn a_wrong_hash_or_an_abort_leaves_nothing() {
        let (_dir, paths) = setup();
        let uploads = Uploads::default();
        let up = uploads.begin(&paths, ME, "smp", "a.txt", 3, false).unwrap();
        uploads.chunk(ME, &up, 0, b"abc").unwrap();
        assert!(matches!(
            uploads.end(&paths, ME, &up, &sha(b"abd")),
            Err(Error::Checksum(_))
        ));
        assert!(!paths.server("smp").join("a.txt").exists());
        let up = uploads.begin(&paths, ME, "smp", "a.txt", 3, false).unwrap();
        uploads.chunk(ME, &up, 0, b"ab").unwrap();
        assert!(uploads.abort(ME, &up));
        assert!(!uploads.abort(ME, &up));
        assert!(!paths.temp().join(format!("upload-{up}.part")).exists());
    }

    #[test]
    fn uploads_stay_in_the_server_folder_and_ask_before_replacing() {
        let (_dir, paths) = setup();
        let uploads = Uploads::default();
        assert!(
            uploads
                .begin(&paths, ME, "smp", "../escape", 1, false)
                .is_err()
        );
        assert!(
            uploads
                .begin(&paths, ME, "smp", "/etc/passwd", 1, false)
                .is_err()
        );
        assert!(
            uploads
                .begin(&paths, ME, "smp", "raptr.toml", 1, true)
                .is_err()
        );
        assert!(uploads.begin(&paths, ME, "smp", "", 1, false).is_err());
        std::fs::write(paths.server("smp").join("old.txt"), "old").unwrap();
        assert!(
            uploads
                .begin(&paths, ME, "smp", "old.txt", 3, false)
                .is_err()
        );
        let up = uploads
            .begin(&paths, ME, "smp", "old.txt", 3, true)
            .unwrap();
        uploads.chunk(ME, &up, 0, b"new").unwrap();
        uploads.end(&paths, ME, &up, &sha(b"new")).unwrap();
        assert_eq!(
            std::fs::read_to_string(paths.server("smp").join("old.txt")).unwrap(),
            "new"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_planted_while_uploading_is_refused() {
        let (dir, paths) = setup();
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        let uploads = Uploads::default();
        let up = uploads
            .begin(&paths, ME, "smp", "sub/a.txt", 1, false)
            .unwrap();
        uploads.chunk(ME, &up, 0, b"x").unwrap();
        std::os::unix::fs::symlink(&outside, paths.server("smp").join("sub")).unwrap();
        assert!(uploads.end(&paths, ME, &up, &sha(b"x")).is_err());
        assert!(!outside.join("a.txt").exists());
    }

    #[test]
    fn staged_uploads_get_an_absolute_path_and_expire() {
        let (_dir, paths) = setup();
        let uploads = Uploads::default();
        assert!(uploads.begin_staged(&paths, ME, "../x.zip", 1).is_err());
        let (up, path) = uploads.begin_staged(&paths, ME, "smp.zip", 2).unwrap();
        assert!(path.is_absolute());
        uploads.chunk(ME, &up, 0, b"PK").unwrap();
        assert_eq!(
            uploads.end(&paths, ME, &up, &sha(b"PK")).unwrap(),
            path.display().to_string()
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"PK");
        // Idle uploads and old staged files are swept.
        let idle = uploads.begin(&paths, ME, "smp", "b.txt", 5, false).unwrap();
        uploads.sweep_older(&paths, Duration::ZERO, Duration::ZERO);
        assert_eq!(uploads.received(&idle), None);
        assert!(!path.exists());
    }

    #[test]
    fn too_many_uploads_or_too_big_a_chunk_is_refused() {
        let (_dir, paths) = setup();
        let uploads = Uploads::default();
        for i in 0..MAX_OPEN {
            uploads
                .begin(&paths, ME, "smp", &format!("f{i}"), 10, false)
                .unwrap();
        }
        assert!(
            uploads
                .begin(&paths, ME, "smp", "one-more", 10, false)
                .is_err()
        );
        assert!(uploads.begin_staged(&paths, ME, "x", 1).is_err());
        let uploads = Uploads::default();
        let up = uploads
            .begin(&paths, ME, "smp", "big", CHUNK_BYTES * 2, false)
            .unwrap();
        let big = vec![0u8; CHUNK_BYTES as usize + 1];
        assert!(uploads.chunk(ME, &up, 0, &big).is_err());
    }

    #[test]
    fn staged_exports_download_by_their_reference_only() {
        let (_dir, paths) = setup();
        let (path, reference) = new_staged(&paths, "smp.zip").unwrap();
        assert!(reference.starts_with("staged-") && reference.ends_with("/smp.zip"));
        assert!(
            download_staged(&paths, &reference, 0, None).is_err(),
            "not made yet"
        );
        std::fs::write(&path, b"zipzip").unwrap();
        let piece = download_staged(&paths, &reference, 3, None).unwrap();
        assert_eq!(
            (piece.bytes.as_slice(), piece.size, piece.eof),
            (&b"zip"[..], 6, true)
        );
        assert!(is_staged(&paths, &path));
        for bad in [
            "staged-zz/smp.zip",
            "staged-/smp.zip",
            "smp.zip",
            "../x",
            &reference.replace("smp.zip", "../smp.zip"),
            &reference.replace("staged-", "upload-"),
        ] {
            assert!(download_staged(&paths, bad, 0, None).is_err(), "{bad}");
        }
        assert!(new_staged(&paths, "../x.zip").is_err());
    }

    #[test]
    fn downloads_come_in_pieces() {
        let (_dir, paths) = setup();
        std::fs::write(paths.server("smp").join("world.zip"), b"0123456789").unwrap();
        let first = download(&paths, "smp", "world.zip", 0, Some(4)).unwrap();
        assert_eq!(
            (first.bytes.as_slice(), first.size, first.eof),
            (&b"0123"[..], 10, false)
        );
        let last = download(&paths, "smp", "world.zip", 8, None).unwrap();
        assert_eq!((last.bytes.as_slice(), last.eof), (&b"89"[..], true));
        let past = download(&paths, "smp", "world.zip", 50, None).unwrap();
        assert!(past.bytes.is_empty() && past.eof);
        assert!(download(&paths, "smp", "../x", 0, None).is_err());
        std::fs::create_dir_all(paths.server("smp").join("world")).unwrap();
        assert!(download(&paths, "smp", "world", 0, None).is_err());
    }

    #[test]
    fn only_whoever_began_an_upload_can_use_it() {
        let (_dir, paths) = setup();
        let uploads = Uploads::default();
        let up = uploads
            .begin(&paths, ME, "smp", "mine.txt", 3, false)
            .unwrap();
        assert!(uploads.chunk("someone-else", &up, 0, b"abc").is_err());
        assert!(
            uploads
                .end(&paths, "someone-else", &up, &sha(b"abc"))
                .is_err()
        );
        assert!(!uploads.abort("someone-else", &up));
        assert_eq!(uploads.chunk(ME, &up, 0, b"abc").unwrap(), 3);
        assert_eq!(
            uploads.end(&paths, ME, &up, &sha(b"abc")).unwrap(),
            "mine.txt"
        );
    }

    #[test]
    fn an_upload_too_big_for_the_limit_is_refused() {
        let (_dir, paths) = setup();
        let uploads = Uploads::default();
        let refused = uploads
            .begin(&paths, ME, "smp", "huge.bin", MAX_SIZE + 1, false)
            .unwrap_err();
        assert!(refused.to_string().contains("too big"), "{refused}");
        // More than the disk has free.
        // (Only when the disk, not the size cap, is the limit.)
        if let Some(free) = crate::server::tools::free_space(&paths.temp())
            && free.saturating_sub(FREE_MARGIN / 2) <= MAX_SIZE
        {
            let size = free.saturating_sub(FREE_MARGIN / 2);
            assert!(
                uploads
                    .begin(&paths, ME, "smp", "big.bin", size, false)
                    .is_err()
            );
        }
    }

    #[test]
    fn a_used_staged_file_is_removed_and_nothing_else() {
        let (_dir, paths) = setup();
        let uploads = Uploads::default();
        let (up, path) = uploads.begin_staged(&paths, ME, "smp.zip", 2).unwrap();
        uploads.chunk(ME, &up, 0, b"PK").unwrap();
        uploads.end(&paths, ME, &up, &sha(b"PK")).unwrap();
        assert!(is_staged(&paths, &path));
        let elsewhere = paths.server("smp").join("server.properties");
        std::fs::write(&elsewhere, "motd=hi").unwrap();
        assert!(!is_staged(&paths, &elsewhere));
        remove_staged(&paths, &elsewhere);
        assert!(elsewhere.exists());
        remove_staged(&paths, &path);
        assert!(!path.exists() && !path.parent().unwrap().exists());
    }
}

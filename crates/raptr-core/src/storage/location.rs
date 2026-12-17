//! "Store servers in" (Settings → Storage): servers, their backups, the trash and `tmp/`
//! can live in a folder the person picks (an external drive, say) instead of the data
//! folder. Settings, keys, secrets and logs always stay in the data folder.
//!
//! - `<data>/storage.toml` says where (`root`); without it, it's the data folder. The
//!   picked folder holds a `raptr-storage.toml` mark, so a drive that isn't connected
//!   is noticed rather than read as "no servers".
//! - Moving stops the servers, copies everything and checks every byte, switches, then
//!   removes the old copy, and starts the servers it stopped again. `storage.toml` is
//!   the journal: a move cut short (Raptr quit, the power went) is undone at the next
//!   start (the old copy was never touched), and an old copy left after the switch is
//!   removed then.

use std::io::{Read as _, Write as _};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::server::{Core, Inner};
use crate::storage::paths::Paths;
use crate::{Error, Result};

pub const FILE: &str = "storage.toml";
/// In a picked folder: says it's Raptr's.
pub const MARK: &str = "raptr-storage.toml";
/// What's copied.
const PARTS: [&str; 3] = ["servers", "backups", "trash"];
/// Left behind (it's emptied at startup anyway), made new in the new place.
const TEMP: &str = "tmp";
/// Room left over on the new disk after the move.
const SPARE: u64 = 256 << 20;

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct StorageFile {
    /// Where servers are kept, when it isn't the data folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    root: Option<PathBuf>,
    /// A move under way, to here (the data folder's own path to move back into it).
    /// Until it switches, `root` is still where everything is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    moving_to: Option<PathBuf>,
    /// A finished move's old place, still to be emptied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    remove: Option<PathBuf>,
}

fn file(root: &Path) -> PathBuf {
    root.join(FILE)
}

fn read(root: &Path) -> Result<StorageFile> {
    let path = file(root);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(StorageFile::default()),
        Err(e) => return Err(Error::io("read", &path)(e)),
    };
    toml::from_str(&text).map_err(|e| Error::Config {
        path,
        message: format!(
            "{e}\nIt says where your servers are kept. Fix it, or delete it to keep servers \
             in the data folder again."
        ),
    })
}

fn write(root: &Path, state: &StorageFile) -> Result<()> {
    if *state == StorageFile::default() {
        return match std::fs::remove_file(file(root)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(Error::io("delete", file(root))(e))
            }
            _ => Ok(()),
        };
    }
    let text = toml::to_string_pretty(state).map_err(|e| Error::Other(e.to_string()))?;
    let text = format!("# Where Raptr keeps servers (Settings → Storage).\n{text}");
    crate::storage::store::write_atomic(&file(root), text.as_bytes())
}

/// The picked folder, as far as can be told without failing (see [`recover`]).
pub(crate) fn configured(root: &Path) -> Option<PathBuf> {
    read(root).ok().and_then(|s| s.root)
}

/// At startup, before servers are loaded: undoes a move cut short, finishes removing an
/// old copy, and checks the picked folder is there. A missing drive or a damaged
/// `storage.toml` is an error rather than an empty list of servers.
pub(crate) fn recover(paths: &Paths) -> Result<()> {
    let root = paths.root();
    let mut state = read(root)?;
    // Only the folder's owner cleans up: a `raptr` command beside a running app must
    // never remove what the app is copying.
    if (state.moving_to.is_some() || state.remove.is_some()) && owns(root) {
        let current = state.root.clone().unwrap_or_else(|| root.to_path_buf());
        if let Some(to) = state.moving_to.take() {
            if same(&to, &current) {
                tracing::warn!("storage.toml: a move to where servers already are; ignored");
            } else {
                tracing::warn!(
                    "a move of the servers to {} was cut short; removing its copy (the \
                     servers are still in {})",
                    to.display(),
                    current.display()
                );
                remove_parts(&to, root);
            }
        }
        if let Some(old) = state.remove.take()
            && !same(&old, &current)
        {
            tracing::info!("removing the old copy of the servers in {}", old.display());
            remove_parts(&old, root);
        }
        write(root, &state)?;
    }
    if let Some(picked) = &state.root
        && !picked.join(MARK).is_file()
    {
        return Err(Error::InvalidState(format!(
            "Your servers are kept in {}, which isn't there right now. Connect the drive it's \
             on and open Raptr again. (To keep servers in the data folder instead, delete \
             {} in {}.)",
            picked.display(),
            FILE,
            root.display()
        )));
    }
    paths.set_storage(state.root);
    Ok(())
}

/// Whether nothing else holds the data folder's lock (so this process may clean up).
fn owns(root: &Path) -> bool {
    let Ok(file) = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("owner.lock"))
    else {
        return false;
    };
    matches!(crate::server::FolderLock::take(file), Ok(Some(_)))
}

/// Removes what a move put in (or left in) `place`: the parts, `tmp/` and the mark, and
/// `place` itself once empty. Never the data folder itself.
pub(crate) fn remove_parts(place: &Path, data: &Path) {
    for part in PARTS.iter().chain([&TEMP]) {
        let dir = place.join(part);
        if let Err(e) = std::fs::remove_dir_all(&dir)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!("couldn't remove {}: {e}", dir.display());
        }
    }
    if !same(place, data) {
        let _ = std::fs::remove_file(place.join(MARK));
        let _ = std::fs::remove_file(place.join(".DS_Store"));
        let _ = std::fs::remove_dir(place);
    }
}

fn same(a: &Path, b: &Path) -> bool {
    resolve(a) == resolve(b)
}

/// `path` with its existing part resolved (symlinks, `..`): a folder that doesn't exist
/// yet compares right too.
fn resolve(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut base = path.to_path_buf();
    loop {
        if let Ok(real) = base.canonicalize() {
            let mut out = real;
            for part in rest.iter().rev() {
                out.push(part);
            }
            return out;
        }
        match (base.file_name().map(|n| n.to_os_string()), base.parent()) {
            (Some(name), Some(parent)) => {
                rest.push(name);
                base = parent.to_path_buf();
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// The nearest folder of `path` that exists (for free space).
fn existing_ancestor(path: &Path) -> PathBuf {
    path.ancestors()
        .find(|p| p.is_dir())
        .unwrap_or(path)
        .to_path_buf()
}

/// The cloud-sync service whose folder `path` is in, if any: syncing would upload every
/// world and backup, and fight running servers over their files.
pub(crate) fn cloud_synced(path: &Path) -> Option<&'static str> {
    let path = resolve(path);
    let home = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf());
    for (var, name) in [
        ("OneDrive", "OneDrive"),
        ("OneDriveConsumer", "OneDrive"),
        ("OneDriveCommercial", "OneDrive"),
        ("DROPBOX", "Dropbox"),
    ] {
        if let Some(dir) = std::env::var_os(var).filter(|d| !d.is_empty())
            && path.starts_with(resolve(Path::new(&dir)))
        {
            return Some(name);
        }
    }
    if let Some(home) = home {
        let home = resolve(&home);
        for (dir, name) in [
            ("Library/Mobile Documents", "iCloud Drive"),
            ("iCloudDrive", "iCloud Drive"),
            ("Library/CloudStorage", "a cloud drive"),
            ("Dropbox", "Dropbox"),
            ("OneDrive", "OneDrive"),
            ("Google Drive", "Google Drive"),
        ] {
            if path.starts_with(home.join(dir)) {
                return Some(name);
            }
        }
    }
    // Anywhere else (another drive, a mount): by the folder names these services use.
    path.components().find_map(|c| {
        let Component::Normal(name) = c else {
            return None;
        };
        let name = name.to_string_lossy().to_lowercase();
        if name == "mobile documents" || name == "icloud drive" || name == "iclouddrive" {
            Some("iCloud Drive")
        } else if name.starts_with("onedrive") {
            Some("OneDrive")
        } else if name == "dropbox" || name.starts_with("dropbox (") {
            Some("Dropbox")
        } else if name == "google drive" || name == "googledrive" || name == "my drive" {
            Some("Google Drive")
        } else {
            None
        }
    })
}

fn refuse(message: impl Into<String>) -> Error {
    Error::InvalidState(message.into())
}

/// How much moving takes: what's in the parts now.
fn size_of_parts(place: &Path) -> u64 {
    PARTS
        .iter()
        .map(|p| crate::storage::files::size_of(&place.join(p)))
        .sum()
}

/// Whether `dir` is missing or holds nothing (a `.DS_Store` aside).
fn is_empty_dir(dir: &Path) -> Result<bool> {
    match std::fs::read_dir(dir) {
        Ok(mut entries) => Ok(entries.all(|e| e.is_ok_and(|e| e.file_name() == ".DS_Store"))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(Error::io("read", dir)(e)),
    }
}

/// Checks a move to `to` (`None`: back into the data folder) can go ahead. Returns the
/// bytes to copy.
pub(crate) fn check_target(paths: &Paths, to: Option<&Path>) -> Result<u64> {
    let data = paths.root();
    let current = paths.storage_root();
    let dest = to.unwrap_or(data);
    if same(dest, &current) {
        return Err(refuse("Your servers are already there."));
    }
    match to {
        None => {
            for part in PARTS.iter().chain([&TEMP]) {
                if !is_empty_dir(&data.join(part))? {
                    return Err(refuse(format!(
                        "The data folder already has a {part} folder with something in it. \
                         Move it out of the way first."
                    )));
                }
            }
        }
        Some(to) => {
            if !to.is_absolute() {
                return Err(refuse("Pick a folder by its full path."));
            }
            let (to_r, data_r, current_r) = (resolve(to), resolve(data), resolve(&current));
            if to_r.starts_with(&data_r) {
                return Err(refuse(
                    "That folder is inside Raptr's data folder. Pick one outside it.",
                ));
            }
            if data_r.starts_with(&to_r) {
                return Err(refuse(
                    "Raptr's data folder is inside that folder. Pick an empty folder of its own.",
                ));
            }
            if to_r.starts_with(&current_r) || current_r.starts_with(&to_r) {
                return Err(refuse(
                    "That folder is inside where your servers are now, or the other way \
                     round. Pick a folder of its own.",
                ));
            }
            if let Some(service) = cloud_synced(to) {
                return Err(refuse(format!(
                    "That folder is synced by {service}. Syncing would upload every world and \
                     backup and can damage running servers; pick a folder outside it."
                )));
            }
            match std::fs::symlink_metadata(to) {
                Ok(meta) if !meta.is_dir() => {
                    return Err(refuse("That isn't a folder."));
                }
                Ok(_) if !is_empty_dir(to)? => {
                    return Err(refuse(
                        "That folder isn't empty. Pick an empty folder, or make a new one.",
                    ));
                }
                _ => {}
            }
        }
    }
    let needed = size_of_parts(&current);
    if let Some(free) = crate::server::tools::free_space(&existing_ancestor(dest))
        && free < needed.saturating_add(SPARE)
    {
        return Err(refuse(format!(
            "There isn't enough free space there: moving needs {} and {} is free.",
            crate::storage::backup::human_size(needed.saturating_add(SPARE)),
            crate::storage::backup::human_size(free)
        )));
    }
    Ok(needed)
}

// ---- The move ------------------------------------------------------------------------

/// Where a move is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Stopping,
    Copying,
    Switching,
    Cleaning,
    Done,
    Failed,
}

/// A move under way (or the last one, until another starts).
#[derive(Debug, Clone)]
pub struct MoveStatus {
    /// Where to (the data folder's path when moving back into it).
    pub to: PathBuf,
    pub phase: Phase,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub error: Option<String>,
}

impl MoveStatus {
    pub fn running(&self) -> bool {
        !matches!(self.phase, Phase::Done | Phase::Failed)
    }
}

/// The engine's part: the move under way, if any.
#[derive(Debug, Default)]
pub(crate) struct Mover {
    status: Mutex<Option<MoveStatus>>,
}

impl Mover {
    pub(crate) fn moving(&self) -> bool {
        self.get().is_some_and(|s| s.running())
    }

    fn get(&self) -> Option<MoveStatus> {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn update(&self, change: impl FnOnce(&mut MoveStatus)) {
        if let Some(s) = self
            .status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            change(s);
        }
    }
}

impl Inner {
    /// Fails while servers are being moved (nothing new may be made meanwhile).
    pub(crate) fn check_not_moving(&self) -> Result<()> {
        if self.mover.moving() {
            return Err(Error::InvalidState(
                "Wait until your servers have moved to their new folder.".into(),
            ));
        }
        Ok(())
    }
}

/// What the move's busy label says on each server.
const BUSY: &str = "Moving to the new storage folder…";

impl Core {
    /// The move under way, or the last one.
    pub fn storage_move_status(&self) -> Option<MoveStatus> {
        self.inner.mover.get()
    }

    /// Moves servers, their backups and the trash to `to` (`None`: back into the data
    /// folder), in the background: see [`Self::storage_move_status`]. Fails at once when
    /// the move can't go ahead (the folder isn't empty, is synced, is too small, a job
    /// runs).
    pub fn move_storage(&self, to: Option<PathBuf>) -> Result<()> {
        let inner = &self.inner;
        let total = check_target(&inner.paths, to.as_deref())?;
        {
            let mut status = inner.mover.status.lock().unwrap_or_else(|e| e.into_inner());
            if status.as_ref().is_some_and(MoveStatus::running) {
                return Err(refuse("Your servers are already moving."));
            }
            if let Some(busy) = self
                .servers()
                .into_iter()
                .find_map(|s| s.busy.map(|b| (s.config.name, b)))
            {
                return Err(refuse(format!(
                    "Wait until {} is done ({}), then move.",
                    busy.0,
                    busy.1.trim_end_matches('…')
                )));
            }
            if self
                .servers()
                .iter()
                .any(|s| s.state == crate::ServerState::Installing)
            {
                return Err(refuse("Wait until installs finish, then move."));
            }
            *status = Some(MoveStatus {
                to: to
                    .clone()
                    .unwrap_or_else(|| inner.paths.root().to_path_buf()),
                phase: Phase::Stopping,
                done_bytes: 0,
                total_bytes: total,
                error: None,
            });
        }
        let core = self.clone();
        std::thread::Builder::new()
            .name("raptr-storage-move".into())
            .spawn(move || core.run_move(to))
            .map_err(|e| Error::Other(format!("couldn't start the move: {e}")))?;
        Ok(())
    }

    fn run_move(&self, to: Option<PathBuf>) {
        let inner = self.inner.clone();
        let ids: Vec<String> = self.servers().into_iter().map(|s| s.config.id).collect();
        let mut marked = Vec::new();
        for id in &ids {
            if inner.set_busy(id, Some(BUSY.into())).is_ok() {
                marked.push(id.clone());
            }
        }
        let running: Vec<String> = self
            .servers()
            .into_iter()
            .filter(|s| s.state.can_kill() || s.state == crate::ServerState::Starting)
            .map(|s| s.config.id)
            .collect();
        let result = if marked.len() != ids.len() {
            Err(refuse(
                "A server started a job just now. Try again when it's done.",
            ))
        } else {
            self.stop_all(&running).and_then(|()| {
                // Database hosts' daily dumps write into backups/: none while copying.
                let hosts: Vec<_> = inner
                    .dbs
                    .snapshot()
                    .hosts
                    .iter()
                    .map(|h| inner.dbs.host_lock(&h.id))
                    .collect();
                let _held: Vec<_> = hosts.iter().map(|l| l.blocking_lock()).collect();
                move_parts(&inner.paths, to.as_deref(), &inner.mover)
            })
        };
        for id in &marked {
            let _ = inner.set_busy(id, None);
        }
        match &result {
            Ok(()) => inner.mover.update(|s| s.phase = Phase::Done),
            Err(e) => {
                tracing::warn!("moving the servers failed: {e}");
                inner.mover.update(|s| {
                    s.phase = Phase::Failed;
                    s.error = Some(e.to_string());
                });
            }
        }
        inner.emit(crate::Event::ServersChanged);
        for id in running {
            if let Err(e) = self.start(&id) {
                tracing::warn!("couldn't start {id} again after the move: {e}");
            }
        }
    }

    /// Stops the servers and waits for them to exit (killing what's left after 90 s).
    fn stop_all(&self, ids: &[String]) -> Result<()> {
        for id in ids {
            let _ = self.stop(id);
        }
        let running = || {
            self.servers().iter().any(|s| {
                ids.contains(&s.config.id)
                    && (s.state.can_kill() || s.state == crate::ServerState::Stopping)
            })
        };
        let deadline = std::time::Instant::now() + Duration::from_secs(90);
        while running() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(200));
        }
        if running() {
            for id in ids {
                let _ = self.kill(id);
            }
            let deadline = std::time::Instant::now() + Duration::from_secs(15);
            while running() && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        if running() {
            return Err(refuse(
                "A server didn't stop, so nothing was moved. Stop it, then try again.",
            ));
        }
        Ok(())
    }
}

/// Copies, checks, switches and cleans up. The servers are stopped and busy.
fn move_parts(paths: &Paths, to: Option<&Path>, mover: &Mover) -> Result<()> {
    let data = paths.root().to_path_buf();
    let from = paths.storage_root();
    let dest = to.map_or_else(|| data.clone(), Path::to_path_buf);
    let mut state = read(&data)?;
    state.moving_to = Some(dest.clone());
    write(&data, &state)?;

    let copied = (|| -> Result<()> {
        mover.update(|s| s.phase = Phase::Copying);
        if to.is_some() {
            make_private_folder(&dest)?;
            crate::storage::store::write_atomic(
                &dest.join(MARK),
                format!(
                    "# Raptr keeps servers here, for the data folder below. Don't change \
                     what's in this folder by hand.\ndata = {:?}\n",
                    data.display().to_string()
                )
                .as_bytes(),
            )?;
        }
        let progress = |n: u64| mover.update(|s| s.done_bytes += n);
        for part in PARTS {
            copy_tree(&from.join(part), &dest.join(part), &progress)?;
        }
        // Anything that appeared during the copy is caught here, not lost.
        for part in PARTS {
            same_files(&from.join(part), &dest.join(part))?;
        }
        std::fs::create_dir_all(dest.join(TEMP))
            .map_err(Error::io("create folder", dest.join(TEMP)))?;
        Ok(())
    })();
    if let Err(e) = copied {
        remove_parts(&dest, &data);
        state.moving_to = None;
        let _ = write(&data, &state);
        return Err(e);
    }

    mover.update(|s| s.phase = Phase::Switching);
    state.moving_to = None;
    state.root = to.map(Path::to_path_buf);
    state.remove = Some(from.clone());
    write(&data, &state)?;
    paths.set_storage(state.root.clone());
    tracing::info!("servers are now kept in {}", dest.display());

    mover.update(|s| s.phase = Phase::Cleaning);
    remove_parts(&from, &data);
    state.remove = None;
    write(&data, &state)
}

fn make_private_folder(dir: &Path) -> Result<()> {
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent).map_err(Error::io("create folder", parent))?;
    }
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    match builder.create(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            // Some drives (exFAT) have no permissions to set: fine.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
            }
            Ok(())
        }
        Err(e) => Err(Error::io("create folder", dir)(e)),
    }
}

/// Copies the tree at `from` into `to` (which mustn't hold anything yet): folders,
/// files (checked byte for byte by their hash after writing) and symlinks as links.
fn copy_tree(from: &Path, to: &Path, progress: &dyn Fn(u64)) -> Result<()> {
    if !from.exists() {
        return Ok(());
    }
    for entry in walkdir::WalkDir::new(from).follow_links(false) {
        let entry =
            entry.map_err(|e| Error::Other(format!("couldn't read {}: {e}", from.display())))?;
        let rel = entry
            .path()
            .strip_prefix(from)
            .expect("under the walked folder");
        let dest = to.join(rel);
        let kind = entry.file_type();
        if kind.is_dir() {
            std::fs::create_dir_all(&dest).map_err(Error::io("create folder", &dest))?;
            copy_permissions(entry.path(), &dest);
        } else if kind.is_symlink() {
            let target =
                std::fs::read_link(entry.path()).map_err(Error::io("read", entry.path()))?;
            link(&target, &dest)?;
        } else {
            copy_file(entry.path(), &dest, progress)?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn link(target: &Path, at: &Path) -> Result<()> {
    std::os::unix::fs::symlink(target, at).map_err(Error::io("create link", at))
}

#[cfg(not(unix))]
fn link(target: &Path, at: &Path) -> Result<()> {
    std::os::windows::fs::symlink_file(target, at)
        .or_else(|_| std::os::windows::fs::symlink_dir(target, at))
        .map_err(Error::io("create link", at))
}

fn copy_permissions(from: &Path, to: &Path) {
    if let Ok(meta) = std::fs::metadata(from) {
        let _ = std::fs::set_permissions(to, meta.permissions());
    }
}

/// Copies one file, then reads the copy back: its hash must match what was read.
fn copy_file(from: &Path, to: &Path, progress: &dyn Fn(u64)) -> Result<()> {
    let mut source = std::fs::File::open(from).map_err(Error::io("read", from))?;
    let meta = source.metadata().map_err(Error::io("read", from))?;
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)
        .map_err(Error::io("write", to))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = source.read(&mut buf).map_err(Error::io("read", from))?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(Error::io("write", to))?;
        progress(n as u64);
    }
    out.sync_all().map_err(Error::io("write", to))?;
    let _ = out.set_permissions(meta.permissions());
    if let Ok(modified) = meta.modified() {
        let _ = out.set_modified(modified);
    }
    drop(out);
    let wrote = hash.finalize();
    let mut check = Sha256::new();
    let mut copy = std::fs::File::open(to).map_err(Error::io("read", to))?;
    loop {
        let n = copy.read(&mut buf).map_err(Error::io("read", to))?;
        if n == 0 {
            break;
        }
        check.update(&buf[..n]);
    }
    if check.finalize() != wrote {
        return Err(Error::Other(format!(
            "the copy of {} doesn't match the original (the new disk may be failing); \
             nothing was moved",
            from.display()
        )));
    }
    Ok(())
}

/// Every file under `from` is under `to` too, at the same size.
fn same_files(from: &Path, to: &Path) -> Result<()> {
    if !from.exists() {
        return Ok(());
    }
    for entry in walkdir::WalkDir::new(from)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(from)
            .expect("under the walked folder");
        let original = entry.metadata().map(|m| m.len()).ok();
        let copy = std::fs::symlink_metadata(to.join(rel))
            .map(|m| m.len())
            .ok();
        if original != copy {
            return Err(Error::Other(format!(
                "{} changed while it was being copied; nothing was moved. Try again.",
                entry.path().display()
            )));
        }
    }
    Ok(())
}

/// A shareable status for tests.
#[cfg(test)]
pub(crate) fn wait_for_move(core: &Core) -> MoveStatus {
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        let status = core.storage_move_status().expect("a move started");
        if !status.running() || std::time::Instant::now() > deadline {
            return status;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests;

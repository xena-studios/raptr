//! Reading and editing files inside a server's folder. Every path is relative to the
//! folder and checked so it can't reach outside it, including through symlinks.

mod archive;
mod download;
pub mod sftp;
pub mod transfers;
pub mod upload;

use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, Local};

use crate::storage::paths::Paths;
use crate::{Error, Result};

pub(crate) use archive::zip_items;
pub use archive::{ArchiveFormat, compress, extract, is_archive};
pub use download::{
    MAX_DOWNLOAD_BYTES, UrlDownloadProgress, check_download_url, download_name, is_public_ip,
};
pub(crate) use download::{download_url, get_public};

/// Text files bigger than this aren't read here: open them in another editor.
pub const MAX_EDIT_BYTES: u64 = 4 * 1024 * 1024;
/// Files bigger than this aren't read as base64 (image previews).
pub const MAX_BASE64_BYTES: u64 = 8 * 1024 * 1024;
/// How much of a file is looked at to tell whether it's binary.
const SNIFF_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub name: String,
    /// Relative to the server folder, with `/` separators.
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<DateTime<Local>>,
}

/// Resolves `rel` inside the server's folder, refusing anything that escapes it.
pub fn resolve(paths: &Paths, id: &str, rel: &str) -> Result<PathBuf> {
    let root = paths.server(id);
    let rel = Path::new(rel);
    if rel
        .components()
        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(Error::InvalidState(
            "That file isn't in this server's folder.".into(),
        ));
    }
    let path = root.join(rel);
    // Symlinks can point anywhere; check where the path really lands, or where the
    // nearest part that exists does (a new file under a symlinked folder).
    if let Ok(real_root) = root.canonicalize() {
        ensure_inside(&real_root, &path)?;
    }
    Ok(path)
}

/// Whether `rel`, from an egg, is a plain path inside the server's folder: relative,
/// no `..`, and no drive letters (`C:`), UNC shares (`\\\\server`) or roots on any OS.
pub fn plain_rel(rel: &str) -> bool {
    !rel.trim().is_empty()
        && !rel.contains([':', '\\', '\0'])
        && !rel.starts_with('/')
        && Path::new(rel)
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

/// The server's settings (`raptr.toml`) change in Raptr, never as a file: this
/// refuses saving over them, renaming, moving or deleting them. (Anything else that
/// writes into the folder never replaces what's there.)
pub(crate) fn not_settings(paths: &Paths, id: &str, path: &Path) -> Result<()> {
    let settings = paths.config(id);
    let named_so = path.parent() == settings.parent()
        && path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(crate::storage::store::is_config_name);
    if named_so || same_file(path, &settings) {
        return Err(Error::InvalidState(
            "raptr.toml holds Raptr's settings for this server. Change them in Settings.".into(),
        ));
    }
    Ok(())
}

/// Fails unless `path`, or the nearest part of it that exists, is inside `real_root`
/// (which must already be canonical).
pub(crate) fn ensure_inside(real_root: &Path, path: &Path) -> Result<()> {
    let outside = || Error::InvalidState("That file isn't in this server's folder.".into());
    let mut existing = Some(path);
    while let Some(p) = existing {
        if std::fs::symlink_metadata(p).is_ok() {
            let real = p.canonicalize().map_err(Error::io("open", p))?;
            return if real.starts_with(real_root) {
                Ok(())
            } else {
                Err(outside())
            };
        }
        existing = p.parent();
    }
    Err(outside())
}

/// Writes a file in the server folder `root` from Raptr's side (config files,
/// `eula.txt`, `raptr.pid`, …). What's in the folder may come from the server or its
/// container, so a symlink there could point anywhere: the file's folder must really be
/// inside `root`, and the file is replaced by a rename, which swaps out a symlink
/// rather than writing through it.
pub(crate) fn write_inside(root: &Path, path: &Path, bytes: &[u8]) -> Result<()> {
    let real_root = root.canonicalize().map_err(Error::io("open", root))?;
    make_dir_inside(&real_root, path.parent().unwrap_or(root))?;
    crate::storage::store::write_atomic(path, bytes)
}

/// [`write_inside`] from a reader (a file unpacked from a download), with the
/// permissions given. `real_root` must already be canonical.
pub(crate) fn copy_inside(
    real_root: &Path,
    path: &Path,
    reader: &mut dyn std::io::Read,
    permissions: Option<std::fs::Permissions>,
) -> Result<()> {
    make_dir_inside(real_root, path.parent().unwrap_or(real_root))?;
    crate::storage::store::write_atomic_from(path, reader, permissions)
}

/// Makes the folder `dir` (and its parents) in the server folder `real_root` (which
/// must already be canonical), checking before and after that it really is inside: a
/// symlinked folder the server planted can't lead a write anywhere else.
pub(crate) fn make_dir_inside(real_root: &Path, dir: &Path) -> Result<()> {
    ensure_inside(real_root, dir)?;
    std::fs::create_dir_all(dir).map_err(Error::io("create folder", dir))?;
    ensure_inside(real_root, dir)
}

/// Reads a text file in the server folder `root` from Raptr's side; `None` if there's
/// none. A file that is, or is reached through, a symlink leading outside the folder
/// is refused.
pub(crate) fn read_inside(root: &Path, path: &Path) -> Result<Option<String>> {
    let real_root = root.canonicalize().map_err(Error::io("open", root))?;
    ensure_inside(&real_root, path)?;
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::io("read", path)(e)),
    }
}

/// A text file as [`read_text_inside`] finds it.
#[derive(Debug, PartialEq)]
pub(crate) enum TextFile {
    Missing,
    /// Its text without a leading byte-order mark, and whether it had one (written
    /// back with [`TextFile::bytes`]).
    Text {
        text: String,
        bom: bool,
    },
    /// Not UTF-8 (Latin-1, UTF-16, …): left as it is.
    NotUtf8,
}

const BOM: &str = "\u{feff}";

impl TextFile {
    /// `text` as the file's bytes, with the byte-order mark it had.
    pub fn bytes(bom: bool, text: &str) -> Vec<u8> {
        if bom {
            format!("{BOM}{text}").into_bytes()
        } else {
            text.as_bytes().to_vec()
        }
    }
}

/// Reads a text file in the server folder `root` from Raptr's side, as
/// [`read_inside`] does, but a leading byte-order mark is set aside and a file that
/// isn't UTF-8 is [`TextFile::NotUtf8`] instead of an error.
pub(crate) fn read_text_inside(root: &Path, path: &Path) -> Result<TextFile> {
    let real_root = root.canonicalize().map_err(Error::io("open", root))?;
    ensure_inside(&real_root, path)?;
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(TextFile::Missing),
        Err(e) => return Err(Error::io("read", path)(e)),
    };
    Ok(match String::from_utf8(bytes) {
        Ok(text) => match text.strip_prefix(BOM) {
            Some(rest) => TextFile::Text {
                text: rest.to_string(),
                bom: true,
            },
            None => TextFile::Text { text, bom: false },
        },
        Err(_) => TextFile::NotUtf8,
    })
}

/// A folder's contents: folders first, then files, each alphabetically.
pub fn list(paths: &Paths, id: &str, rel: &str) -> Result<Vec<FileEntry>> {
    let dir = resolve(paths, id, rel)?;
    let mut entries: Vec<FileEntry> = std::fs::read_dir(&dir)
        .map_err(Error::io("read", &dir))?
        .flatten()
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = if rel.is_empty() {
                name.clone()
            } else {
                format!("{}/{name}", rel.trim_end_matches('/'))
            };
            Some(FileEntry {
                is_dir: meta.is_dir(),
                size: if meta.is_dir() { 0 } else { meta.len() },
                modified: meta.modified().ok().map(|t: SystemTime| t.into()),
                name,
                path,
            })
        })
        .collect();
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(entries)
}

/// A file read for the editor or a preview.
#[derive(Debug, Clone)]
pub struct FileRead {
    /// The text, base64 of the bytes, or empty for a binary file read as text.
    pub content: String,
    pub size: u64,
    pub modified: Option<DateTime<Local>>,
    /// It has a NUL byte in its first 8 KB, or (read as text) isn't UTF-8.
    pub binary: bool,
    /// `content` is base64.
    pub base64: bool,
}

/// Whether bytes look binary: a NUL in the first 8 KB.
pub fn looks_binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(SNIFF_BYTES)].contains(&0)
}

/// The most [`read`] returns, as text or as base64.
pub fn read_limit(as_base64: bool) -> u64 {
    if as_base64 {
        MAX_BASE64_BYTES
    } else {
        MAX_EDIT_BYTES
    }
}

/// Reads a file as text (a binary file reads as empty, marked binary) or as base64.
pub fn read(paths: &Paths, id: &str, rel: &str, as_base64: bool) -> Result<FileRead> {
    use base64::Engine;
    use std::io::Read;

    let too_big = || {
        Error::InvalidState(
            "This file is too big to open here. Open the folder to use another editor.".into(),
        )
    };
    let path = resolve(paths, id, rel)?;
    let limit = read_limit(as_base64);
    // Checked before opening: opening a pipe (FIFO) would wait forever.
    let kind = std::fs::metadata(&path).map_err(Error::io("read", &path))?;
    if kind.is_dir() {
        return Err(Error::InvalidState("That's a folder.".into()));
    }
    if !kind.is_file() {
        return Err(Error::InvalidState(
            "That isn't a file Raptr can open.".into(),
        ));
    }
    let file = std::fs::File::open(&path).map_err(Error::io("read", &path))?;
    let meta = file.metadata().map_err(Error::io("read", &path))?;
    if !meta.is_file() {
        return Err(Error::InvalidState(
            "That isn't a file Raptr can open.".into(),
        ));
    }
    if meta.len() > limit {
        return Err(too_big());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    // It may have grown since: read no more than the limit.
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(Error::io("read", &path))?;
    if bytes.len() as u64 > limit {
        return Err(too_big());
    }
    let mut binary = looks_binary(&bytes);
    let content = if as_base64 {
        base64::engine::general_purpose::STANDARD.encode(&bytes)
    } else if binary {
        String::new()
    } else {
        String::from_utf8(bytes).unwrap_or_else(|_| {
            binary = true;
            String::new()
        })
    };
    Ok(FileRead {
        content,
        size: meta.len(),
        modified: modified_of(&meta),
        binary,
        base64: as_base64,
    })
}

fn modified_of(meta: &std::fs::Metadata) -> Option<DateTime<Local>> {
    meta.modified().ok().map(|t: SystemTime| t.into())
}

/// When a file in the server's folder last changed; `None` if it doesn't exist.
pub fn modified(paths: &Paths, id: &str, rel: &str) -> Result<Option<DateTime<Local>>> {
    let path = resolve(paths, id, rel)?;
    Ok(std::fs::metadata(&path).ok().and_then(|m| modified_of(&m)))
}

/// Saves a text file, writing a temporary file first so a crash can't leave half of it.
pub fn write_text(paths: &Paths, id: &str, rel: &str, text: &str) -> Result<()> {
    if rel.trim_matches(['/', '.', ' ']).is_empty() {
        return Err(Error::InvalidState("Say which file to save.".into()));
    }
    let path = resolve(paths, id, rel)?;
    not_settings(paths, id, &path)?;
    crate::storage::store::write_atomic_keeping_mode(&path, text.as_bytes())
}

/// Saves a text file like [`write_text`], but only if it hasn't changed since
/// `expected` (RFC 3339, as `list_files` and [`read`] give it). A file that doesn't
/// exist yet is written. Returns when it changed now.
pub fn write_unless_changed(
    paths: &Paths,
    id: &str,
    rel: &str,
    text: &str,
    expected: Option<&str>,
) -> Result<Option<DateTime<Local>>> {
    if let Some(expected) = expected {
        let expected = DateTime::parse_from_rfc3339(expected.trim())
            .map_err(|_| Error::InvalidState("expected_modified isn't an RFC 3339 time.".into()))?;
        match modified(paths, id, rel)? {
            Some(now) if now == expected => {}
            Some(_) => {
                return Err(Error::Conflict(
                    "It changed since you opened it. Reload it, or save again to replace it."
                        .into(),
                ));
            }
            // Gone since it was opened (renamed, moved or deleted): saving would bring it
            // back under its old name, so ask first.
            None => {
                return Err(Error::Conflict(
                    "It was renamed, moved or deleted since you opened it. Save again to put it back."
                        .into(),
                ));
            }
        }
    }
    write_text(paths, id, rel, text)?;
    modified(paths, id, rel)
}

/// The folder part of a relative path ("" for the top).
pub fn parent_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(p, _)| p)
}

fn join_rel(dir: &str, name: &str) -> String {
    let dir = dir.trim_matches('/');
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// A single file or folder name a person typed: no slashes, not `.` or `..`.
pub fn check_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::InvalidState("Give it a name.".into()));
    }
    if name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
        return Err(Error::InvalidState("Names can't contain / or \\.".into()));
    }
    if name.chars().count() > 255 {
        return Err(Error::InvalidState("That name is too long.".into()));
    }
    Ok(name)
}

/// `stem` + `ext` split the way file managers do: "server.properties" → ("server",
/// ".properties"), "world" → ("world", ""), ".env" → (".env", "").
fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(0) | None => (name, ""),
        Some(i) => name.split_at(i),
    }
}

/// A name in `dir` that isn't taken, made from `name` with `make(stem, n, ext)`.
fn free_name(dir: &Path, name: &str, make: impl Fn(&str, u32, &str) -> String) -> String {
    if !dir.join(name).exists() {
        return name.to_string();
    }
    let (stem, ext) = split_ext(name);
    (1..)
        .map(|n| make(stem, n, ext))
        .find(|candidate| !dir.join(candidate).exists())
        .expect("some name is free")
}

pub fn create_folder(paths: &Paths, id: &str, dir: &str, name: &str) -> Result<String> {
    let name = check_name(name)?;
    let path = resolve(paths, id, dir)?.join(name);
    if path.exists() {
        return Err(Error::InvalidState(format!(
            "Something called {name} is already here."
        )));
    }
    std::fs::create_dir(&path).map_err(Error::io("create", &path))?;
    Ok(join_rel(dir, name))
}

pub fn create_file(paths: &Paths, id: &str, dir: &str, name: &str) -> Result<String> {
    let name = check_name(name)?;
    let path = resolve(paths, id, dir)?.join(name);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => {
                Error::InvalidState(format!("Something called {name} is already here."))
            }
            _ => Error::io("create", &path)(e),
        })?;
    Ok(join_rel(dir, name))
}

/// Renames in place. Never replaces something that's already there.
pub fn rename(paths: &Paths, id: &str, rel: &str, new_name: &str) -> Result<String> {
    let new_name = check_name(new_name)?;
    let from = resolve(paths, id, rel)?;
    not_settings(paths, id, &from)?;
    let dir = parent_of(rel);
    let to = resolve(paths, id, dir)?.join(new_name);
    if to.exists() && !same_file(&from, &to) {
        return Err(Error::InvalidState(format!(
            "Something called {new_name} is already here."
        )));
    }
    std::fs::rename(&from, &to).map_err(Error::io("rename", &from))?;
    Ok(join_rel(dir, new_name))
}

/// Renaming "a" to "A" on a case-insensitive disk is the same file.
fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Moves items into another folder. Never replaces; a folder can't go inside itself.
/// Returns how many moved.
pub fn move_into(paths: &Paths, id: &str, rels: &[String], dest_dir: &str) -> Result<usize> {
    let dest = resolve(paths, id, dest_dir)?;
    if !dest.is_dir() {
        return Err(Error::InvalidState("Move things into a folder.".into()));
    }
    let mut moved = 0;
    for rel in rels {
        let from = resolve(paths, id, rel)?;
        not_settings(paths, id, &from)?;
        let name = from
            .file_name()
            .ok_or_else(|| Error::InvalidState("Can't move the top folder.".into()))?;
        let to = dest.join(name);
        // "plugins" can't move into "plugins" or "plugins/inner".
        if format!("{}/", dest_dir.trim_matches('/'))
            .starts_with(&format!("{}/", rel.trim_matches('/')))
        {
            return Err(Error::InvalidState(format!(
                "{} can't go inside itself.",
                name.to_string_lossy()
            )));
        }
        // Already there: nothing to do.
        if to == from {
            continue;
        }
        if to.exists() {
            return Err(Error::InvalidState(format!(
                "Something called {} is already in that folder.",
                name.to_string_lossy()
            )));
        }
        std::fs::rename(&from, &to).map_err(Error::io("move", &from))?;
        moved += 1;
    }
    Ok(moved)
}

/// Copies an item beside itself as "name copy.ext", then "name copy 2.ext".
pub fn duplicate(paths: &Paths, id: &str, rel: &str) -> Result<String> {
    let from = resolve(paths, id, rel)?;
    let dir = parent_of(rel);
    let dir_path = resolve(paths, id, dir)?;
    let name = from
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (stem, ext) = split_ext(&name);
    let first = format!("{stem} copy{ext}");
    let copy = free_name(&dir_path, &first, |stem, n, ext| {
        let stem = stem.trim_end_matches(" copy");
        format!("{stem} copy {}{ext}", n + 1)
    });
    copy_recursive(&from, &dir_path.join(&copy))?;
    Ok(join_rel(dir, &copy))
}

/// Copies a file or folder. Links are copied as links, never followed.
pub fn copy_recursive(from: &Path, to: &Path) -> Result<()> {
    let meta = std::fs::symlink_metadata(from).map_err(Error::io("read", from))?;
    if meta.file_type().is_symlink() {
        #[cfg(unix)]
        {
            let target = std::fs::read_link(from).map_err(Error::io("read", from))?;
            std::os::unix::fs::symlink(target, to).map_err(Error::io("copy", to))?;
        }
        return Ok(());
    }
    if meta.is_dir() {
        std::fs::create_dir_all(to).map_err(Error::io("create", to))?;
        for entry in std::fs::read_dir(from)
            .map_err(Error::io("read", from))?
            .flatten()
        {
            copy_recursive(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else if meta.is_file() {
        std::fs::copy(from, to)
            .map(|_| ())
            .map_err(Error::io("copy", to))
    } else {
        // Sockets, pipes and devices: nothing a server's files should hold.
        Ok(())
    }
}

/// Copies files and folders from this computer into a folder, renaming instead of
/// replacing ("name (2).ext"). Returns the names they got.
pub fn import(paths: &Paths, id: &str, dest_dir: &str, sources: &[PathBuf]) -> Result<Vec<String>> {
    let dest = resolve(paths, id, dest_dir)?;
    let mut names = Vec::new();
    for source in sources {
        let name = source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| Error::InvalidState("That can't be imported.".into()))?;
        // Copying the server's own folder into itself would never end.
        if let (Ok(real_source), Ok(real_dest)) = (source.canonicalize(), dest.canonicalize())
            && real_dest.starts_with(&real_source)
        {
            return Err(Error::InvalidState(format!(
                "{name} can't be copied into itself."
            )));
        }
        let free = free_name(&dest, &name, |stem, n, ext| {
            format!("{stem} ({}){ext}", n + 1)
        });
        copy_recursive(source, &dest.join(&free))?;
        names.push(free);
    }
    Ok(names)
}

/// Copies files and folders out of the server's folder into `dest`, a folder on this
/// computer, renaming instead of replacing ("name (2).ext"). Returns where they went.
pub fn export(paths: &Paths, id: &str, rels: &[String], dest: &Path) -> Result<Vec<PathBuf>> {
    if !dest.is_dir() {
        return Err(Error::InvalidState("Export into a folder.".into()));
    }
    let real_dest = dest.canonicalize().map_err(Error::io("open", dest))?;
    let mut written = Vec::new();
    for rel in rels {
        if rel.trim_matches(['/', '.', ' ']).is_empty() {
            return Err(Error::InvalidState(
                "Pick files or folders to export.".into(),
            ));
        }
        let source = resolve(paths, id, rel)?;
        let name = source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| Error::InvalidState("That can't be exported.".into()))?;
        // A folder copied into itself would never end.
        if let Ok(real_source) = source.canonicalize()
            && real_dest.starts_with(&real_source)
        {
            return Err(Error::InvalidState(format!(
                "{name} can't be copied into itself."
            )));
        }
        let free = free_name(dest, &name, |stem, n, ext| {
            format!("{stem} ({}){ext}", n + 1)
        });
        let to = dest.join(&free);
        copy_recursive(&source, &to)?;
        written.push(to);
    }
    Ok(written)
}

/// The total size of a file or folder (links count as their own size).
pub fn size_of(path: &Path) -> u64 {
    walkdir::WalkDir::new(path)
        .into_iter()
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

#[cfg(test)]
mod tests;

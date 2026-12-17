//! Archives in the file manager: making zip and tar(.gz) files, and extracting them.

use std::path::{Path, PathBuf};

use chrono::Local;

use crate::storage::paths::Paths;
use crate::{Error, Result};

use super::{
    check_existing_name, check_name, join_inside, join_rel, not_settings, parent_of, resolve, taken,
};

/// The most an archive may unpack to, whatever it says about itself: a small archive
/// that unpacks to more (a "zip bomb") stops there. Less when the disk has less free.
pub const MAX_UNPACKED_BYTES: u64 = 64 * 1024 * 1024 * 1024;
/// The most files and folders an archive may hold.
pub const MAX_ENTRIES: u64 = 1_000_000;

/// What unpacking `archive` into `dir` may write: [`MAX_UNPACKED_BYTES`], or the free
/// space on `dir`'s disk when that's less.
pub(crate) fn unpack_budget(dir: &Path) -> u64 {
    crate::server::tools::free_space(dir)
        .map_or(MAX_UNPACKED_BYTES, |free| free.min(MAX_UNPACKED_BYTES))
}

fn too_big() -> std::io::Error {
    std::io::Error::other(
        "it unpacks to more than there's room for (or more than 64 GB); it may be damaged",
    )
}

fn too_many() -> Error {
    Error::InvalidState(format!(
        "That archive holds more than {MAX_ENTRIES} files, so Raptr won't unpack it."
    ))
}

/// A reader that fails once more than `left` bytes have come through it, so a
/// compressed stream can't unpack to more than its budget.
pub(crate) struct Budget<R> {
    inner: R,
    left: u64,
}

impl<R> Budget<R> {
    pub fn new(inner: R, bytes: u64) -> Self {
        Self { inner, left: bytes }
    }
}

impl<R: std::io::Read> std::io::Read for Budget<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.left = self.left.checked_sub(n as u64).ok_or_else(too_big)?;
        Ok(n)
    }
}

/// A tar entry's mode as permissions (Unix: the read, write and run bits only, and
/// always readable and writable by Raptr).
fn file_permissions(mode: u32) -> Option<std::fs::Permissions> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        Some(std::fs::Permissions::from_mode(mode & 0o777 | 0o600))
    }
    #[cfg(not(unix))]
    {
        let _ = mode;
        None
    }
}

/// Counts entries against [`MAX_ENTRIES`].
pub(crate) fn count_entry(count: &mut u64) -> Result<()> {
    *count += 1;
    if *count > MAX_ENTRIES {
        Err(too_many())
    } else {
        Ok(())
    }
}

pub fn is_archive(name: &str) -> bool {
    let name = name.to_lowercase();
    [".zip", ".tar", ".tar.gz", ".tgz", ".gz"]
        .iter()
        .any(|ext| name.ends_with(ext))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveFormat {
    Zip,
    TarGz,
    Tar,
}

impl ArchiveFormat {
    pub fn extension(self) -> &'static str {
        match self {
            ArchiveFormat::Zip => ".zip",
            ArchiveFormat::TarGz => ".tar.gz",
            ArchiveFormat::Tar => ".tar",
        }
    }
}

/// Packs items from `dir` into an archive beside them, named `name` (or
/// `archive-<time>`), with "-2", "-3", … if taken. Returns the archive's path.
pub fn compress(
    paths: &Paths,
    id: &str,
    dir: &str,
    names: &[String],
    format: ArchiveFormat,
    name: Option<&str>,
) -> Result<String> {
    let dir_path = resolve(paths, id, dir)?;
    let mut items = Vec::new();
    for item in names {
        let path = resolve(paths, id, &join_rel(dir, check_existing_name(item)?))?;
        items.push((item.clone(), path));
    }
    let base = match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => check_name(n)?
            .trim_end_matches(format.extension())
            .to_string(),
        None => format!("archive-{}", Local::now().format("%Y-%m-%d_%H-%M-%S")),
    };
    let archive = (1..)
        .map(|n| {
            if n == 1 {
                format!("{base}{}", format.extension())
            } else {
                format!("{base}-{n}{}", format.extension())
            }
        })
        .find(|candidate| !taken(&dir_path.join(candidate)))
        .expect("some name is free");
    let out = join_inside(&dir_path, &archive)?;
    // A new file only: never write through something already there (a symlink).
    let file = create_new(&out)?;
    let written = match format {
        ArchiveFormat::Zip => zip_to(&items, file, &out),
        ArchiveFormat::TarGz | ArchiveFormat::Tar => {
            tar_to(&items, file, &out, format == ArchiveFormat::TarGz)
        }
    };
    if written.is_err() {
        let _ = std::fs::remove_file(&out);
    }
    written?;
    Ok(join_rel(dir, &archive))
}

fn create_new(path: &Path) -> Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(Error::io("create", path))
}

/// Zips items into `out` (a file on this computer the person picked).
pub(crate) fn zip_items(items: &[(String, PathBuf)], out: &Path) -> Result<()> {
    let file = std::fs::File::create(out).map_err(Error::io("create", out))?;
    zip_to(items, file, out)
}

fn zip_to(items: &[(String, PathBuf)], file: std::fs::File, out: &Path) -> Result<()> {
    let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    for (name, path) in items {
        for entry in walkdir::WalkDir::new(path) {
            let entry = entry.map_err(|e| Error::Other(e.to_string()))?;
            let rel = entry.path().strip_prefix(path).expect("under path");
            let inside = if rel.as_os_str().is_empty() {
                name.clone()
            } else {
                format!("{name}/{}", rel.to_string_lossy().replace('\\', "/"))
            };
            if entry.file_type().is_dir() {
                zip.add_directory(format!("{inside}/"), options)
                    .map_err(|e| Error::Other(e.to_string()))?;
            } else if entry.file_type().is_file() {
                zip.start_file(inside, options)
                    .map_err(|e| Error::Other(e.to_string()))?;
                let mut source =
                    std::fs::File::open(entry.path()).map_err(Error::io("read", entry.path()))?;
                std::io::copy(&mut source, &mut zip).map_err(Error::io("write", out))?;
            }
        }
    }
    zip.finish().map_err(|e| Error::Other(e.to_string()))?;
    Ok(())
}

fn tar_to(items: &[(String, PathBuf)], file: std::fs::File, out: &Path, gzip: bool) -> Result<()> {
    let writer: Box<dyn std::io::Write> = if gzip {
        Box::new(flate2::write::GzEncoder::new(
            file,
            flate2::Compression::default(),
        ))
    } else {
        Box::new(file)
    };
    let mut tar = tar::Builder::new(writer);
    tar.follow_symlinks(false);
    for (name, path) in items {
        if path.is_dir() {
            tar.append_dir_all(name, path)
                .map_err(Error::io("pack", path))?;
        } else {
            tar.append_path_with_name(path, name)
                .map_err(Error::io("pack", path))?;
        }
    }
    tar.into_inner()
        .map_err(Error::io("write", out))?
        .flush()
        .map_err(Error::io("write", out))?;
    Ok(())
}

/// Unpacks an archive into its own folder, replacing files with the same names.
/// Entries that would land outside the folder, links (symbolic and hard), and the
/// server's settings (`raptr.toml`) are skipped. One that unpacks to more than
/// [`unpack_budget`] or holds more than [`MAX_ENTRIES`] stops with an error.
pub fn extract(paths: &Paths, id: &str, rel: &str) -> Result<usize> {
    let archive = resolve(paths, id, rel)?;
    let dir = resolve(paths, id, parent_of(rel))?;
    let root = paths.server(id);
    let real_root = root.canonicalize().map_err(Error::io("open", &root))?;
    // The settings change in Raptr only: an archive can't bring its own.
    let settings = |path: &Path| not_settings(paths, id, path).is_err();
    let budget = unpack_budget(&dir);
    let lower = rel.to_lowercase();
    let file = std::fs::File::open(&archive).map_err(Error::io("open", &archive))?;
    if lower.ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(file)
            .map_err(|e| Error::Other(format!("the zip is damaged: {e}")))?;
        if zip.len() as u64 > MAX_ENTRIES {
            return Err(too_many());
        }
        let mut left = budget;
        let mut count = 0;
        for i in 0..zip.len() {
            let mut entry = zip
                .by_index(i)
                .map_err(|e| Error::Other(format!("couldn't unpack: {e}")))?;
            // Names that climb out (or are absolute, or a drive) are skipped; so are
            // links, which could point anywhere.
            let Some(out) = entry
                .enclosed_name()
                .and_then(|inside| join_inside(&dir, inside).ok())
            else {
                continue;
            };
            if entry.is_dir() {
                super::make_dir_inside(&real_root, &out)?;
            } else if entry.is_file() && !entry.is_symlink() && !settings(&out) {
                if entry.size() > left {
                    return Err(Error::io("unpack", &archive)(too_big()));
                }
                // Written beside and renamed over: a symlink at `out` is replaced, and
                // its folder must really be inside the server's.
                let mut limited = Budget::new(&mut entry, left);
                super::copy_inside(&real_root, &out, &mut limited, None)?;
                left = limited.left;
                count += 1;
            }
        }
        Ok(count)
    } else if lower.ends_with(".tar") || lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        let reader: Box<dyn std::io::Read> = if lower.ends_with(".tar") {
            Box::new(file)
        } else {
            Box::new(flate2::read::GzDecoder::new(file))
        };
        let mut tar = tar::Archive::new(Budget::new(reader, budget));
        let mut seen = 0;
        let mut count = 0;
        for entry in tar.entries().map_err(Error::io("read", &archive))? {
            let mut entry = entry.map_err(Error::io("read", &archive))?;
            count_entry(&mut seen)?;
            let kind = entry.header().entry_type();
            // Names that climb out (or are absolute, or a drive) are skipped.
            let Some(out) = entry
                .path()
                .ok()
                .and_then(|inside| join_inside(&dir, inside).ok())
            else {
                continue;
            };
            if kind.is_dir() {
                super::make_dir_inside(&real_root, &out)?;
            } else if kind.is_file() || kind == tar::EntryType::Continuous {
                if settings(&out) {
                    continue;
                }
                let permissions = entry.header().mode().ok().and_then(file_permissions);
                // Written beside and renamed over, as for a zip.
                super::copy_inside(&real_root, &out, &mut entry, permissions)?;
                count += 1;
            }
            // Links (symbolic and hard), devices and pipes are skipped: a link could
            // point anywhere.
        }
        Ok(count)
    } else if lower.ends_with(".gz") {
        let name = archive
            .file_name()
            .map(|n| {
                n.to_string_lossy()
                    .trim_end_matches(".gz")
                    .trim_end_matches(".GZ")
                    .to_string()
            })
            .unwrap_or_default();
        let out = join_inside(&dir, check_name(&name)?)?;
        not_settings(paths, id, &out)?;
        // Into a new file, then renamed over: a symlink at `out` is replaced, not
        // written through.
        let mut reader = Budget::new(flate2::read::GzDecoder::new(file), budget);
        super::copy_inside(&real_root, &out, &mut reader, None)?;
        Ok(1)
    } else {
        Err(Error::InvalidState(
            "Raptr can unpack .zip, .tar, .tar.gz and .gz files.".into(),
        ))
    }
}

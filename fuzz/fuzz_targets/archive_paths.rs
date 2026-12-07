#![no_main]

//! Entry names from archives: the path checks on their own, and unpacking a zip and a
//! tar with those names the ways Raptr does (the file manager's "Unpack", uploading a
//! world, importing a server or unpacking a download), which must never put a file
//! outside the folder.
//!
//! The input is one entry per line; `name->target` makes a symlink.

use std::io::Write as _;
use std::path::{Component, Path, PathBuf};

use libfuzzer_sys::fuzz_target;
use raptr_core::fuzzing;
use raptr_core::minecraft::worlds;
use raptr_core::storage::files;
use raptr_core::storage::paths::Paths;

/// How deep the scratch folder is, so a name that climbs out with `..` still lands
/// inside the scratch area (and the check below catches it) instead of the real disk.
const DEPTH: usize = 12;

struct Entry<'a> {
    name: &'a str,
    link: Option<&'a str>,
}

fn check_clean(path: &Path) {
    assert!(!path.as_os_str().is_empty());
    for c in path.components() {
        assert!(
            matches!(c, Component::Normal(_)),
            "unsafe part {c:?} in {path:?}"
        );
    }
}

/// Whether unpacking this name could only ever touch the scratch area: it climbs at
/// most `DEPTH - 2` levels, and an absolute one starts with a name that doesn't exist
/// at the root (where, on any CI machine, it can't be created either).
fn contained(name: &str) -> bool {
    let ups = name.split(['/', '\\']).filter(|p| *p == "..").count();
    if ups > DEPTH - 2 {
        return false;
    }
    match name.strip_prefix(['/', '\\']) {
        Some(rest) => {
            let first = rest
                .split(['/', '\\'])
                .find(|p| !p.is_empty())
                .unwrap_or("");
            !first.is_empty() && !Path::new("/").join(first).exists() && !first.contains(':')
        }
        None => !name.contains(':'),
    }
}

fn zip_bytes(entries: &[Entry]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for e in entries {
        let ok = match e.link {
            Some(target) => zip.add_symlink(e.name, target, options).is_ok(),
            None => zip.start_file(e.name, options).is_ok() && zip.write_all(b"x").is_ok(),
        };
        if !ok {
            return Vec::new();
        }
    }
    zip.finish().map(|c| c.into_inner()).unwrap_or_default()
}

/// A tar with the names exactly as given (the `tar` crate's builder would clean them).
fn tar_bytes(entries: &[Entry]) -> Vec<u8> {
    let mut tar = tar::Builder::new(Vec::new());
    for e in entries {
        let mut header = tar::Header::new_gnu();
        let name = e.name.as_bytes();
        if name.is_empty() || name.len() >= 100 {
            continue;
        }
        header.as_gnu_mut().unwrap().name[..name.len()].copy_from_slice(name);
        header.set_mode(0o644);
        match e.link {
            Some(target) => {
                let target = target.as_bytes();
                if target.len() >= 100 {
                    continue;
                }
                header.set_entry_type(tar::EntryType::Symlink);
                header.as_gnu_mut().unwrap().linkname[..target.len()].copy_from_slice(target);
                header.set_size(0);
                header.set_cksum();
                tar.append(&header, &[][..]).unwrap();
            }
            None => {
                header.set_entry_type(tar::EntryType::Regular);
                header.set_size(1);
                header.set_cksum();
                tar.append(&header, &b"x"[..]).unwrap();
            }
        }
    }
    tar.into_inner().unwrap_or_default()
}

/// A scratch folder deep enough that climbing out with `..` still lands in it.
fn scratch() -> (tempfile::TempDir, PathBuf) {
    let scratch = tempfile::tempdir().unwrap();
    let mut root = scratch.path().to_path_buf();
    for i in 0..DEPTH {
        root.push(format!("d{i}"));
    }
    std::fs::create_dir_all(&root).unwrap();
    (scratch, root)
}

/// Lets the walk (and the clean-up) into folders an archive unpacked without
/// permissions for their owner (a tar entry for a folder with mode 644).
fn open_up(scratch: &Path) {
    use std::os::unix::fs::PermissionsExt as _;
    for _ in 0..64 {
        let locked = walkdir::WalkDir::new(scratch)
            .follow_links(false)
            .into_iter()
            .find_map(|e| e.err().and_then(|e| e.path().map(Path::to_path_buf)));
        match locked {
            Some(path) => {
                // A folder without the `x` bit hides its children, so open its parent too.
                for p in [path.parent().unwrap_or(scratch), &path] {
                    let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700));
                }
            }
            None => return,
        }
    }
}

/// Every file in the scratch area must be inside `allowed` (or be the archive itself).
fn check_inside(scratch: &Path, allowed: &Path, archive: &Path) {
    let scratch = scratch.canonicalize().unwrap();
    open_up(&scratch);
    let allowed = allowed
        .canonicalize()
        .unwrap_or_else(|_| allowed.to_path_buf());
    let archive = archive.canonicalize().unwrap();
    for entry in walkdir::WalkDir::new(&scratch).follow_links(false) {
        let entry = entry.unwrap();
        if entry.file_type().is_dir() || entry.path() == archive {
            continue;
        }
        assert!(
            entry.path().starts_with(&allowed),
            "{} landed outside {}",
            entry.path().display(),
            allowed.display()
        );
    }
}

/// Unpacks `bytes` (called `name`) through the file manager's "Unpack".
fn unpack_in_files(name: &str, bytes: &[u8]) {
    let (scratch, root) = scratch();
    let paths = Paths::at(root);
    let server = paths.server("s");
    std::fs::create_dir_all(&server).unwrap();
    std::fs::write(server.join(name), bytes).unwrap();
    let _ = files::extract(&paths, "s", name);
    check_inside(scratch.path(), &server, &server.join(name));
}

/// Unpacks `bytes` (called `name`) the way a download or an imported server is
/// unpacked, or, for a zip, as an uploaded world.
fn unpack_elsewhere(name: &str, bytes: &[u8]) {
    let (scratch, root) = scratch();
    let archive = root.join(name);
    std::fs::write(&archive, bytes).unwrap();
    let dest = root.join("out");
    let _ = fuzzing::unpack_download(&archive, &dest);
    check_inside(scratch.path(), &dest, &archive);
    if name.ends_with(".zip") {
        let _ = std::fs::remove_dir_all(&dest);
        if worlds::unzip(&archive, &dest).is_ok() {
            // A world zip with a link or a name that climbs out is refused whole.
            for entry in walkdir::WalkDir::new(&dest) {
                assert!(!entry.unwrap().path_is_symlink(), "a world kept a link");
            }
        }
        check_inside(scratch.path(), &dest, &archive);
    }
}

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let entries: Vec<Entry> = text
        .lines()
        .take(8)
        .map(|line| match line.split_once("->") {
            Some((name, link)) => Entry {
                name,
                link: Some(link),
            },
            None => Entry {
                name: line,
                link: None,
            },
        })
        .collect();

    for e in &entries {
        if let Some(clean) = fuzzing::backup_entry_path(e.name) {
            assert!(!clean.contains(['\\', '\0']));
            check_clean(Path::new(&clean));
        }
        if let Some(clean) = fuzzing::modpack_path(e.name) {
            check_clean(&clean);
            assert_ne!(clean, Path::new("raptr.toml"));
        }
        if let Ok(name) = files::check_name(e.name) {
            assert!(!name.contains(['/', '\\']) && name != "." && name != "..");
        }
    }

    if entries.is_empty()
        || !entries
            .iter()
            .all(|e| contained(e.name) && e.link.is_none_or(contained))
    {
        return;
    }
    let zip = zip_bytes(&entries);
    if !zip.is_empty() {
        unpack_in_files("a.zip", &zip);
        unpack_elsewhere("a.zip", &zip);
    }
    let tar = tar_bytes(&entries);
    if !tar.is_empty() {
        unpack_in_files("a.tar", &tar);
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&tar).unwrap();
        unpack_elsewhere("a.tar.gz", &gz.finish().unwrap());
    }
});

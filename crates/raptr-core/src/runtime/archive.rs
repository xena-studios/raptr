//! Helpers for install steps: unpacking archives into a server's folder.

use std::path::Path;

use crate::{Error, Result};

/// Unpacks `archive` and copies `subfolder` of it ("" for everything) into `folder`.
/// Files named in `keep` that already exist are left alone, so an update never resets
/// the server's settings.
pub fn extract_into(
    archive: &Path,
    subfolder: &str,
    folder: &Path,
    staging: &Path,
    keep: &[String],
) -> Result<()> {
    crate::runtime::java::extract_without_links(archive, staging)?;
    let source = staging.join(subfolder);
    if !source.is_dir() {
        return Err(Error::Other(format!(
            "the download doesn't contain {subfolder}"
        )));
    }
    // What's in the folder may come from the server (or its container): every write
    // checks it lands inside, and replaces files instead of writing through symlinks.
    let real_root = folder.canonicalize().map_err(Error::io("open", folder))?;
    for entry in walkdir::WalkDir::new(&source).min_depth(1) {
        let entry = entry.map_err(|e| Error::Other(e.to_string()))?;
        let rel = entry.path().strip_prefix(&source).expect("under source");
        let dest = folder.join(rel);
        if entry.file_type().is_dir() {
            crate::storage::files::make_dir_inside(&real_root, &dest)?;
        } else if entry.file_type().is_file() {
            let rel_name = rel.to_string_lossy().replace('\\', "/");
            if dest.exists() && keep.contains(&rel_name) {
                continue;
            }
            let mut from = std::fs::File::open(entry.path()).map_err(Error::io("copy", &dest))?;
            let permissions = from.metadata().ok().map(|m| m.permissions());
            crate::storage::files::copy_inside(&real_root, &dest, &mut from, permissions)?;
        }
    }
    let _ = std::fs::remove_dir_all(staging);
    Ok(())
}

/// Sets the executable bits (Unix). Archives made on Windows don't carry them.
pub fn make_executable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(path) {
            let mut perms = meta.permissions();
            perms.set_mode(perms.mode() | 0o755);
            let _ = std::fs::set_permissions(path, perms);
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn extracts_a_subfolder_and_keeps_settings() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("a.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, body) in [
            ("1462/Linux/server.bin", "new bin"),
            ("1462/Linux/server.properties", "defaults"),
            ("1462/Windows/x.exe", "win"),
        ] {
            zip.start_file(name, options).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();

        let folder = dir.path().join("server");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("server.properties"), "mine").unwrap();
        std::fs::write(folder.join("server.bin"), "old bin").unwrap();
        extract_into(
            &archive,
            "1462/Linux",
            &folder,
            &dir.path().join("stage"),
            &["server.properties".into()],
        )
        .unwrap();

        assert_eq!(
            std::fs::read_to_string(folder.join("server.bin")).unwrap(),
            "new bin"
        );
        assert_eq!(
            std::fs::read_to_string(folder.join("server.properties")).unwrap(),
            "mine"
        );
        assert!(!folder.join("x.exe").exists());
    }

    /// A folder the server swapped for a symlink can't lead an update's files outside.
    #[cfg(unix)]
    #[test]
    fn never_writes_through_a_planted_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("a.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, body) in [("libs/x.jar", "jar"), ("server.bin", "bin")] {
            zip.start_file(name, options).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();

        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret"), "mine").unwrap();
        let folder = dir.path().join("server");
        std::fs::create_dir_all(&folder).unwrap();
        std::os::unix::fs::symlink(&outside, folder.join("libs")).unwrap();
        // A file symlink is replaced, not written through.
        std::os::unix::fs::symlink(outside.join("secret"), folder.join("server.bin")).unwrap();

        let result = extract_into(&archive, "", &folder, &dir.path().join("stage"), &[]);
        assert!(result.is_err());
        assert!(!outside.join("x.jar").exists());
        assert_eq!(
            std::fs::read_to_string(outside.join("secret")).unwrap(),
            "mine"
        );
    }
}

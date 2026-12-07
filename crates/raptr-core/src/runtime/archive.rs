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
    crate::runtime::java::extract(archive, staging)?;
    let source = staging.join(subfolder);
    if !source.is_dir() {
        return Err(Error::Other(format!(
            "the download doesn't contain {subfolder}"
        )));
    }
    for entry in walkdir::WalkDir::new(&source).min_depth(1) {
        let entry = entry.map_err(|e| Error::Other(e.to_string()))?;
        let rel = entry.path().strip_prefix(&source).expect("under source");
        let dest = folder.join(rel);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&dest).map_err(Error::io("create folder", &dest))?;
        } else {
            let rel_name = rel.to_string_lossy().replace('\\', "/");
            if dest.exists() && keep.contains(&rel_name) {
                continue;
            }
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(Error::io("create folder", parent))?;
            }
            std::fs::copy(entry.path(), &dest).map_err(Error::io("copy", &dest))?;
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
}

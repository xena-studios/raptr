//! What survives an app update: the servers it stopped, started again on the next
//! launch. The update itself is the desktop app's (Tauri's updater, signed releases).

use std::path::PathBuf;

use crate::storage::paths::Paths;
use crate::{Error, Result};

fn resume_file(paths: &Paths) -> PathBuf {
    paths.root().join("cache").join("resume.json")
}

/// Remembers the servers running before an update restarts the app.
pub fn remember_running(paths: &Paths, ids: &[String]) -> Result<()> {
    let file = resume_file(paths);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(Error::io("create folder", dir))?;
    }
    let text = serde_json::to_vec(ids).map_err(|e| Error::Other(e.to_string()))?;
    crate::storage::store::write_atomic(&file, &text)
}

/// The servers an update stopped (once: the list is removed).
pub fn take_resume(paths: &Paths) -> Vec<String> {
    let path = resume_file(paths);
    let ids = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_resume_list_is_read_once() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        assert!(take_resume(&paths).is_empty());
        remember_running(&paths, &["a".into(), "b".into()]).unwrap();
        assert_eq!(take_resume(&paths), vec!["a".to_string(), "b".to_string()]);
        assert!(take_resume(&paths).is_empty());
    }
}

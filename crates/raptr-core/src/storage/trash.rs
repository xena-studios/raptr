//! The trash: everything deleted in the file manager goes here first, for 7 days, so
//! it can be put back. It lives outside the server's folder (`<data>/trash/<id>/`, or beside the servers when they're kept elsewhere), so
//! the server, its backups and exports never see it.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

use crate::storage::files::{self, parent_of};
use crate::storage::paths::Paths;
use crate::{Error, Result};

/// How long deleted things are kept.
pub const KEEP_DAYS: i64 = 7;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrashEntry {
    pub id: String,
    /// Where it was, relative to the server folder.
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub deleted_at: DateTime<Local>,
}

impl TrashEntry {
    /// "goes in 5 days" / "goes within a day".
    pub fn expires_in(&self) -> String {
        let left = (self.deleted_at + chrono::Duration::days(KEEP_DAYS) - Local::now()).num_hours();
        let days = (left as f64 / 24.0).ceil() as i64;
        if days <= 1 {
            "goes within a day".into()
        } else {
            format!("goes in {days} days")
        }
    }

    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

fn dir(paths: &Paths, id: &str) -> PathBuf {
    paths.trash_root().join(id)
}

fn entry_dir(paths: &Paths, id: &str, entry: &str) -> Result<PathBuf> {
    if entry.is_empty() || !entry.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(Error::InvalidState("That isn't in the trash.".into()));
    }
    Ok(dir(paths, id).join(entry))
}

/// Moves items to the trash. Returns their entries.
pub fn delete(paths: &Paths, id: &str, rels: &[String]) -> Result<Vec<TrashEntry>> {
    let mut entries = Vec::new();
    for rel in rels {
        let from = files::resolve(paths, id, rel)?;
        files::not_settings(paths, id, &from)?;
        if from == paths.server(id) {
            return Err(Error::InvalidState(
                "The server's own folder can't be deleted here.".into(),
            ));
        }
        let meta = std::fs::symlink_metadata(&from).map_err(Error::io("read", &from))?;
        let entry_id = format!(
            "{}-{:08x}",
            Local::now().format("%Y%m%d%H%M%S%3f"),
            rand_suffix(rel)
        );
        let holder = entry_dir(paths, id, &entry_id)?.join("item");
        std::fs::create_dir_all(&holder).map_err(Error::io("create folder", &holder))?;
        let name = from
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_default();
        let size = if meta.is_dir() {
            files::size_of(&from)
        } else {
            meta.len()
        };
        let entry = TrashEntry {
            id: entry_id,
            path: rel.trim_matches('/').to_string(),
            is_dir: meta.is_dir(),
            size,
            deleted_at: Local::now(),
        };
        // entry.json first: what's moved in is never in the trash without it (invisible,
        // so it couldn't be put back).
        let entry_folder = entry_dir(paths, id, &entry.id)?;
        let meta_path = entry_folder.join("entry.json");
        let json = serde_json::to_string_pretty(&entry).map_err(|e| Error::Other(e.to_string()))?;
        let written = crate::storage::store::write_atomic(&meta_path, json.as_bytes())
            .and_then(|()| move_path(&from, &holder.join(&name)));
        if let Err(e) = written {
            // Don't leave an entry that holds nothing. One whose copy got in stays: the
            // original may be partly deleted.
            if std::fs::symlink_metadata(holder.join(&name)).is_err() {
                let _ = std::fs::remove_dir_all(&entry_folder);
            }
            return Err(e);
        }
        entries.push(entry);
    }
    Ok(entries)
}

/// A little uniqueness for entry ids deleted in the same millisecond.
fn rand_suffix(seed: &str) -> u32 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    seed.hash(&mut h);
    std::time::SystemTime::now().hash(&mut h);
    std::process::id().hash(&mut h);
    h.finish() as u32
}

/// Renames, or copies and deletes when the trash is on another disk. Any other
/// failure (in use, no permission) is an error: copying then deleting wouldn't do
/// better, and could leave half of it in each place.
fn move_path(from: &Path, to: &Path) -> Result<()> {
    match std::fs::rename(from, to) {
        Ok(()) => return Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {}
        Err(e) => return Err(Error::io("move", from)(e)),
    }
    files::copy_new(from, to)?;
    let removed = if from.is_dir() {
        std::fs::remove_dir_all(from)
    } else {
        std::fs::remove_file(from)
    };
    removed.map_err(Error::io("delete", from))
}

/// Everything in the trash, newest first.
pub fn list(paths: &Paths, id: &str) -> Vec<TrashEntry> {
    let Ok(entries) = std::fs::read_dir(dir(paths, id)) else {
        return Vec::new();
    };
    let mut list: Vec<TrashEntry> = entries
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path().join("entry.json")).ok())
        .filter_map(|text| serde_json::from_str(&text).ok())
        .collect();
    list.sort_by_key(|e| std::cmp::Reverse(e.deleted_at));
    list
}

/// Puts an entry back where it was. If something new is there, it comes back beside
/// it as "name (restored).ext". Returns where it went.
pub fn restore(paths: &Paths, id: &str, entry: &str) -> Result<String> {
    let holder = entry_dir(paths, id, entry)?;
    let meta: TrashEntry = std::fs::read_to_string(holder.join("entry.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .ok_or_else(|| Error::InvalidState("That isn't in the trash any more.".into()))?;
    let parent_rel = parent_of(&meta.path).to_string();
    // Check where the folder would land before making it, and again once it exists.
    let parent = files::resolve(paths, id, &parent_rel)?;
    std::fs::create_dir_all(&parent).map_err(Error::io("create folder", &parent))?;
    files::resolve(paths, id, &parent_rel)?;
    let name = meta.name().to_string();
    let mut target_name = name.clone();
    let taken = |name: &str| std::fs::symlink_metadata(parent.join(name)).is_ok();
    if taken(&target_name) {
        let (stem, ext) = match name.rfind('.') {
            Some(0) | None => (name.as_str(), ""),
            Some(i) => name.split_at(i),
        };
        target_name = format!("{stem} (restored){ext}");
        let mut n = 2;
        while taken(&target_name) {
            target_name = format!("{stem} (restored {n}){ext}");
            n += 1;
        }
    }
    let to = files::join_inside(&parent, &target_name)?;
    move_path(&files::join_inside(&holder.join("item"), &name)?, &to)?;
    let _ = std::fs::remove_dir_all(&holder);
    Ok(if parent_rel.is_empty() {
        target_name
    } else {
        format!("{parent_rel}/{target_name}")
    })
}

/// Deletes an entry for good.
pub fn purge(paths: &Paths, id: &str, entry: &str) -> Result<()> {
    let holder = entry_dir(paths, id, entry)?;
    std::fs::remove_dir_all(&holder).map_err(Error::io("delete", &holder))
}

pub fn empty(paths: &Paths, id: &str) -> Result<()> {
    let dir = dir(paths, id);
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Error::io("delete", &dir)(e)),
    }
}

/// Deletes entries older than [`KEEP_DAYS`]. Returns how many went.
pub fn prune(paths: &Paths, id: &str) -> usize {
    let cutoff = Local::now() - chrono::Duration::days(KEEP_DAYS);
    list(paths, id)
        .into_iter()
        .filter(|e| e.deleted_at < cutoff)
        .filter(|e| purge(paths, id, &e.id).is_ok())
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_restore_purge() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        let root = paths.server("s");
        std::fs::create_dir_all(root.join("plugins/Essentials")).unwrap();
        std::fs::write(root.join("plugins/Essentials/config.yml"), b"a: 1").unwrap();
        std::fs::write(root.join("ops.json"), b"[]").unwrap();

        let entries = delete(
            &paths,
            "s",
            &["plugins/Essentials".into(), "ops.json".into()],
        )
        .unwrap();
        assert!(!root.join("plugins/Essentials").exists());
        assert_eq!(list(&paths, "s").len(), 2);
        assert_eq!(entries[0].size, 4);

        // Back where it was.
        assert_eq!(
            restore(&paths, "s", &entries[0].id).unwrap(),
            "plugins/Essentials"
        );
        assert_eq!(
            std::fs::read(root.join("plugins/Essentials/config.yml")).unwrap(),
            b"a: 1"
        );

        // Something new took its place: it comes back beside it.
        std::fs::write(root.join("ops.json"), b"new").unwrap();
        assert_eq!(
            restore(&paths, "s", &entries[1].id).unwrap(),
            "ops (restored).json"
        );
        assert_eq!(std::fs::read(root.join("ops.json")).unwrap(), b"new");

        let again = delete(&paths, "s", &["ops.json".into()]).unwrap();
        purge(&paths, "s", &again[0].id).unwrap();
        assert!(list(&paths, "s").is_empty());
        assert!(purge(&paths, "s", "../../x").is_err());
    }
}

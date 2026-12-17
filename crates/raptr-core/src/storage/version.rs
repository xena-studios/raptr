//! The data folder's format: `<data>/version.toml` (`format = 1`) and the steps that
//! bring an older folder up to date.
//!
//! The rule (also in `docs/ARCHITECTURE.md`):
//!
//! - `format` is one number for the whole data folder. A build opens a folder of its own
//!   format or older, and refuses a newer one with a clear message rather than guess.
//! - A change an older build would get wrong (renaming, removing or re-meaning anything
//!   stored, or a new field in a file an older build rewrites and that doesn't keep
//!   unknown fields) bumps [`FORMAT`] and adds a [`Step`] that converts the folder.
//! - The files an older build rewrites wholesale keep fields they don't know
//!   (`#[serde(flatten)] extra`): `settings.toml`, each server's `raptr.toml`,
//!   `databases/state.json`, `backup-destinations.json` and blueprint `state.json`.
//!   A new top-level field there needs no bump.
//! - Steps run in order before anything else is loaded, one at a time, and the marker
//!   is written after each, so a step cut short runs again: steps must be safe to
//!   repeat. They run only while no other Raptr has the folder open.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::storage::paths::Paths;
use crate::{Error, Result};

pub const FILE: &str = "version.toml";

/// The format this build writes.
pub const FORMAT: u32 = 1;

/// What `version.toml` holds.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    /// 0: a folder from before formats were recorded.
    #[serde(default)]
    pub format: u32,
    /// The name its database hosts' containers and volumes carry, when the folder was
    /// moved from the place it had when they were made (see
    /// [`crate::databases::host::scope`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub docker_scope: Option<String>,
    /// Kept as they are for a newer build.
    #[serde(flatten)]
    pub extra: toml::Table,
}

/// One step from the format before `to` to `to`.
pub(crate) struct Step {
    pub to: u32,
    pub what: &'static str,
    pub run: fn(&Paths) -> Result<()>,
}

/// Every step, oldest first.
pub(crate) static STEPS: &[Step] = &[Step {
    to: 1,
    what: "the format of Raptr 0.1",
    // Folders from development builds before 0.1: the loaders already read every older
    // shape (settings outside server folders, old schedules), so there's nothing to do
    // but write the marker.
    run: |_| Ok(()),
}];

fn path(root: &Path) -> PathBuf {
    root.join(FILE)
}

/// The marker, or `None` when there's none yet. A marker that can't be read is an
/// error: the folder's format isn't known.
pub fn read(root: &Path) -> Result<Option<Marker>> {
    let path = path(root);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(Error::io("read", &path)(e)),
    };
    toml::from_str(&text).map(Some).map_err(|e| Error::Config {
        path,
        message: format!(
            "{e}\nRaptr can't tell which version wrote this data folder. Put back {FILE} \
             from a copy of the folder, or write `format = {FORMAT}` in it."
        ),
    })
}

fn write(root: &Path, marker: &Marker) -> Result<()> {
    let text = toml::to_string_pretty(marker).map_err(|e| Error::Other(e.to_string()))?;
    let text = format!(
        "# The format of this Raptr data folder. Raptr updates it; don't change it.\n{text}"
    );
    crate::storage::store::write_atomic(&path(root), text.as_bytes())
}

fn too_new(root: &Path, format: u32) -> Error {
    Error::Other(format!(
        "The data folder {} was used by a newer version of Raptr (data format {format}; \
         this version reads up to {FORMAT}). Update Raptr to open it. Your servers and \
         settings are untouched.",
        root.display()
    ))
}

/// Fails when a newer build wrote the folder (or its marker can't be read). Reads only.
pub fn check(root: &Path) -> Result<()> {
    match read(root)? {
        Some(marker) if marker.format > FORMAT => Err(too_new(root, marker.format)),
        _ => Ok(()),
    }
}

/// Brings the folder up to [`FORMAT`] (writing the marker on first run). Runs before
/// anything else is loaded.
pub(crate) fn prepare(paths: &Paths) -> Result<()> {
    prepare_with(paths, STEPS, FORMAT)
}

fn prepare_with(paths: &Paths, steps: &[Step], current: u32) -> Result<()> {
    let root = paths.root();
    let found = read(root)?;
    let mut marker = found.clone().unwrap_or_default();
    if marker.format > current {
        return Err(too_new(root, marker.format));
    }
    if found.is_some() && marker.format == current {
        return Ok(());
    }
    // Not while another Raptr (an older one, still running) has the folder open.
    let _lock = hold_lock(root)?;
    let from = marker.format;
    for step in steps.iter().filter(|s| s.to > from && s.to <= current) {
        if found.is_some() {
            tracing::info!(
                "updating the data folder to format {} ({})",
                step.to,
                step.what
            );
        }
        (step.run)(paths).map_err(|e| {
            Error::Other(format!(
                "Raptr couldn't update the data folder to format {} ({}): {e}",
                step.to, step.what
            ))
        })?;
        marker.format = step.to;
        write(root, &marker)?;
    }
    marker.format = current;
    write(root, &marker)
}

/// The data folder's lock while steps run, so they never run under another Raptr.
fn hold_lock(root: &Path) -> Result<Option<std::fs::File>> {
    let file = match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("owner.lock"))
    {
        Ok(file) => file,
        Err(_) => return Ok(None),
    };
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Err(Error::InvalidState(
            "Another copy of Raptr has this data folder open. Quit it, then try again: this \
             version needs to update the folder first."
                .into(),
        )),
        // A file system without locks: the control endpoint still decides the owner.
        Err(std::fs::TryLockError::Error(_)) => Ok(None),
    }
}

/// Notes the name database containers carry, for a folder that was just moved.
pub(crate) fn keep_scope(root: &Path, scope: &str) -> Result<()> {
    let mut marker = read(root)?.unwrap_or_default();
    marker.docker_scope = Some(scope.to_string());
    write(root, &marker)?;
    SCOPES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_default()
        .insert(root.to_path_buf(), Some(scope.to_string()));
    Ok(())
}

static SCOPES: Mutex<Option<HashMap<PathBuf, Option<String>>>> = Mutex::new(None);

/// The name database containers carry when it was noted (see [`keep_scope`]).
pub(crate) fn docker_scope(root: &Path) -> Option<String> {
    let mut cache = SCOPES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(known) = cache.as_ref().and_then(|c| c.get(root)) {
        return known.clone();
    }
    let scope = read(root).ok().flatten().and_then(|m| m.docker_scope);
    // Only a found one is kept: a folder is made, and its marker written, after the
    // first look.
    if scope.is_some() {
        cache
            .get_or_insert_default()
            .insert(root.to_path_buf(), scope.clone());
    }
    scope
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        (dir, paths)
    }

    #[test]
    fn the_marker_is_written_on_first_run() {
        let (_dir, paths) = folder();
        prepare(&paths).unwrap();
        assert_eq!(read(paths.root()).unwrap().unwrap().format, FORMAT);
        let text = std::fs::read_to_string(paths.root().join(FILE)).unwrap();
        assert!(text.contains("format = 1"), "{text}");
    }

    #[test]
    fn a_newer_folder_is_refused_and_left_alone() {
        let (_dir, paths) = folder();
        let newer = "format = 99\nsomething_new = true\n";
        std::fs::write(paths.root().join(FILE), newer).unwrap();
        let e = prepare(&paths).unwrap_err().to_string();
        assert!(e.contains("newer version of Raptr"), "{e}");
        assert!(check(paths.root()).is_err());
        assert_eq!(
            std::fs::read_to_string(paths.root().join(FILE)).unwrap(),
            newer
        );
    }

    #[test]
    fn a_damaged_marker_is_an_error_not_a_fresh_start() {
        let (_dir, paths) = folder();
        std::fs::write(paths.root().join(FILE), "format = [").unwrap();
        assert!(prepare(&paths).is_err());
        assert!(check(paths.root()).is_err());
    }

    static RAN: Mutex<Vec<u32>> = Mutex::new(Vec::new());

    #[test]
    fn steps_run_in_order_from_the_folders_format_and_keep_unknown_keys() {
        let (_dir, paths) = folder();
        std::fs::write(
            paths.root().join(FILE),
            "format = 1\ndocker_scope = \"abcd\"\nlater = 3\n",
        )
        .unwrap();
        let steps = [
            Step {
                to: 1,
                what: "one",
                run: |_| {
                    RAN.lock().unwrap().push(1);
                    Ok(())
                },
            },
            Step {
                to: 2,
                what: "two",
                run: |_| {
                    RAN.lock().unwrap().push(2);
                    Ok(())
                },
            },
            Step {
                to: 3,
                what: "three",
                run: |_| {
                    RAN.lock().unwrap().push(3);
                    Ok(())
                },
            },
        ];
        prepare_with(&paths, &steps, 3).unwrap();
        assert_eq!(*RAN.lock().unwrap(), vec![2, 3]);
        let marker = read(paths.root()).unwrap().unwrap();
        assert_eq!(marker.format, 3);
        assert_eq!(marker.docker_scope.as_deref(), Some("abcd"));
        assert_eq!(marker.extra["later"].as_integer(), Some(3));
    }

    #[test]
    fn a_failed_step_leaves_the_format_at_the_last_good_one() {
        let (_dir, paths) = folder();
        let steps = [
            Step {
                to: 1,
                what: "one",
                run: |_| Ok(()),
            },
            Step {
                to: 2,
                what: "two",
                run: |_| Err(Error::Other("disk full".into())),
            },
        ];
        let e = prepare_with(&paths, &steps, 2).unwrap_err().to_string();
        assert!(e.contains("disk full"), "{e}");
        assert_eq!(read(paths.root()).unwrap().unwrap().format, 1);
    }

    #[test]
    fn steps_wait_for_another_raptr_on_the_folder() {
        let (_dir, paths) = folder();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(paths.root().join("owner.lock"))
            .unwrap();
        held.try_lock().unwrap();
        let e = prepare(&paths).unwrap_err().to_string();
        assert!(e.contains("Quit it"), "{e}");
        drop(held);
        prepare(&paths).unwrap();
    }
}

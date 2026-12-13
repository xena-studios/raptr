//! Minecraft worlds in a server's folder: finding them (folders with a `level.dat`),
//! which one is active (`level-name`), and checking and unpacking an uploaded world.
//!
//! A Java world can be several folders: Paper and other Bukkit servers keep the Nether
//! and the End beside it as `<name>_nether` and `<name>_the_end`. They're one world
//! here. Bedrock keeps worlds in `worlds/<name>`.

use std::io::Read as _;
use std::path::{Component, Path, PathBuf};

use chrono::{DateTime, Local};
use schemars::JsonSchema;
use serde::Serialize;

use super::players::Edition;
use crate::storage::files::{check_name, size_of};
use crate::{Error, Result};

/// The file that makes a folder a world.
pub const LEVEL_DAT: &str = "level.dat";
/// Bukkit's folders for the other dimensions, beside the world.
pub const DIMENSIONS: [&str; 2] = ["_nether", "_the_end"];
/// Uploads bigger than this unpacked are refused (a broken or hostile zip).
const MAX_UNPACKED: u64 = 64 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct World {
    pub name: String,
    /// Its folders, relative to the server folder (the world first).
    pub folders: Vec<String>,
    /// The world the server plays (`level-name`).
    pub active: bool,
    /// All its folders, in bytes.
    pub size: u64,
    /// When it was last saved (`level.dat` changes at every save).
    pub last_played: Option<DateTime<Local>>,
}

/// Where worlds live, relative to the server folder.
pub fn worlds_dir(edition: Edition) -> &'static str {
    match edition {
        Edition::Java => "",
        Edition::Bedrock => "worlds",
    }
}

/// The folder `name` is in, relative to the server folder.
pub fn world_rel(edition: Edition, name: &str) -> String {
    match worlds_dir(edition) {
        "" => name.to_string(),
        dir => format!("{dir}/{name}"),
    }
}

/// The active world's name from `server.properties` text; the game's default when
/// it's unset or isn't a plain folder name.
pub fn level_name(edition: Edition, properties: &str) -> String {
    let default = match edition {
        Edition::Java => "world",
        Edition::Bedrock => "Bedrock level",
    };
    properties
        .lines()
        .find_map(|l| l.trim_start().strip_prefix("level-name="))
        .map(|v| v.trim().to_string())
        .filter(|v| is_plain_name(v))
        .unwrap_or_else(|| default.to_string())
}

/// A value from `server.properties` text.
pub fn property(properties: &str, key: &str) -> Option<String> {
    properties.lines().find_map(|l| {
        let (k, v) = l.trim_start().split_once('=')?;
        (k.trim() == key).then(|| v.trim().to_string())
    })
}

/// One folder name: no separators, not `.`/`..`, not hidden.
fn is_plain_name(name: &str) -> bool {
    check_name(name).is_ok_and(|n| n == name) && !name.starts_with('.')
}

/// A world name someone typed.
pub fn check_world_name(name: &str) -> Result<String> {
    let name = check_name(name)?.to_string();
    if name.starts_with('.') {
        return Err(Error::InvalidState(
            "A world's name can't start with a dot.".into(),
        ));
    }
    Ok(name)
}

/// The worlds in a server folder, the active one first, then by name.
pub fn find(root: &Path, edition: Edition, active: &str) -> Vec<World> {
    let dir = root.join(worlds_dir(edition));
    let Ok(read) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = read
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| e.path().join(LEVEL_DAT).is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| is_plain_name(n))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    let all = names.clone();
    let mut worlds: Vec<World> = names
        .into_iter()
        // `world_nether` belongs to `world` when both are here.
        .filter(|name| {
            edition == Edition::Bedrock
                || !DIMENSIONS.iter().any(|suffix| {
                    name.strip_suffix(suffix)
                        .is_some_and(|base| all.iter().any(|n| n == base))
                })
        })
        .map(|name| {
            let mut folders = vec![world_rel(edition, &name)];
            if edition == Edition::Java {
                folders.extend(
                    DIMENSIONS
                        .iter()
                        .map(|suffix| format!("{name}{suffix}"))
                        .filter(|n| all.contains(n)),
                );
            }
            let size = folders.iter().map(|f| size_of(&root.join(f))).sum();
            let last_played = std::fs::metadata(root.join(&folders[0]).join(LEVEL_DAT))
                .and_then(|m| m.modified())
                .ok()
                .map(DateTime::<Local>::from);
            World {
                active: name == active,
                name,
                folders,
                size,
                last_played,
            }
        })
        .collect();
    worlds.sort_by_key(|w| !w.active);
    worlds
}

/// A world found in an upload: its folder and, for Bukkit layouts, the other
/// dimensions' folders with their suffixes.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub world: PathBuf,
    pub dimensions: Vec<(&'static str, PathBuf)>,
    /// The name it came with (its folder's).
    pub name: String,
}

/// Finds the world in an uploaded folder: the folder itself if it has a `level.dat`,
/// else the one world folder inside it (with its `_nether` and `_the_end`).
pub fn locate(dir: &Path) -> Result<Found> {
    let name_of = |p: &Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "world".into())
    };
    if dir.join(LEVEL_DAT).is_file() {
        return Ok(Found {
            world: dir.to_path_buf(),
            dimensions: Vec::new(),
            name: name_of(dir),
        });
    }
    let mut worlds: Vec<String> = std::fs::read_dir(dir)
        .map_err(Error::io("read", dir))?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.') && n != "__MACOSX")
        .filter(|n| dir.join(n).join(LEVEL_DAT).is_file())
        .collect();
    worlds.sort();
    let not_a_world = || {
        Error::InvalidState(
            "That isn't a Minecraft world: there's no level.dat in it, or in a folder at its top."
                .into(),
        )
    };
    let base = match worlds.as_slice() {
        [] => return Err(not_a_world()),
        [one] => one.clone(),
        many => {
            // `world`, `world_nether` and `world_the_end` are one world.
            let bases: Vec<&String> = many
                .iter()
                .filter(|n| !DIMENSIONS.iter().any(|s| n.ends_with(s)))
                .collect();
            match bases.as_slice() {
                [base]
                    if many.iter().all(|n| {
                        n == *base || DIMENSIONS.iter().any(|s| **n == format!("{base}{s}"))
                    }) =>
                {
                    (*base).clone()
                }
                _ => {
                    return Err(Error::InvalidState(format!(
                        "That has {} worlds in it ({}). Upload one at a time.",
                        many.len(),
                        many.join(", ")
                    )));
                }
            }
        }
    };
    let dimensions = DIMENSIONS
        .iter()
        .filter(|s| worlds.contains(&format!("{base}{s}")))
        .map(|s| (*s, dir.join(format!("{base}{s}"))))
        .collect();
    Ok(Found {
        world: dir.join(&base),
        dimensions,
        name: base,
    })
}

/// Unpacks a `.zip` into the empty folder `dest`. A zip with any entry that would land
/// outside `dest` (`../`, an absolute path) or that is a link is refused whole.
pub fn unzip(archive: &Path, dest: &Path) -> Result<()> {
    let file = std::fs::File::open(archive).map_err(Error::io("open", archive))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file))
        .map_err(|e| Error::InvalidState(format!("That zip is damaged: {e}")))?;
    // Check every name before writing anything.
    let mut total = 0u64;
    for i in 0..zip.len() {
        let entry = zip
            .by_index_raw(i)
            .map_err(|e| Error::InvalidState(format!("That zip is damaged: {e}")))?;
        // An absolute name is refused too, even where the zip crate would make it
        // relative, and so is a name that isn't valid text.
        let absolute = entry.name().map_or(true, |n| {
            n.starts_with(['/', '\\']) || n.as_bytes().get(1) == Some(&b':')
        });
        let safe = !absolute
            && entry.enclosed_name().is_some_and(|p| {
                p.components()
                    .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
            });
        if !safe || entry.is_symlink() {
            return Err(Error::InvalidState(format!(
                "That zip has a file that points outside it ({}), so it wasn't uploaded.",
                entry
                    .name()
                    .map_or_else(|_| "an unreadable name".into(), |n| n.into_owned())
            )));
        }
        total = total.saturating_add(entry.size());
    }
    if total > MAX_UNPACKED {
        return Err(Error::InvalidState("That zip is too big to unpack.".into()));
    }
    std::fs::create_dir_all(dest).map_err(Error::io("create folder", dest))?;
    for i in 0..zip.len() {
        let mut entry = zip
            .by_index(i)
            .map_err(|e| Error::InvalidState(format!("That zip is damaged: {e}")))?;
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let out = dest.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out).map_err(Error::io("create folder", &out))?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(Error::io("create folder", parent))?;
        }
        let mut writer = std::fs::File::create(&out).map_err(Error::io("create", &out))?;
        // Never more than the size the zip claimed for it (those were added up and
        // checked above), whatever its compressed data really unpacks to.
        let declared = entry.size();
        let mut limited = (&mut entry).take(declared);
        std::io::copy(&mut limited, &mut writer).map_err(Error::io("unpack", &out))?;
    }
    Ok(())
}

/// A world name not used by any folder in `dir`: `name`, then `name-2`, …
/// (checking the dimension folders' names too).
pub fn free_name(dir: &Path, name: &str) -> String {
    let taken = |n: &str| {
        dir.join(n).exists()
            || DIMENSIONS
                .iter()
                .any(|s| dir.join(format!("{n}{s}")).exists())
    };
    if !taken(name) {
        return name.to_string();
    }
    (2..)
        .map(|n| format!("{name}-{n}"))
        .find(|candidate| !taken(candidate))
        .expect("some name is free")
}

#[cfg(test)]
mod tests;

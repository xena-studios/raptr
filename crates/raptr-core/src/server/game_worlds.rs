//! Other games' worlds (Valheim, Terraria, Factorio…): where the egg's `raptr.worlds`
//! says they are, which one the server plays (a setting), switching between them, and
//! deleting one (to the server's trash). Minecraft's are in [`super::worlds`].

use std::path::Path;

use serde::Serialize;

use crate::catalog::recipe::{GameWorlds, Recipe};
use crate::{Error, Result};

use super::Core;

/// One world in the server's folder.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GameWorld {
    pub name: String,
    /// Its files, relative to the server's folder.
    pub files: Vec<String>,
    pub size: u64,
    /// When it was last saved (RFC 3339).
    pub modified: Option<String>,
    /// The one the server plays.
    pub active: bool,
}

/// A server's worlds and the setting that picks one.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GameWorldList {
    pub worlds: Vec<GameWorld>,
    /// The setting's name ("World name").
    pub setting: String,
    /// The world it's set to, even before it's made.
    pub active: String,
}

/// The worlds in `folder` as `spec` describes them; `active` is the setting's value.
pub fn list(folder: &Path, spec: &GameWorlds, active: &str) -> Vec<GameWorld> {
    let ext = spec.extension().to_string();
    let mut out: Vec<GameWorld> = Vec::new();
    for dir in &spec.dirs {
        if dir.contains("..") || dir.starts_with('/') {
            continue;
        }
        let path = folder.join(dir);
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        let entries: Vec<_> = entries.flatten().collect();
        for entry in &entries {
            let file = entry.file_name().to_string_lossy().into_owned();
            let Some(name) = file.strip_suffix(&ext).filter(|n| !n.is_empty()) else {
                continue;
            };
            if !entry.file_type().is_ok_and(|t| t.is_file()) || out.iter().any(|w| w.name == name) {
                continue;
            }
            // Its other files: the same name, then a dot (`World.fwl`, `World.wld.bak`).
            let prefix = format!("{name}.");
            let mut files = Vec::new();
            let mut size = 0;
            let mut modified = None;
            for other in &entries {
                let other_name = other.file_name().to_string_lossy().into_owned();
                if !other_name.starts_with(&prefix) {
                    continue;
                }
                let Ok(meta) = other.metadata() else { continue };
                if !meta.is_file() {
                    continue;
                }
                size += meta.len();
                let rel = if dir.is_empty() {
                    other_name.clone()
                } else {
                    format!("{}/{other_name}", dir.trim_end_matches('/'))
                };
                files.push(rel);
                if other_name == file {
                    modified = meta
                        .modified()
                        .ok()
                        .map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339());
                }
            }
            files.sort();
            out.push(GameWorld {
                active: name == active,
                name: name.to_string(),
                files,
                size,
                modified,
            });
        }
    }
    out.sort_by_key(|w| (!w.active, w.name.to_lowercase()));
    out
}

/// A world name a game takes: letters, digits, spaces, `-` and `_`.
fn checked_name(name: &str) -> Result<&str> {
    let name = name.trim();
    let ok = !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || c == ' ' || c == '-' || c == '_');
    ok.then_some(name).ok_or_else(|| {
        Error::InvalidState("A world's name is letters, digits, spaces, - and _.".into())
    })
}

impl Core {
    fn world_spec(&self, id: &str) -> Result<(Recipe, GameWorlds, crate::ServerConfig)> {
        let config = self.inner.config(id)?;
        let recipe = self
            .inner
            .recipe(&config.recipe)
            .ok_or_else(|| Error::InvalidState("This server's recipe isn't installed.".into()))?;
        let spec = recipe
            .worlds
            .clone()
            .filter(|w| w.variable(&recipe).is_some())
            .ok_or_else(|| Error::InvalidState("Raptr doesn't know this game's worlds.".into()))?;
        Ok((recipe, spec, config))
    }

    /// Whether Raptr knows where this server's game keeps its worlds.
    pub fn has_game_worlds(&self, id: &str) -> bool {
        self.world_spec(id).is_ok()
    }

    /// The server's worlds, and which one it plays.
    pub fn game_worlds(&self, id: &str) -> Result<GameWorldList> {
        let (recipe, spec, config) = self.world_spec(id)?;
        let variable = spec.variable(&recipe).expect("checked in world_spec");
        let active = config
            .values
            .get(&variable.key)
            .cloned()
            .unwrap_or_else(|| variable.default.clone());
        Ok(GameWorldList {
            worlds: list(&self.inner.paths.server(id), &spec, &active),
            setting: variable.label.clone(),
            active,
        })
    }

    /// Makes the server play `name` from its next start (a new one is made when there's
    /// no world by that name yet).
    pub fn switch_game_world(&self, id: &str, name: &str) -> Result<()> {
        let name = checked_name(name)?.to_string();
        let (recipe, spec, _) = self.world_spec(id)?;
        let key = spec.variable(&recipe).expect("checked").key.clone();
        self.inner.modify_config(id, |config| {
            config.values.insert(key.clone(), name.clone());
            Ok(())
        })?;
        self.inner.log(
            id,
            crate::storage::activity::Event::new(
                crate::storage::activity::Kind::Settings,
                format!("Switched to the world {name}"),
            )
            .event("world_switch")
            .subject(name.as_str()),
        );
        Ok(())
    }

    /// Moves a world's files to the server's trash (restorable for 7 days). Stop the
    /// server first.
    pub fn delete_game_world(&self, id: &str, name: &str) -> Result<()> {
        if self.inner.state(id)?.can_stop() {
            return Err(Error::InvalidState(
                "Stop the server before deleting a world.".into(),
            ));
        }
        let list = self.game_worlds(id)?;
        let world = list
            .worlds
            .iter()
            .find(|w| w.name == name)
            .ok_or_else(|| Error::InvalidState(format!("There's no world called {name}.")))?;
        crate::storage::trash::delete(&self.inner.paths, id, &world.files)?;
        self.inner.log(
            id,
            crate::storage::activity::Event::new(
                crate::storage::activity::Kind::Settings,
                format!("Deleted the world {name}"),
            )
            .event("world_delete")
            .subject(name),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worlds_are_their_files_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let worlds = dir.path().join("saves/worlds_local");
        std::fs::create_dir_all(&worlds).unwrap();
        for (file, text) in [
            ("Dedicated.db", "12345"),
            ("Dedicated.fwl", "12"),
            ("Dedicated.db.old", "1234"),
            ("Midgard.db", "1"),
            ("Midgard.fwl", "1"),
            ("notes.txt", "x"),
        ] {
            std::fs::write(worlds.join(file), text).unwrap();
        }
        let spec = GameWorlds {
            dirs: vec![".config/none".into(), "saves/worlds_local".into()],
            files: "*.db".into(),
            variables: vec!["WORLD".into()],
        };
        let found = list(dir.path(), &spec, "Midgard");
        let names: Vec<&str> = found.iter().map(|w| w.name.as_str()).collect();
        assert_eq!(names, ["Midgard", "Dedicated"], "the active one first");
        assert!(found[0].active && !found[1].active);
        assert_eq!(found[1].size, 5 + 2 + 4);
        assert_eq!(
            found[1].files,
            [
                "saves/worlds_local/Dedicated.db",
                "saves/worlds_local/Dedicated.db.old",
                "saves/worlds_local/Dedicated.fwl"
            ]
        );
        assert!(found[1].modified.is_some());
    }

    #[test]
    fn world_names_are_plain() {
        assert!(checked_name("My World 2").is_ok());
        assert!(checked_name("../x").is_err());
        assert!(checked_name("").is_err());
    }
}

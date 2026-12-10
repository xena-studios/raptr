//! A Minecraft server's worlds: listing, downloading and uploading them, switching
//! which one it plays, resetting or deleting one, and the seed for new worlds.
//! Everything that changes a world needs the server stopped.

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

use schemars::JsonSchema;
use serde::Serialize;

use crate::minecraft::players::Edition;
use crate::minecraft::worlds::{self as mw, World};
use crate::storage::activity::{Event, Kind};
use crate::storage::{backup, files, trash};
use crate::{Error, Result};

use super::{Core, Inner, blocking};

/// The worlds in a server's folder, as `worlds_list` returns them.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Worlds {
    pub edition: Edition,
    /// The world the server plays (`level-name`), even before it exists.
    pub active: String,
    /// `level-seed`: the seed the next new world is made with (empty: random).
    pub seed: String,
    pub running: bool,
    pub worlds: Vec<World>,
}

impl Inner {
    fn ensure_stopped(&self, id: &str, what: &str) -> Result<()> {
        let state = self.state(id)?;
        if state.can_kill() || state == crate::ServerState::Installing {
            return Err(Error::InvalidState(format!(
                "Stop the server before you {what}."
            )));
        }
        self.check_not_busy(id)
    }

    fn worlds(&self, id: &str) -> Result<Worlds> {
        let edition = self.edition(id)?;
        let properties = self.server_text(id, "server.properties")?;
        let active = mw::level_name(edition, &properties);
        Ok(Worlds {
            edition,
            seed: mw::property(&properties, "level-seed").unwrap_or_default(),
            running: self.state(id)?.can_kill(),
            worlds: mw::find(&self.paths.server(id), edition, &active),
            active,
        })
    }

    fn world(&self, id: &str, name: &str) -> Result<(Edition, World)> {
        let worlds = self.worlds(id)?;
        let edition = worlds.edition;
        worlds
            .worlds
            .into_iter()
            .find(|w| w.name == name)
            .map(|w| (edition, w))
            .ok_or_else(|| Error::InvalidState(format!("There's no world called {name:?}.")))
    }

    fn set_properties(&self, id: &str, pairs: &[(&str, String)]) -> Result<()> {
        let root = self.paths.server(id);
        crate::minecraft::properties::set(&root, &root.join("server.properties"), pairs)
    }
}

/// A seed someone typed: one line, at most 64 characters.
fn check_seed(seed: &str) -> Result<String> {
    let seed = seed.trim();
    if seed.chars().count() > 64 || seed.chars().any(char::is_control) {
        return Err(Error::InvalidState(
            "A seed is one line of up to 64 characters.".into(),
        ));
    }
    Ok(seed.to_string())
}

impl Core {
    /// The server's worlds, the active one first, with their sizes.
    pub fn worlds(&self, id: &str) -> impl Future<Output = Result<Worlds>> + 'static {
        let inner = self.inner.clone();
        let id = id.to_string();
        self.spawn(blocking(move || inner.worlds(&id)))
    }

    /// Zips a world (with its Nether and End folders) to `dest` on this computer.
    pub fn download_world(
        &self,
        id: &str,
        name: &str,
        dest: PathBuf,
    ) -> impl Future<Output = Result<()>> + 'static {
        let inner = self.inner.clone();
        let (id, name) = (id.to_string(), name.to_string());
        self.spawn(blocking(move || {
            let (_, world) = inner.world(&id, &name)?;
            let mut items = Vec::new();
            for rel in &world.folders {
                let path = files::resolve(&inner.paths, &id, rel)?;
                let top = rel.rsplit('/').next().unwrap_or(rel).to_string();
                items.push((top, path));
            }
            let written = files::zip_items(&items, &dest);
            if written.is_err() {
                let _ = std::fs::remove_file(&dest);
            }
            written
        }))
    }

    /// Adds a world from a `.zip` or a folder on this computer. It must have a
    /// `level.dat` (at its top, or in its one top folder). Returns the name it got,
    /// which is never one already used. It isn't made active.
    pub fn upload_world(
        &self,
        id: &str,
        source: PathBuf,
    ) -> impl Future<Output = Result<String>> + 'static {
        let inner = self.inner.clone();
        let id = id.to_string();
        self.spawn(async move {
            let (inner2, id2) = (inner.clone(), id.clone());
            let name = blocking(move || upload(&inner2, &id2, &source)).await?;
            inner.log(
                &id,
                Event::new(Kind::Files, format!("Uploaded the world {name}"))
                    .event("world_uploaded")
                    .subject(name.as_str())
                    .tab("worlds"),
            );
            Ok(name)
        })
    }

    /// Makes `name` the world the server plays from its next start.
    pub fn switch_world(&self, id: &str, name: &str) -> Result<()> {
        self.inner.ensure_stopped(id, "switch worlds")?;
        self.inner.world(id, name)?;
        self.inner
            .set_properties(id, &[("level-name", name.to_string())])?;
        self.inner.log(
            id,
            Event::new(Kind::Settings, format!("Switched to the world {name}"))
                .event("world_switched")
                .subject(name)
                .tab("worlds"),
        );
        Ok(())
    }

    /// The seed the next new world is made with (empty: random). It doesn't change
    /// worlds that already exist.
    pub fn set_world_seed(&self, id: &str, seed: &str) -> Result<()> {
        self.inner.edition(id)?;
        let seed = check_seed(seed)?;
        self.inner
            .set_properties(id, &[("level-seed", seed.clone())])?;
        self.inner.log(
            id,
            Event::new(
                Kind::Settings,
                if seed.is_empty() {
                    "New worlds get a random seed".to_string()
                } else {
                    format!("Set the seed for new worlds to {seed}")
                },
            )
            .event("world_seed")
            .tab("worlds"),
        );
        Ok(())
    }

    /// Backs the server up, then removes a world (the active one when `name` is
    /// `None`), so the server makes a fresh one at its next start. `seed`, when given,
    /// is the new world's seed (empty: random).
    pub fn reset_world(
        &self,
        id: &str,
        name: Option<&str>,
        seed: Option<&str>,
    ) -> impl Future<Output = Result<String>> + 'static {
        let inner = self.inner.clone();
        let id = id.to_string();
        let name = name.map(str::to_string);
        let seed = seed.map(check_seed).transpose();
        self.spawn(async move {
            let seed = seed?;
            inner.ensure_stopped(&id, "reset a world")?;
            let active = inner.worlds(&id)?.active;
            let name = name.unwrap_or_else(|| active.clone());
            // The active world may not exist yet (never started): then only the seed
            // changes. Any other name must be a world that's there.
            let world = match inner.world(&id, &name) {
                Ok(world) => Some(world),
                Err(_) if name == active => None,
                Err(e) => return Err(e),
            };
            if world.is_some() {
                backup::create(&inner, &id, false).await?;
            }
            inner.claim_stopped(
                &id,
                "Resetting the world…",
                "Stop the server before you reset a world.",
            )?;
            let result = reset(&inner, &id, world.map(|w| w.1), seed).await;
            let _ = inner.set_busy(&id, None);
            result?;
            inner.log(
                &id,
                Event::new(
                    Kind::Files,
                    format!("Reset the world {name} (backed up first)"),
                )
                .event("world_reset")
                .subject(name.as_str())
                .tab("worlds"),
            );
            Ok(name)
        })
    }

    /// Moves a world's folders to the trash (kept 7 days).
    pub fn delete_world(&self, id: &str, name: &str) -> Result<Vec<trash::TrashEntry>> {
        self.inner.ensure_stopped(id, "delete a world")?;
        let (_, world) = self.inner.world(id, name)?;
        self.trash_files(id, &world.folders)
    }
}

async fn reset(
    inner: &Arc<Inner>,
    id: &str,
    world: Option<World>,
    seed: Option<String>,
) -> Result<()> {
    if let Some(world) = world {
        let folders: Vec<PathBuf> = world
            .folders
            .iter()
            .map(|rel| files::resolve(&inner.paths, id, rel))
            .collect::<Result<_>>()?;
        blocking(move || {
            for folder in folders {
                std::fs::remove_dir_all(&folder).map_err(Error::io("delete", &folder))?;
            }
            Ok(())
        })
        .await?;
    }
    if let Some(seed) = seed {
        inner.set_properties(id, &[("level-seed", seed)])?;
    }
    Ok(())
}

/// Copies a world folder from this computer. Links are skipped: one left in the
/// server's folder could let the server write outside it.
fn copy_without_links(from: &std::path::Path, to: &std::path::Path) -> Result<()> {
    for entry in walkdir::WalkDir::new(from).follow_links(false) {
        let entry = entry.map_err(|e| Error::Other(format!("couldn't read the world: {e}")))?;
        let rel = entry.path().strip_prefix(from).expect("under the world");
        let dest = to.join(rel);
        let kind = entry.file_type();
        if kind.is_dir() {
            std::fs::create_dir_all(&dest).map_err(Error::io("create folder", &dest))?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), &dest).map_err(Error::io("copy", &dest))?;
        }
    }
    Ok(())
}

fn upload(inner: &Arc<Inner>, id: &str, source: &std::path::Path) -> Result<String> {
    inner.check_not_busy(id)?;
    let edition = inner.edition(id)?;
    let is_zip = source
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    if !source.is_dir() && !is_zip {
        return Err(Error::InvalidState(
            "Pick a .zip or a folder with a Minecraft world in it.".into(),
        ));
    }
    let staging = inner.paths.temp().join(format!(
        "world-upload-{}-{}",
        std::process::id(),
        chrono::Local::now().format("%H%M%S%f")
    ));
    let result = (|| {
        let unpacked = if is_zip {
            mw::unzip(source, &staging)?;
            staging.clone()
        } else {
            source.to_path_buf()
        };
        let found = mw::locate(&unpacked)?;
        // A world zipped from inside its folder is named after the zip.
        let wanted = if found.world == staging {
            source
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "world".into())
        } else {
            found.name.clone()
        };
        let wanted = mw::check_world_name(&wanted).unwrap_or_else(|_| "world".into());
        let dir = files::resolve(&inner.paths, id, mw::worlds_dir(edition))?;
        std::fs::create_dir_all(&dir).map_err(Error::io("create folder", &dir))?;
        let name = mw::free_name(&dir, &wanted);
        let mut moves = vec![(found.world.clone(), name.clone())];
        if edition == Edition::Java {
            moves.extend(
                found
                    .dimensions
                    .iter()
                    .map(|(suffix, path)| (path.clone(), format!("{name}{suffix}"))),
            );
        }
        for (from, to) in moves {
            let to = files::resolve(&inner.paths, id, &mw::world_rel(edition, &to))?;
            // Out of staging it's a move; from a folder on this computer, a copy.
            if is_zip && std::fs::rename(&from, &to).is_ok() {
                continue;
            }
            copy_without_links(&from, &to)?;
        }
        Ok(name)
    })();
    let _ = std::fs::remove_dir_all(&staging);
    result
}

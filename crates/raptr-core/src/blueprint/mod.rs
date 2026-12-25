//! Server blueprints: servers described in Git ([decision 0009]).
//!
//! A repo's `raptr-blueprint.toml` names one or more servers: their egg and version,
//! the files they get (copied whole, merged key by key, or seeded once), their plugins
//! (locked to exact files in `raptr-blueprint.lock`) and the secrets kept out of Git.
//! Raptr never runs anything from the repo: everything is declared.
//!
//! - [`format`]: the file and its checks.
//! - [`merge`]: overlays merged into a server's files.
//! - [`template`]: `.tmpl` files filled in.
//! - [`lock`]: plugins resolved and downloaded.
//! - [`apply`]: a sync planned, applied and undone.
//! - [`databases`]: the databases a sync makes, links and unlinks.
//!
//! [decision 0009]: https://github.com/xena-studios/raptr/blob/main/docs/decisions/0009-server-blueprints.md

pub mod apply;
pub mod databases;
mod files;
pub mod format;
pub mod lock;
pub mod merge;
pub mod save;
pub mod template;

use std::path::{Path, PathBuf};

pub use format::{Blueprint, EggRef, Problem};
pub use lock::{Fit, LOCK_FILE, Lock};

use crate::catalog::recipe::{AddonKind, Recipe};
use crate::{Error, Result};

/// Where editors find the blueprint's JSON Schema (`#:schema` at the top of the file).
pub const SCHEMA_URL: &str =
    "https://raw.githubusercontent.com/xena-studios/raptr/main/schemas/raptr-blueprint.schema.json";

/// The blueprint's file name.
pub const FILE: &str = "raptr-blueprint.toml";

/// Where a blueprint is looked for in a repo, in this order.
const PLACES: &[&str] = &["", "server", "deploy"];

/// The blueprint file in `dir`: `dir` itself when it's the file, else the first of the
/// repo's top, `server/` and `deploy/` that has one.
pub fn find(dir: &Path) -> Option<PathBuf> {
    if dir.is_file() {
        return Some(dir.to_path_buf());
    }
    PLACES
        .iter()
        .map(|p| dir.join(p).join(FILE))
        .find(|p| p.is_file())
}

/// The repo a blueprint file is in: the nearest folder above it with `.git`, or the
/// file's own folder. Paths in the blueprint are relative to it.
pub fn repo_root(file: &Path) -> PathBuf {
    let start = file.parent().unwrap_or(Path::new("."));
    let start = start.canonicalize().unwrap_or_else(|_| start.to_path_buf());
    start
        .ancestors()
        .find(|d| d.join(".git").exists())
        .unwrap_or(&start)
        .to_path_buf()
}

/// A blueprint read from disk, with its lock and repo.
pub struct Loaded {
    pub file: PathBuf,
    pub root: PathBuf,
    pub blueprint: Blueprint,
    pub lock: Lock,
}

impl Loaded {
    /// Reads a blueprint (and its lock beside it, if there is one) and checks it. Every
    /// problem is in the error, one per line.
    pub fn read(file: &Path) -> Result<Loaded> {
        Loaded::read_in(file, repo_root(file))
    }

    /// [`Loaded::read`] with the repo's top given (a snapshot of a commit has no `.git`
    /// to find it by).
    pub fn read_in(file: &Path, root: PathBuf) -> Result<Loaded> {
        let text = std::fs::read_to_string(file).map_err(Error::io("read", file))?;
        let blueprint =
            Blueprint::parse(&text).map_err(|p| Error::InvalidState(format!("{FILE}: {p}")))?;
        let mut problems = blueprint.check(&root, egg_exists);
        if problems.is_empty() {
            // What each server's egg takes: Minecraft add-on sources only where there's
            // a loader, and a folder for every plugin.
            let probe = Loaded {
                file: file.to_path_buf(),
                root: root.clone(),
                blueprint: blueprint.clone(),
                lock: Lock::default(),
            };
            problems.extend(probe.egg_problems());
        }
        if !problems.is_empty() {
            let list: Vec<String> = problems.iter().map(|p| format!("  {p}")).collect();
            return Err(Error::InvalidState(format!(
                "{FILE} has {}:\n{}",
                if problems.len() == 1 {
                    "a problem".to_string()
                } else {
                    format!("{} problems", problems.len())
                },
                list.join("\n")
            )));
        }
        let lock_path = file.with_file_name(LOCK_FILE);
        let lock = match std::fs::read_to_string(&lock_path) {
            Ok(text) => Lock::parse(&text).map_err(Error::InvalidState)?,
            Err(_) => Lock::default(),
        };
        Ok(Loaded {
            file: file.to_path_buf(),
            root,
            blueprint,
            lock,
        })
    }

    /// What doesn't fit the servers' eggs: a plugin from Modrinth, Hangar or GeyserMC on
    /// a server whose egg takes no Minecraft add-ons (without a `loader`), and a plugin
    /// with no `dir` on one that has no plugin folder.
    fn egg_problems(&self) -> Vec<Problem> {
        let mut out = Vec::new();
        for (name, server) in &self.blueprint.servers {
            let recipe = match self.recipe(name) {
                Ok(r) => r,
                Err(e) => {
                    out.push(Problem {
                        at: format!("servers.{name}.egg"),
                        message: format!("can't be read: {e}"),
                    });
                    continue;
                }
            };
            let has_folder = recipe
                .addons
                .iter()
                .any(|a| matches!(a.kind, AddonKind::Plugin | AddonKind::Mod));
            for plugin_name in &server.plugins {
                let Some(plugin) = self.blueprint.plugins.get(plugin_name) else {
                    continue;
                };
                let minecraft_source = matches!(
                    plugin.source(),
                    Ok(format::Source::Modrinth(_)
                        | format::Source::Hangar(_)
                        | format::Source::GeyserMc(_))
                );
                if minecraft_source && !has_folder && plugin.loader.is_none() {
                    out.push(Problem {
                        at: format!("servers.{name}.plugins"),
                        message: format!(
                            "{plugin_name:?} comes from a Minecraft add-on site, and {} doesn't take Minecraft add-ons. Use url, github or path for it (or set its loader).",
                            recipe.name
                        ),
                    });
                }
                if !has_folder && plugin.dir.is_none() {
                    out.push(Problem {
                        at: format!("plugins.{plugin_name}"),
                        message: format!(
                            "say where it goes with dir = \"…\": {} has no plugin folder of its own (BepInEx/plugins, oxide/plugins, …)",
                            recipe.name
                        ),
                    });
                }
            }
        }
        out
    }

    /// This blueprint as a link with `profile` sees it ([`Blueprint::with_profile`]).
    pub fn use_profile(mut self, profile: Option<&str>) -> Result<Loaded> {
        self.blueprint = self
            .blueprint
            .with_profile(profile)
            .map_err(Error::InvalidState)?;
        Ok(self)
    }

    pub fn lock_path(&self) -> PathBuf {
        self.file.with_file_name(LOCK_FILE)
    }

    /// The recipe a blueprint server's egg makes.
    pub fn recipe(&self, server: &str) -> Result<Recipe> {
        let s = self.blueprint.servers.get(server).ok_or_else(|| {
            Error::InvalidState(format!("The blueprint has no server {server:?}."))
        })?;
        match &s.egg {
            EggRef::Library(id) => crate::catalog::library::recipe(id).map_err(Error::InvalidState),
            EggRef::Repo { path } => {
                let imported = crate::catalog::egg::read_any(&self.root.join(path))
                    .map_err(Error::InvalidState)?;
                // Its container side, or (an egg that only runs on a computer) its native one.
                crate::catalog::egg::compile(&imported.egg, imported.install.as_deref(), None)
                    .or_else(|e| {
                        match crate::catalog::egg::native::compile(&imported.egg, "repo") {
                            Some(native) => native,
                            None => Err(e),
                        }
                    })
                    .map_err(Error::InvalidState)
            }
        }
    }

    /// Where a server's plugins go and what they're looked up for.
    pub fn fit(&self, server: &str) -> (String, Fit) {
        let recipe = self.recipe(server).ok();
        let version = self
            .blueprint
            .servers
            .get(server)
            .and_then(|s| s.version.clone())
            .unwrap_or_default();
        fit_of(recipe.as_ref(), version)
    }
}

/// A recipe's plugin folder and loaders (mods when it takes no plugins).
pub fn fit_of(recipe: Option<&Recipe>, game_version: String) -> (String, Fit) {
    let addons = recipe.and_then(|r| {
        r.addons
            .iter()
            .find(|a| a.kind == AddonKind::Plugin)
            .or_else(|| r.addons.iter().find(|a| a.kind == AddonKind::Mod))
    });
    let dir = addons
        .map(|a| {
            a.folder
                .clone()
                .unwrap_or_else(|| a.kind.default_folder().to_string())
        })
        .unwrap_or_else(|| "plugins".into());
    (
        dir,
        Fit {
            loaders: addons.map(|a| a.loaders.clone()).unwrap_or_default(),
            game_version,
        },
    )
}

/// Whether a library egg id exists.
pub fn egg_exists(id: &str) -> bool {
    crate::catalog::library::entry(id).is_some()
}

/// The JSON Schema of `raptr-blueprint.toml`, for editors.
pub fn schema() -> String {
    let schema = schemars::schema_for!(Blueprint);
    serde_json::to_string_pretty(&schema).unwrap_or_default() + "\n"
}

#[cfg(test)]
mod tests;

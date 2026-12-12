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
//!
//! [decision 0009]: https://github.com/xena-studios/raptr/blob/main/docs/decisions/0009-server-blueprints.md

pub mod apply;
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
        let problems = blueprint.check(&root, egg_exists);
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
                crate::catalog::egg::compile(&imported.egg, imported.install.as_deref(), None)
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

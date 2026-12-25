//! Putting a blueprint's server into a folder, in two steps:
//!
//! 1. [`plan`]: everything is worked out and downloaded (and checked) first: each
//!    file's new content, what changes, what was changed on the server since the last
//!    sync. Nothing in the folder is touched.
//! 2. [`apply`]: the plan is written. With an undo folder, what's replaced or removed
//!    is copied there first, and [`undo`] puts it all back.
//!
//! Raptr owns only what it put there (the [`State`]): copies, plugins and filled-in
//! templates. Files it merged into, and seeds, belong to the server. What leaves the blueprint
//! leaves the server, unless it was changed on the server since.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::Digest as _;

use super::files::{Building, file_name, join};
use super::format::{Blueprint, Source, glob_match, is_settings, plain_relative};
use super::lock::{self, Fit, Lock};
use crate::{Error, Result};

/// What Raptr put in a server from its blueprint, kept between syncs.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct State {
    /// Files Raptr owns, with the SHA-256 it wrote.
    #[serde(default)]
    pub owned: BTreeMap<String, String>,
    /// `remove` entries already done.
    #[serde(default)]
    pub removed: BTreeSet<String>,
    /// The SHA-256 of the `once` commands last run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub once_done: Option<String>,
    /// `once` commands waiting for the server to run: their SHA-256 and the commands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub once_pending: Option<(String, Vec<String>)>,
    /// A sync done while the server was stopped, still to be checked at its next start:
    /// the commit and the `check` lines to wait for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_pending: Option<(String, Vec<String>)>,
    /// The blueprint's databases this server uses: label → database id
    /// (`luckperms` → `mariadb/anchoredsmp_luckperms`). Its network's servers share them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub databases: BTreeMap<String, String>,
    /// Files filled in with a database's password (`{{db.luckperms.password}}`) or one
    /// of the server's secrets (`${DB_PASSWORD}`): never saved back into a blueprint.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub secret_files: BTreeSet<String>,
}

/// Where a blueprint server is going.
pub struct Target<'a> {
    /// The server's name in the blueprint.
    pub name: &'a str,
    /// The server's folder.
    pub folder: &'a Path,
    /// Where its plugins go by default (`plugins`, `mods`).
    pub plugin_dir: String,
    /// Its loaders and game version, for looking plugins up.
    pub fit: Fit,
}

/// Looks a value up by name, for `.tmpl` files.
pub type Values<'a> = &'a (dyn Fn(&str) -> Option<String> + Sync);

pub struct Options<'a> {
    /// Where downloads are kept, by hash.
    pub cache: PathBuf,
    /// For private GitHub repos.
    pub github_token: Option<String>,
    /// The blueprint's commit, for plugins built in the same GitHub repo.
    pub commit: Option<lock::Commit>,
    /// Refuse plugins the lock doesn't have (CI); otherwise they're looked up now.
    pub locked: bool,
    /// Dev mode: plugins with a `dev` build that exists come from it.
    pub dev: bool,
    /// Files changed on the server to replace anyway; the rest are kept.
    pub take: BTreeSet<String>,
    /// The values `.tmpl` files are filled in with; `None` leaves them for later.
    pub values: Option<Values<'a>>,
    /// Plugins looked up at an earlier sync (a `github` plugin's file), by name: used
    /// again while the blueprint still asks for the same, so rolling back gets the same
    /// files.
    pub known: BTreeMap<String, lock::Pin>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Add,
    Update,
    Remove,
    /// Changed on the server since the last sync, and kept as it is.
    ChangedOnServer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum What {
    Copy,
    Merge,
    Seed,
    Template,
    Plugin {
        name: String,
        version: Option<String>,
    },
    Remove,
}

/// One line of the preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    pub path: String,
    pub change: ChangeKind,
    pub from: What,
}

#[derive(Debug, Clone)]
pub(super) enum Content {
    Bytes(Vec<u8>),
    File(PathBuf),
}

impl Content {
    pub(super) fn read(&self) -> Result<Vec<u8>> {
        match self {
            Content::Bytes(b) => Ok(b.clone()),
            Content::File(p) => std::fs::read(p).map_err(Error::io("read", p)),
        }
    }

    fn sha256(&self) -> Result<String> {
        match self {
            Content::Bytes(b) => Ok(hex::encode(sha2::Sha256::digest(b))),
            Content::File(p) => file_sha256(p),
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct Desired {
    pub content: Content,
    pub what: What,
}

/// What a sync will do. Nothing is written until it's [`apply`]d.
#[derive(Debug, Clone)]
pub struct Plan {
    pub changes: Vec<Change>,
    /// Things to know: a merge that lost comments, a file that waits for the server.
    pub notes: Vec<String>,
    /// What [`State`] becomes once it's applied.
    pub state: State,
    /// Plugins looked up now rather than taken from the lock (`github`), by name, with
    /// the hash of the file each gave: kept with the release.
    pub resolved: BTreeMap<String, lock::Pin>,
    writes: Vec<(String, Content)>,
    deletes: Vec<String>,
}

impl Plan {
    /// Nothing to write or remove.
    pub fn is_empty(&self) -> bool {
        self.writes.is_empty() && self.deletes.is_empty()
    }
}

pub(super) fn file_sha256(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path).map_err(Error::io("open", path))?;
    let mut hasher = sha2::Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = std::io::Read::read(&mut file, &mut buf).map_err(Error::io("read", path))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// A plugin's file name on the server: one name, no folders, not Raptr's settings.
fn plain_file_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', '\0'])
        && !is_settings(name)
}

/// A pin that's fit to install: a lockable plugin's has a checksum, and a `url`
/// plugin's is the file the blueprint names by its SHA-512.
fn check_pin(
    name: &str,
    plugin: &super::format::Plugin,
    source: &Source<'_>,
    pin: &lock::Pin,
    lockable: bool,
) -> Result<()> {
    if lockable && pin.checksum().is_none() {
        return Err(Error::InvalidState(format!(
            "{name} has no checksum in {}, so it isn't installed. Run `raptr blueprint lock` again.",
            lock::LOCK_FILE
        )));
    }
    if let Source::Url(_) = source {
        let same = match (&pin.sha512, &plugin.sha512) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            _ => false,
        };
        if !same {
            return Err(Error::InvalidState(format!(
                "{name}'s sha512 in {} isn't the one in the blueprint.",
                lock::LOCK_FILE
            )));
        }
    }
    if !plain_file_name(&pin.file) {
        return Err(Error::InvalidState(format!(
            "{name}'s file name in the lock isn't a plain file name."
        )));
    }
    if let Some(inside) = &pin.inside
        && (!plain_relative(inside) || !plain_file_name(&file_name(inside)))
    {
        return Err(Error::InvalidState(format!(
            "{name}'s `inside` isn't a path in the archive."
        )));
    }
    Ok(())
}

/// A file or folder of the repo, as a real path that's still inside it: a symlinked
/// folder partway down (in a folder on this computer) can't lead out.
pub fn inside_repo(root: &Path, rel: &str) -> Result<PathBuf> {
    let outside = || {
        Error::InvalidState(format!(
            "{rel} leads outside the blueprint's repo (through a link), so it isn't used."
        ))
    };
    if !plain_relative(rel) {
        return Err(outside());
    }
    let real_root = root.canonicalize().map_err(Error::io("open", root))?;
    let path = root.join(rel);
    let real = path.canonicalize().map_err(Error::io("open", &path))?;
    if !real.starts_with(&real_root) {
        return Err(outside());
    }
    Ok(real)
}

/// Works out a sync of `target` from the blueprint in `root`: downloads and checks
/// every plugin, computes every file, and compares it all with the folder.
pub async fn plan(
    http: &reqwest::Client,
    root: &Path,
    blueprint: &Blueprint,
    lock: &Lock,
    target: &Target<'_>,
    old: &State,
    opts: &Options<'_>,
) -> Result<Plan> {
    let server = blueprint.servers.get(target.name).ok_or_else(|| {
        Error::InvalidState(format!("The blueprint has no server {:?}.", target.name))
    })?;
    let folder = target.folder;
    let mut building = Building::new(root, folder, old, opts.values, &server.secrets);
    for layer in &server.layers {
        let files = blueprint
            .layers
            .get(layer)
            .ok_or_else(|| Error::InvalidState(format!("There's no layer {layer:?}.")))?;
        building.add(files)?;
    }
    if let Some(files) = &server.files {
        building.add(files)?;
    }

    // Plugins: from the repo, the lock, or looked up now.
    let mut resolved = BTreeMap::new();
    for name in &server.plugins {
        let plugin = blueprint
            .plugins
            .get(name)
            .ok_or_else(|| Error::InvalidState(format!("There's no plugin {name:?}.")))?;
        let dir = match plugin.dir.as_deref() {
            Some(".") => String::new(),
            Some(d) => d.trim_matches('/').to_string(),
            None => target.plugin_dir.clone(),
        };
        let dev_build = plugin
            .dev
            .as_ref()
            .filter(|_| opts.dev)
            .and_then(|d| inside_repo(root, d).ok())
            .filter(|p| p.is_file());
        let (content, own_name, version) = match plugin.source().map_err(Error::InvalidState)? {
            _ if dev_build.is_some() => {
                let path = dev_build.expect("checked");
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                (Content::File(path), name, Some("your build".to_string()))
            }
            Source::Path(path) => (
                Content::File(inside_repo(root, path)?),
                file_name(path),
                None,
            ),
            source => {
                let wants = lock::wants(plugin, &target.fit);
                let lockable = lock::lockable(plugin);
                let pin = match lock.get(target.name, name, &wants) {
                    Some(pin) if lockable => pin.clone(),
                    _ if lockable && opts.locked => {
                        return Err(Error::InvalidState(format!(
                            "{}'s {name} isn't in {} as the blueprint asks for it. Run `raptr blueprint lock`.",
                            target.name,
                            lock::LOCK_FILE
                        )));
                    }
                    _ => match opts.known.get(name).filter(|p| p.wants == wants) {
                        Some(pin) => pin.clone(),
                        None => lock::resolve(
                            http,
                            plugin,
                            &target.fit,
                            opts.github_token.as_deref(),
                            opts.commit.as_ref(),
                        )
                        .await
                        .map_err(|e| Error::InvalidState(format!("{name}: {e}")))?,
                    },
                };
                check_pin(name, plugin, &source, &pin, lockable)?;
                let github = match source {
                    Source::GitHub(repo) => Some(repo),
                    _ => None,
                };
                let (path, pin) = lock::fetch(
                    http,
                    &pin,
                    github,
                    opts.github_token.as_deref(),
                    &opts.cache,
                )
                .await
                .map_err(|e| Error::InvalidState(format!("{name}: {e}")))?;
                let own = pin
                    .inside
                    .as_deref()
                    .map(file_name)
                    .unwrap_or_else(|| pin.file.clone());
                let version = pin.version.clone();
                if !lockable {
                    resolved.insert(name.clone(), pin);
                }
                (Content::File(path), own, version)
            }
        };
        let file = plugin.file.clone().unwrap_or(own_name);
        if !plain_file_name(&file) {
            return Err(Error::InvalidState(format!(
                "{name}'s file name {file:?} isn't a plain file name."
            )));
        }
        let rel = join(&dir, &file);
        for pattern in &plugin.replaces {
            let Ok(entries) = std::fs::read_dir(folder.join(&dir)) else {
                continue;
            };
            for e in entries.flatten() {
                let other = e.file_name().to_string_lossy().into_owned();
                let other_rel = join(&dir, &other);
                if other != file
                    && glob_match(pattern, &other)
                    && !building.desired.contains_key(&other_rel)
                {
                    building.deletes.push(other_rel);
                }
            }
        }
        building.put(
            rel,
            content,
            What::Plugin {
                name: name.clone(),
                version,
            },
        )?;
    }

    let Building {
        desired,
        mut deletes,
        removed,
        mut notes,
        waiting,
        missing,
        mut secret_files,
        seeds,
        ..
    } = building;
    if !missing.is_empty() {
        let list: Vec<String> = missing
            .iter()
            .map(|(name, files)| format!("{name} (for {})", files.join(", ")))
            .collect();
        return Err(Error::InvalidState(format!(
            "These values are needed and not set: {}.",
            list.join("; ")
        )));
    }

    // Compare with the folder.
    let mut changes = Vec::new();
    let mut writes = Vec::new();
    let mut state = State {
        owned: BTreeMap::new(),
        removed,
        once_done: old.once_done.clone(),
        once_pending: old.once_pending.clone(),
        check_pending: old.check_pending.clone(),
        databases: old.databases.clone(),
        secret_files: BTreeSet::new(),
    };
    for (rel, d) in &desired {
        let now = match std::fs::symlink_metadata(folder.join(rel)) {
            Ok(m) if m.is_file() => Some(file_sha256(&folder.join(rel))?),
            Ok(_) => {
                return Err(Error::InvalidState(format!(
                    "{rel} on the server is a folder or a link, so the blueprint's file can't go there."
                )));
            }
            Err(_) => None,
        };
        let new = d.content.sha256()?;
        let owned = !matches!(d.what, What::Merge | What::Seed);
        let change = match (&now, owned) {
            (None, _) => Some(ChangeKind::Add),
            (Some(now), _) if *now == new => None,
            (Some(now), true)
                if old.owned.get(rel).is_some_and(|was| was != now) && !opts.take.contains(rel) =>
            {
                Some(ChangeKind::ChangedOnServer)
            }
            (Some(_), _) => Some(ChangeKind::Update),
        };
        if owned {
            let kept = change == Some(ChangeKind::ChangedOnServer);
            let hash = if kept {
                // Still flagged next time, until it's taken or matches again.
                old.owned.get(rel).cloned().unwrap_or(new.clone())
            } else {
                new.clone()
            };
            state.owned.insert(rel.clone(), hash);
        }
        if let Some(change) = change {
            changes.push(Change {
                path: rel.clone(),
                change,
                from: d.what.clone(),
            });
            if change != ChangeKind::ChangedOnServer {
                writes.push((rel.clone(), d.content.clone()));
            }
        }
    }
    // Files still waiting for their values: shown, and left as they are for now.
    for (rel, what) in &waiting {
        changes.push(Change {
            path: rel.clone(),
            change: if folder.join(rel).exists() {
                ChangeKind::Update
            } else {
                ChangeKind::Add
            },
            from: what.clone(),
        });
        if let Some(was) = old.owned.get(rel) {
            state.owned.insert(rel.clone(), was.clone());
        }
    }
    // What left the blueprint, and what `remove` and `replaces` name. A seed is the
    // server's own now, whoever wrote it first.
    for (rel, was) in &old.owned {
        if desired.contains_key(rel)
            || waiting.contains_key(rel)
            || seeds.contains(rel)
            || is_settings(rel)
        {
            continue;
        }
        let path = folder.join(rel);
        if !path.is_file() {
            continue;
        }
        if file_sha256(&path)? == *was || opts.take.contains(rel) {
            deletes.push(rel.clone());
        } else {
            changes.push(Change {
                path: rel.clone(),
                change: ChangeKind::ChangedOnServer,
                from: What::Remove,
            });
            notes.push(format!(
                "{rel} left the blueprint but was changed on the server, so it's kept (and no longer synced)."
            ));
        }
    }
    deletes.sort();
    deletes.dedup();
    for rel in &deletes {
        changes.push(Change {
            path: rel.clone(),
            change: ChangeKind::Remove,
            from: What::Remove,
        });
    }
    // A file that held a secret still does until the blueprint writes all of it again.
    let rewritten = |rel: &String| {
        desired
            .get(rel)
            .is_some_and(|d| !matches!(d.what, What::Merge | What::Seed))
            && !changes
                .iter()
                .any(|c| c.path == *rel && c.change == ChangeKind::ChangedOnServer)
    };
    secret_files.extend(
        old.secret_files
            .iter()
            .filter(|rel| !rewritten(rel) && !deletes.contains(rel) && folder.join(rel).is_file())
            .cloned(),
    );
    state.secret_files = secret_files;
    Ok(Plan {
        changes,
        notes,
        state,
        resolved,
        writes,
        deletes,
    })
}

/// The undo folder's list: each path, and whether it was there before.
pub const UNDO_LIST: &str = "undo.json";

/// Writes a plan into `folder`. With `undo`, what's replaced or removed is copied
/// there first, so [`undo`] can put it back.
pub fn apply(plan: &Plan, folder: &Path, undo: Option<&Path>) -> Result<()> {
    if let Some(undo) = undo {
        let mut list: BTreeMap<String, bool> = BTreeMap::new();
        for rel in plan.writes.iter().map(|(r, _)| r).chain(&plan.deletes) {
            let path = folder.join(rel);
            let existed = path.is_file();
            if existed {
                let to = undo.join("files").join(rel);
                if let Some(parent) = to.parent() {
                    std::fs::create_dir_all(parent).map_err(Error::io("create folder", parent))?;
                }
                std::fs::copy(&path, &to).map_err(Error::io("copy", &path))?;
            }
            list.insert(rel.clone(), existed);
        }
        std::fs::create_dir_all(undo).map_err(Error::io("create folder", undo))?;
        let text = serde_json::to_string_pretty(&list).map_err(|e| Error::Other(e.to_string()))?;
        crate::storage::store::write_atomic(&undo.join(UNDO_LIST), text.as_bytes())?;
    }
    for (rel, content) in &plan.writes {
        if is_settings(rel) {
            continue;
        }
        let bytes = content.read()?;
        crate::storage::files::write_inside(folder, &folder.join(rel), &bytes)?;
    }
    let real = folder.canonicalize().map_err(Error::io("open", folder))?;
    for rel in &plan.deletes {
        if is_settings(rel) {
            continue;
        }
        let path = folder.join(rel);
        crate::storage::files::ensure_inside(&real, &path)?;
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(Error::io("delete", &path)(e));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Puts back what an [`apply`] with this undo folder changed.
pub fn undo(folder: &Path, undo: &Path) -> Result<()> {
    let text = std::fs::read_to_string(undo.join(UNDO_LIST))
        .map_err(Error::io("read", undo.join(UNDO_LIST)))?;
    let list: BTreeMap<String, bool> =
        serde_json::from_str(&text).map_err(|e| Error::Other(e.to_string()))?;
    let real = folder.canonicalize().map_err(Error::io("open", folder))?;
    for (rel, existed) in list {
        let path = folder.join(&rel);
        crate::storage::files::ensure_inside(&real, &path)?;
        if existed {
            let bytes = std::fs::read(undo.join("files").join(&rel))
                .map_err(Error::io("read", undo.join("files").join(&rel)))?;
            crate::storage::files::write_inside(folder, &path, &bytes)?;
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blueprint::format::Plugin;

    fn pin(file: &str) -> lock::Pin {
        lock::Pin {
            wants: "x".into(),
            version: None,
            file: file.into(),
            url: "https://cdn.example/a.jar".into(),
            sha512: None,
            sha256: Some("00".into()),
            inside: None,
            private: false,
        }
    }

    #[test]
    fn a_pin_has_to_be_checked_and_named_plainly() {
        let modrinth = Plugin {
            modrinth: Some("via".into()),
            ..Default::default()
        };
        let source = modrinth.source().unwrap();
        assert!(check_pin("via", &modrinth, &source, &pin("Via.jar"), true).is_ok());
        // A lockable plugin with no checksum isn't installed.
        let mut bare = pin("Via.jar");
        bare.sha256 = None;
        assert!(check_pin("via", &modrinth, &source, &bare, true).is_err());
        // A file name from the lock can't be a path, or Raptr's settings.
        for bad in ["../x.jar", "a/b.jar", "raptr.toml", "..", ""] {
            assert!(
                check_pin("via", &modrinth, &source, &pin(bad), true).is_err(),
                "{bad}"
            );
        }
        let mut inside = pin("a.zip");
        inside.inside = Some("../../raptr.toml".into());
        assert!(check_pin("via", &modrinth, &source, &inside, true).is_err());

        // A url plugin's file is the one the blueprint names by its hash.
        let url = Plugin {
            url: Some("https://cdn.example/a.jar".into()),
            sha512: Some("ab".repeat(64)),
            ..Default::default()
        };
        let source = url.source().unwrap();
        let mut same = pin("a.jar");
        same.sha512 = Some("AB".repeat(64));
        assert!(check_pin("a", &url, &source, &same, true).is_ok());
        let mut other = pin("a.jar");
        other.sha512 = Some("cd".repeat(64));
        assert!(check_pin("a", &url, &source, &other, true).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_folder_partway_down_cant_lead_out_of_the_repo() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(repo.join("files")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("id_rsa"), "key").unwrap();
        std::fs::write(repo.join("files/a.txt"), "a").unwrap();
        std::os::unix::fs::symlink(&outside, repo.join("files/link")).unwrap();
        assert!(inside_repo(&repo, "files/a.txt").is_ok());
        assert!(inside_repo(&repo, "files/link/id_rsa").is_err());
        assert!(inside_repo(&repo, "files/link").is_err());
        assert!(inside_repo(&repo, "../outside/id_rsa").is_err());
    }
}

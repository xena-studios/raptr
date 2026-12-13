//! Putting a blueprint's server into a folder, in two steps:
//!
//! 1. [`plan`]: everything is worked out and downloaded (and checked) first: each
//!    file's new content, what changes, what was changed on the server since the last
//!    sync. Nothing in the folder is touched.
//! 2. [`apply`]: the plan is written. With an undo folder, what's replaced or removed
//!    is copied there first, and [`undo`] puts it all back.
//!
//! Raptr owns only what it put there (the [`State`]): copies, plugins and filled-in
//! templates. Files it merged into belong to the server. What leaves the blueprint
//! leaves the server, unless it was changed on the server since.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use sha2::Digest as _;

use super::format::{Blueprint, Files, Format, Source, glob_match, is_settings, plain_relative};
use super::lock::{self, Fit, Lock};
use super::merge;
use super::template;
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
enum Content {
    Bytes(Vec<u8>),
    File(PathBuf),
}

impl Content {
    fn read(&self) -> Result<Vec<u8>> {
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
struct Desired {
    content: Content,
    what: What,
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

fn file_sha256(path: &Path) -> Result<String> {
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

/// `into` + a relative path, as a server path with `/`.
fn join(into: &str, rel: &str) -> String {
    let into = into.trim_matches('/');
    let rel = rel.trim_start_matches("./");
    if into.is_empty() {
        rel.to_string()
    } else if rel.is_empty() {
        into.to_string()
    } else {
        format!("{into}/{rel}")
    }
}

/// The server's own file, as bytes; `None` when it isn't there.
fn current(folder: &Path, rel: &str) -> Option<Vec<u8>> {
    let path = folder.join(rel);
    std::fs::symlink_metadata(&path)
        .ok()
        .filter(|m| m.is_file())
        .and_then(|_| std::fs::read(&path).ok())
}

/// The files of `files`, in order, onto `desired`.
/// A plan as it's being built.
#[derive(Default)]
struct Building {
    desired: IndexMap<String, Desired>,
    deletes: Vec<String>,
    removed: BTreeSet<String>,
    notes: Vec<String>,
}

fn add_files(
    root: &Path,
    files: &Files,
    folder: &Path,
    old: &State,
    b: &mut Building,
) -> Result<()> {
    let Building {
        desired,
        deletes,
        removed,
        notes,
    } = b;
    for entry in files.copy.list() {
        let src = inside_repo(root, &entry.file)?;
        if src.is_dir() {
            for item in walkdir::WalkDir::new(&src)
                .follow_links(false)
                .sort_by_file_name()
            {
                let item = item.map_err(|e| Error::Other(e.to_string()))?;
                if item.file_type().is_symlink() {
                    return Err(Error::InvalidState(format!(
                        "{} is a symlink; blueprints copy real files only.",
                        item.path().display()
                    )));
                }
                if !item.file_type().is_file() || item.file_name() == ".DS_Store" {
                    continue;
                }
                let rel = item
                    .path()
                    .strip_prefix(&src)
                    .map_err(|e| Error::Other(e.to_string()))?
                    .to_string_lossy()
                    .replace('\\', "/");
                put(
                    desired,
                    join(&entry.into, &rel),
                    Content::File(item.path().into()),
                    What::Copy,
                )?;
            }
        } else {
            let to = if entry.into.is_empty() || entry.into.ends_with('/') {
                join(&entry.into, &file_name(&entry.file))
            } else {
                entry.into.clone()
            };
            put(desired, to, Content::File(src), What::Copy)?;
        }
    }
    for m in &files.merge {
        let format = m
            .format
            .or_else(|| Format::of(&m.into))
            .ok_or_else(|| Error::InvalidState(format!("Can't tell {}'s format.", m.into)))?;
        let overlay_path = inside_repo(root, &m.file)?;
        let overlay =
            std::fs::read_to_string(&overlay_path).map_err(Error::io("read", &overlay_path))?;
        let base = match desired.get(&m.into) {
            Some(d) => Some(d.content.read()?),
            None => current(folder, &m.into),
        };
        let Some(base) = base.or_else(|| m.create.then(Vec::new)) else {
            notes.push(format!(
                "{} isn't there yet: it's merged at the first sync after the server makes it.",
                m.into
            ));
            continue;
        };
        let base = String::from_utf8(base)
            .map_err(|_| Error::InvalidState(format!("{} isn't a text file.", m.into)))?;
        let merged = merge::merge(format, &base, &overlay)
            .map_err(|e| Error::InvalidState(format!("Merging {} into {}: {e}", m.file, m.into)))?;
        if merged.comments_lost {
            notes.push(format!(
                "{} was written again without its comments (it's too unusual to edit by line).",
                m.into
            ));
        }
        // A merge into a file the blueprint copies stays the blueprint's.
        let what = match desired.get(&m.into).map(|d| &d.what) {
            Some(What::Copy) => What::Copy,
            _ => What::Merge,
        };
        put(
            desired,
            m.into.clone(),
            Content::Bytes(merged.text.into_bytes()),
            what,
        )?;
    }
    for entry in files.seed.list() {
        let src = inside_repo(root, &entry.file)?;
        let mut items = Vec::new();
        if src.is_dir() {
            for item in walkdir::WalkDir::new(&src).follow_links(false) {
                let item = item.map_err(|e| Error::Other(e.to_string()))?;
                if item.file_type().is_file() {
                    let rel = item
                        .path()
                        .strip_prefix(&src)
                        .map_err(|e| Error::Other(e.to_string()))?
                        .to_string_lossy()
                        .replace('\\', "/");
                    items.push((join(&entry.into, &rel), item.path().to_path_buf()));
                }
            }
        } else {
            let to = if entry.into.is_empty() || entry.into.ends_with('/') {
                join(&entry.into, &file_name(&entry.file))
            } else {
                entry.into.clone()
            };
            items.push((to, src));
        }
        for (to, src) in items {
            if !folder.join(&to).exists() && !desired.contains_key(&to) {
                put(desired, to, Content::File(src), What::Seed)?;
            }
        }
    }
    for path in &files.remove {
        if !old.removed.contains(path) {
            if folder.join(path).is_file() {
                deletes.push(path.clone());
            }
            removed.insert(path.clone());
        }
    }
    Ok(())
}

fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

fn put(
    desired: &mut IndexMap<String, Desired>,
    rel: String,
    content: Content,
    what: What,
) -> Result<()> {
    if is_settings(&rel) {
        return Err(Error::InvalidState(
            "A blueprint can't write raptr.toml, Raptr's own settings.".into(),
        ));
    }
    desired.insert(rel, Desired { content, what });
    Ok(())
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
    let mut building = Building {
        removed: old.removed.clone(),
        ..Default::default()
    };
    for layer in &server.layers {
        let files = blueprint
            .layers
            .get(layer)
            .ok_or_else(|| Error::InvalidState(format!("There's no layer {layer:?}.")))?;
        add_files(root, files, folder, old, &mut building)?;
    }
    if let Some(files) = &server.files {
        add_files(root, files, folder, old, &mut building)?;
    }
    let Building {
        mut desired,
        mut deletes,
        removed,
        mut notes,
    } = building;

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
                if other != file && glob_match(pattern, &other) && !desired.contains_key(&other_rel)
                {
                    deletes.push(other_rel);
                }
            }
        }
        put(
            &mut desired,
            rel,
            content,
            What::Plugin {
                name: name.clone(),
                version,
            },
        )?;
    }

    // Templates: filled in now when the values are known.
    let mut secret_files = BTreeSet::new();
    if let Some(values) = opts.values {
        let mut missing: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let templates: Vec<(String, Content)> = desired
            .iter()
            .filter(|(rel, d)| rel.ends_with(".tmpl") && !matches!(d.what, What::Plugin { .. }))
            .map(|(rel, d)| (rel.clone(), d.content.clone()))
            .collect();
        for (rel, content) in templates {
            let text = String::from_utf8(content.read()?)
                .map_err(|_| Error::InvalidState(format!("{rel} isn't a text file.")))?;
            let filled_name = rel.trim_end_matches(".tmpl").to_string();
            // A file filled in with a password or a secret is never saved back into a
            // blueprint.
            if template::names(&text).iter().any(|n| {
                (n.starts_with("db.") && (n.ends_with(".password") || n.ends_with(".url")))
                    || server.secrets.contains(n)
            }) {
                secret_files.insert(filled_name);
            }
            match template::render(&text, values) {
                Ok(filled) => put(
                    &mut desired,
                    rel.trim_end_matches(".tmpl").to_string(),
                    Content::Bytes(filled.into_bytes()),
                    What::Template,
                )?,
                Err(names) => {
                    for n in names {
                        missing.entry(n).or_default().push(rel.clone());
                    }
                }
            }
        }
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
        secret_files: if opts.values.is_some() {
            secret_files
        } else {
            old.secret_files.clone()
        },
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
    // What left the blueprint, and what `remove` and `replaces` name.
    for (rel, was) in &old.owned {
        if desired.contains_key(rel) || is_settings(rel) {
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

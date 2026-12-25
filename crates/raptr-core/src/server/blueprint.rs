//! Servers linked to a blueprint ([`crate::blueprint`]): linking, previewing a sync,
//! syncing (and rolling back when the server doesn't start), secrets, and what happens
//! at each start.
//!
//! The repo is fetched with this computer's `git` (so its SSH keys and saved sign-ins
//! work), with hooks turned off, into `<data>/repos/`. Each sync reads an exact
//! snapshot of one commit. A folder on this computer is read as it is, uncommitted
//! changes included.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sha2::Digest as _;

use super::blueprint_git::{
    fetch_into, git, holds_sign_in, is_public, local_folder, ls_remote, shellexpand_home,
};
pub use super::blueprint_git::{is_remote_repo, normalize_repo, same_repo, shown_address};
use super::blueprint_version::{self, Step};
use super::update::{Fail, Installer, START_TIMEOUT, WATCH, start_and_watch, stop_and_wait};
use super::{Core, Inner, blocking};
use crate::blueprint::apply::{self, Change, Options, State, Target};
use crate::blueprint::{self as bp, Loaded};
use crate::model::{BlueprintLink, QueuedSync, Synced};
use crate::storage::activity::{Event as Activity, Kind};
use crate::{Error, Result, ServerState};

/// The settings change that stands for Java's heap and flags.
const JAVA_KEY: &str = "\u{0}java";

/// What a sync would do, for the preview.
#[derive(Debug, Clone, Serialize)]
pub struct Preview {
    pub commit: String,
    pub subject: String,
    /// The last synced commit, if any.
    pub synced: Option<String>,
    pub changes: Vec<Change>,
    pub notes: Vec<String>,
    /// Secrets the blueprint needs for this server, and whether each is set.
    pub secrets: Vec<SecretNeed>,
    /// Settings the blueprint sets that differ from the server's ("Memory: 4096 → 8192 MB").
    pub settings: Vec<String>,
    /// Databases it makes, links, sets plugins up for and unlinks.
    pub databases: Vec<super::blueprint_databases::DbChange>,
    /// Console commands it runs once, new or changed since they last ran.
    pub once: Vec<String>,
    /// The user trusts the blueprint.
    pub trusted: bool,
    /// The server runs on this computer (not in a container), so the blueprint's jars
    /// and plugins run as the user.
    pub runs_here: bool,
    /// The blueprint's profiles, by name.
    pub profiles: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SecretNeed {
    pub name: String,
    pub ask: Option<String>,
    pub optional: bool,
    pub generate: bool,
    pub set: bool,
}

/// What a blueprint brings, shown before its servers are made or one is linked.
#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub servers: Vec<String>,
    /// Its plugins (jars: code), by name.
    pub plugins: Vec<String>,
    /// Servers whose egg comes from the repo.
    pub repo_eggs: Vec<String>,
    /// Some of its servers type console commands once (`once`).
    pub once: bool,
    /// It's a folder on this computer.
    pub local: bool,
    /// A container engine answers here, so an untrusted blueprint's servers can run in
    /// containers.
    pub containers: bool,
    /// Its profiles, by name: what differs on some machines.
    pub profiles: Vec<String>,
}

/// How a sync ended.
#[derive(Debug, Clone, Serialize)]
pub struct SyncOutcome {
    pub commit: String,
    pub changed: usize,
    /// It runs the new files and passed its check.
    pub checked: bool,
    pub message: String,
}

/// A fetched commit, read from its snapshot.
struct Fetched {
    commit: String,
    subject: String,
    loaded: Loaded,
}

/// A whole commit id, not a short one or a branch.
fn is_full_commit(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Something to pin to or sync: a commit id, at least 7 long.
fn check_commit(commit: &str) -> Result<()> {
    if (7..=64).contains(&commit.len()) && commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(());
    }
    Err(Error::InvalidState("That isn't a commit.".into()))
}

/// Refuses an address with a password or token in it for a new link.
fn check_address(repo: &str) -> Result<()> {
    if holds_sign_in(repo) {
        return Err(Error::InvalidState(
            "Leave the password or token out of the address: it would be saved with the server's settings, where the server can read it. Connect GitHub instead (here in the app, or with `raptr github login`)."
                .into(),
        ));
    }
    Ok(())
}

/// Fetches the link's commit and reads the blueprint in it.
fn fetch(paths: &crate::storage::paths::Paths, link: &BlueprintLink) -> Result<Fetched> {
    fetch_at(paths, link, None)
}

/// [`fetch`], at `commit` instead of what the link follows (a folder is always used as
/// it is).
fn fetch_at(
    paths: &crate::storage::paths::Paths,
    link: &BlueprintLink,
    commit: Option<&str>,
) -> Result<Fetched> {
    let (root, commit, subject) = match local_folder(&link.repo) {
        Some(folder) => {
            let is_git = folder.join(".git").exists();
            // Only what reads the repo, never `git status`: it can run programs a
            // folder's `.git/config` names (filters, a file monitor).
            let (commit, subject) = if is_git {
                let head = git(paths, Some(&folder), &["rev-parse", "--short=12", "HEAD"])
                    .unwrap_or_else(|_| "working copy".into());
                let subject = git(
                    paths,
                    Some(&folder),
                    &["log", "-1", "--no-show-signature", "--format=%s"],
                )
                .unwrap_or_default();
                (head, subject)
            } else {
                ("folder".into(), String::new())
            };
            (folder, commit, subject)
        }
        None => {
            let url = normalize_repo(&link.repo);
            let key = hex::encode(&sha2::Sha256::digest(url.as_bytes())[..8]);
            let store = paths.repos().join(&key);
            if !store.join("HEAD").exists() {
                std::fs::create_dir_all(&store).map_err(Error::io("create folder", &store))?;
                git(paths, Some(&store), &["init", "--bare", "--quiet"])?;
            }
            let wanted = commit
                .or(link.pinned.as_deref())
                .or(link.r#ref.as_deref())
                .filter(|r| !r.is_empty())
                .unwrap_or("HEAD");
            // A commit that's here already never changes, so it needs no network.
            let have = is_full_commit(wanted)
                && git(
                    paths,
                    Some(&store),
                    &["cat-file", "-e", &format!("{wanted}^{{commit}}")],
                )
                .is_ok();
            let commit = if have {
                wanted.to_string()
            } else {
                fetch_into(paths, &store, &url, wanted)?;
                git(paths, Some(&store), &["rev-parse", "FETCH_HEAD"])?
            };
            let subject = git(paths, Some(&store), &["log", "-1", "--format=%s", &commit])
                .unwrap_or_default();
            let snapshot = paths
                .repos()
                .join(format!("{key}-{}", &commit[..12.min(commit.len())]));
            if !snapshot.is_dir() {
                let part = snapshot.with_extension("part");
                let _ = std::fs::remove_dir_all(&part);
                std::fs::create_dir_all(&part).map_err(Error::io("create folder", &part))?;
                let tar = Command::new("git")
                    .args(["-c", "core.autocrlf=false", "-c", "core.eol=lf"])
                    .args(["archive", "--format=tar", &commit])
                    .current_dir(&store)
                    .stdin(std::process::Stdio::null())
                    .output()
                    .map_err(|e| Error::Other(format!("couldn't run git: {e}")))?;
                if !tar.status.success() {
                    return Err(Error::InvalidState(format!(
                        "Git couldn't read commit {commit}."
                    )));
                }
                let mut archive = tar::Archive::new(std::io::Cursor::new(tar.stdout));
                archive.set_preserve_permissions(false);
                for entry in archive.entries().map_err(Error::io("read", &store))? {
                    let mut entry = entry.map_err(Error::io("read", &store))?;
                    // Real files and folders only: a symlink in the repo stays out.
                    if !matches!(
                        entry.header().entry_type(),
                        tar::EntryType::Regular | tar::EntryType::Directory
                    ) {
                        continue;
                    }
                    entry.unpack_in(&part).map_err(Error::io("unpack", &part))?;
                }
                std::fs::rename(&part, &snapshot).map_err(Error::io("move", &snapshot))?;
                prune_snapshots(paths, &key, &snapshot);
            }
            (snapshot, commit, subject)
        }
    };
    let file = match &link.path {
        Some(p) if !p.is_empty() => {
            if !bp::format::plain_relative(p) {
                return Err(Error::InvalidState(
                    "The blueprint's path must be inside the repo.".into(),
                ));
            }
            root.join(p)
        }
        _ => bp::find(&root).ok_or_else(|| {
            Error::InvalidState(format!(
                "There's no {} in the repo (looked at the top, server/ and deploy/).",
                bp::FILE
            ))
        })?,
    };
    let loaded = Loaded::read_in(&file, root)?.use_profile(link.profile.as_deref())?;
    Ok(Fetched {
        commit,
        subject,
        loaded,
    })
}

/// Keeps the newest two snapshots of a repo.
fn prune_snapshots(paths: &crate::storage::paths::Paths, key: &str, keep: &Path) {
    let Ok(entries) = std::fs::read_dir(paths.repos()) else {
        return;
    };
    let mut old: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with(&format!("{key}-")) && !name.ends_with(".part") && e.path() != keep
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    old.sort();
    old.reverse();
    for (_, path) in old.into_iter().skip(1) {
        let _ = std::fs::remove_dir_all(path);
    }
}

// ---- Saved state and secrets -------------------------------------------------------

fn state_path(paths: &crate::storage::paths::Paths, id: &str) -> PathBuf {
    paths.blueprint(id).join("state.json")
}

fn secrets_path(paths: &crate::storage::paths::Paths, id: &str) -> PathBuf {
    paths.blueprint(id).join("secrets.json")
}

/// A linked server's sync state. Only a missing file is a fresh start: one that can't be
/// read is an error, so a sync never forgets which files are Raptr's.
pub(super) fn read_state(paths: &crate::storage::paths::Paths, id: &str) -> Result<State> {
    read_json(&state_path(paths, id))
}

/// `path` as JSON, or the default when there's no file.
fn read_json<T: Default + serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| Error::Config {
            path: path.to_path_buf(),
            message: format!("{e}\nFix the file or delete it, then try again."),
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(Error::io("read", path)(e)),
    }
}

pub(super) fn write_state(
    paths: &crate::storage::paths::Paths,
    id: &str,
    state: &State,
) -> Result<()> {
    let path = state_path(paths, id);
    std::fs::create_dir_all(paths.blueprint(id))
        .map_err(Error::io("create folder", paths.blueprint(id)))?;
    let text = serde_json::to_string_pretty(state).map_err(|e| Error::Other(e.to_string()))?;
    crate::storage::store::write_atomic(&path, text.as_bytes())
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct Secrets(BTreeMap<String, String>);

/// A linked server's secrets. Only a missing file is "none yet".
fn read_secrets(paths: &crate::storage::paths::Paths, id: &str) -> Result<Secrets> {
    read_json(&secrets_path(paths, id))
}

fn write_secrets(paths: &crate::storage::paths::Paths, id: &str, secrets: &Secrets) -> Result<()> {
    std::fs::create_dir_all(paths.blueprint(id))
        .map_err(Error::io("create folder", paths.blueprint(id)))?;
    let text = serde_json::to_string_pretty(secrets).map_err(|e| Error::Other(e.to_string()))?;
    crate::storage::store::write_atomic_private(&secrets_path(paths, id), text.as_bytes())
}

/// A random value for a `generate`d secret.
fn generated() -> String {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).expect("random numbers");
    hex::encode(bytes)
}

// ---- The sync ----------------------------------------------------------------------

/// A server's `once` commands and their hash, when it has a file of them.
fn once_commands(loaded: &Loaded, server: &str) -> Option<(String, Vec<String>)> {
    let once = loaded.blueprint.servers.get(server)?.once.as_ref()?;
    let path = apply::inside_repo(&loaded.root, once).ok()?;
    let text = std::fs::read_to_string(path).ok()?;
    let hash = hex::encode(sha2::Sha256::digest(text.as_bytes()));
    let commands = text
        .lines()
        .map(|l| l.trim().trim_start_matches('/').to_string())
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("//"))
        .collect();
    Some((hash, commands))
}

const ONLY_TRUSTED: &str =
    "Syncing new commits by itself skips the preview, so it's only for a blueprint you trust.";

/// Why a sync into this server isn't allowed: its blueprint isn't trusted and the
/// server runs on this computer, where the blueprint's plugins would run as the user.
fn untrusted_here(config: &crate::ServerConfig) -> Option<String> {
    let link = config.blueprint.as_ref()?;
    (!link.trusted && config.backend == crate::model::BackendKind::Native).then(|| {
        "This server runs on this computer, and its blueprint isn't trusted: its jars and plugins would run as you. Trust the blueprint (Settings → Blueprint) if it's yours or you trust whoever made it.".to_string()
    })
}

impl Inner {
    pub(super) fn link(&self, id: &str) -> Result<BlueprintLink> {
        self.config(id)?
            .blueprint
            .ok_or_else(|| Error::InvalidState("This server isn't linked to a blueprint.".into()))
    }

    /// The servers here following the same blueprint (repo, path and branch) as this
    /// one, itself included: `(id, its name in the blueprint)`.
    pub(crate) fn network(&self, id: &str) -> Vec<(String, String)> {
        let Ok(Some(me)) = self.config(id).map(|c| c.blueprint) else {
            return Vec::new();
        };
        self.server_ids()
            .into_iter()
            .filter_map(|other| {
                let link = self.config(&other).ok()?.blueprint?;
                same_blueprint(&me, &link).then_some((other, link.server))
            })
            .collect()
    }

    /// The values `.tmpl` files get: only what the blueprint declares for the server
    /// (its variables, its secrets, generated ones made now, and its databases), and
    /// the built-ins (its name, port and memory, and its network's ports). The server's
    /// other settings and other databases stay out of reach.
    fn values(&self, id: &str, loaded: &Loaded, server: &str) -> Result<BTreeMap<String, String>> {
        let config = self.config(id)?;
        let mut values: BTreeMap<String, String> = ["PORT", "SERVER_PORT", "MEMORY"]
            .into_iter()
            .filter_map(|k| Some((k.to_string(), config.values.get(k)?.clone())))
            .collect();
        // Held from looking at the network's secrets to saving this one's, so two servers
        // syncing at once can't each make their own.
        let making = super::lock(&self.blueprint_secrets);
        let mut secrets = read_secrets(&self.paths, id)?;
        let mut made = false;
        let declared = loaded.blueprint.servers.get(server);
        if let Some(s) = declared {
            values.extend(s.variables.clone());
            for name in &s.secrets {
                let def = loaded
                    .blueprint
                    .secrets
                    .get(name)
                    .cloned()
                    .unwrap_or_default();
                if def.generate && !secrets.0.contains_key(name) {
                    // The same on every server of the network: a peer's, or a new one.
                    let shared = self
                        .network(id)
                        .into_iter()
                        .filter(|(peer, _)| peer != id)
                        .find_map(|(peer, _)| {
                            read_secrets(&self.paths, &peer).ok()?.0.get(name).cloned()
                        });
                    secrets
                        .0
                        .insert(name.clone(), shared.unwrap_or_else(generated));
                    made = true;
                }
                match secrets.0.get(name) {
                    Some(v) => {
                        values.insert(name.clone(), v.clone());
                    }
                    // An optional secret left unset is empty.
                    None if def.optional => {
                        values.insert(name.clone(), String::new());
                    }
                    None => {}
                }
            }
        }
        if made {
            write_secrets(&self.paths, id, &secrets)?;
        }
        drop(making);
        // What this sync changes them to.
        if let Some(memory) = declared.and_then(|s| s.memory) {
            values.insert("MEMORY".into(), memory.to_string());
        }
        let new_port = match self.port_step(id, loaded, server) {
            Some((key, Step::Change(port))) => {
                values.insert(key.into(), port.clone());
                Some(port)
            }
            _ => None,
        };
        if let Some(port) = values
            .get("PORT")
            .or_else(|| values.get("SERVER_PORT"))
            .cloned()
        {
            values.entry("PORT".into()).or_insert(port.clone());
            values.entry("SERVER_PORT".into()).or_insert(port);
        }
        values.insert("SERVER_NAME".into(), config.name.clone());
        // Where the network's servers are: `${servers.survival.port}`.
        for (peer, name) in self.network(id) {
            let own = new_port.clone().filter(|_| peer == id);
            if let Some(port) = own.or_else(|| {
                let c = self.config(&peer).ok()?;
                c.values
                    .get("PORT")
                    .or_else(|| c.values.get("SERVER_PORT"))
                    .cloned()
            }) {
                values.insert(format!("servers.{name}.port"), port.clone());
                values.insert(
                    format!("servers.{name}.address"),
                    format!("127.0.0.1:{port}"),
                );
            }
        }
        if let Some(m) = values.get("MEMORY").cloned() {
            values.entry("SERVER_MEMORY".into()).or_insert(m);
        }
        // The databases it declares: `{{db.luckperms.host}}`.
        let labels: BTreeSet<&str> = declared
            .map(|s| s.databases.iter().map(String::as_str).collect())
            .unwrap_or_default();
        values.extend(self.db_values(id).into_iter().filter(|(key, _)| {
            key.split('.')
                .nth(1)
                .is_some_and(|label| labels.contains(label))
        }));
        Ok(values)
    }

    /// `db.<label>.<key>` for each database linked to the server, as eggs' templates
    /// get them at its start.
    fn db_values(&self, id: &str) -> BTreeMap<String, String> {
        use crate::databases::servers::{Linked, templates_for};
        let state = self.dbs.snapshot();
        let linked: Vec<Linked> = state
            .links_of(id)
            .into_iter()
            .filter_map(|l| {
                let engine = state
                    .database(&l.database)
                    .and_then(|d| state.host(&d.host))?
                    .engine;
                let connection =
                    crate::databases::api::connection(self, &l.database, Some(id)).ok()?;
                Some(Linked {
                    label: l.label.clone(),
                    engine,
                    connection,
                })
            })
            .collect();
        templates_for(&linked).into_iter().collect()
    }

    fn needs(&self, id: &str, loaded: &Loaded, server: &str) -> Vec<SecretNeed> {
        // Only shown: one that can't be read shows its secrets as not set.
        let secrets = read_secrets(&self.paths, id).unwrap_or_else(|e| {
            tracing::warn!("{id}: {e}");
            Secrets::default()
        });
        loaded
            .blueprint
            .servers
            .get(server)
            .map(|s| {
                s.secrets
                    .iter()
                    .map(|name| {
                        let def = loaded
                            .blueprint
                            .secrets
                            .get(name)
                            .cloned()
                            .unwrap_or_default();
                        SecretNeed {
                            name: name.clone(),
                            ask: def.ask.clone(),
                            optional: def.optional,
                            generate: def.generate,
                            set: def.generate || secrets.0.get(name).is_some_and(|v| !v.is_empty()),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The blueprint's settings for this server that differ from its own, as
    /// `(key, new value, words)`.
    fn setting_changes(
        &self,
        id: &str,
        loaded: &Loaded,
        server: &str,
    ) -> Result<Vec<(String, String, String)>> {
        let config = self.config(id)?;
        let Some(s) = loaded.blueprint.servers.get(server) else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        if let Some(memory) = s.memory {
            let now = config.values.get("MEMORY").cloned().unwrap_or_default();
            if now != memory.to_string() {
                out.push((
                    "MEMORY".into(),
                    memory.to_string(),
                    format!(
                        "Memory: {} → {memory} MB",
                        if now.is_empty() { "—" } else { &now }
                    ),
                ));
            }
        }
        if let Some((key, Step::Change(port))) = self.port_step(id, loaded, server) {
            let now = config.values.get(key).cloned().unwrap_or_default();
            out.push((key.into(), port.clone(), format!("Port: {now} → {port}")));
        }
        for (key, value) in &s.variables {
            let now = config.values.get(key).cloned().unwrap_or_default();
            if now != *value {
                out.push((
                    key.clone(),
                    value.clone(),
                    format!("{key}: {now:?} → {value:?}"),
                ));
            }
        }
        // Secrets that are the egg's own settings (Valheim's PASSWORD, Rust's RCON_PASS)
        // reach it as those settings; the preview never shows their values.
        if let Ok(recipe) = loaded.recipe(server) {
            let secrets = read_secrets(&self.paths, id)?;
            for name in &s.secrets {
                let is_variable = recipe.variables.iter().any(|v| v.key == *name);
                let generated = loaded
                    .blueprint
                    .secrets
                    .get(name)
                    .is_some_and(|d| d.generate);
                let value = secrets.0.get(name).cloned().or_else(|| {
                    generated
                        .then(|| self.values(id, loaded, server).ok()?.get(name).cloned())
                        .flatten()
                });
                if let (true, Some(value)) = (is_variable, value)
                    && config.values.get(name) != Some(&value)
                {
                    out.push((name.clone(), value, format!("{name}: set from its secret")));
                }
            }
        }
        let java = self.java_for(id, loaded, server)?;
        if java != config.java {
            let words = match &java {
                None => "Java: back to the server type's own settings".to_string(),
                Some(j) => {
                    let mut parts = Vec::new();
                    if let Some(h) = j.heap_mb {
                        parts.push(format!("a {h} MB heap"));
                    }
                    if !j.flags.is_empty() {
                        parts.push(format!("flags {}", j.flags.join(" ")));
                    }
                    format!("Java: {}", parts.join(", "))
                }
            };
            out.push((JAVA_KEY.into(), String::new(), words));
        }
        Ok(out)
    }

    /// The Java heap and flags the blueprint gives this server (a share of its memory
    /// worked out now).
    fn java_for(
        &self,
        id: &str,
        loaded: &Loaded,
        server: &str,
    ) -> Result<Option<crate::model::JavaTuning>> {
        let config = self.config(id)?;
        let Some(s) = loaded.blueprint.servers.get(server) else {
            return Ok(None);
        };
        let Some(java) = &s.java else {
            return Ok(None);
        };
        let memory = s
            .memory
            .or_else(|| config.values.get("MEMORY").and_then(|m| m.parse().ok()));
        let heap_mb = match java.heap.as_deref().and_then(bp::format::parse_heap) {
            Some(bp::format::Heap::Mib(n)) => Some(n),
            Some(bp::format::Heap::Share(p)) => memory.map(|m| m * u64::from(p) / 100),
            None => None,
        };
        let flags = java
            .flags
            .as_deref()
            .map(|f| f.split_whitespace().map(str::to_string).collect())
            .unwrap_or_default();
        Ok(Some(crate::model::JavaTuning { heap_mb, flags }))
    }

    async fn plan_sync(
        self: &Arc<Self>,
        id: &str,
        take: BTreeSet<String>,
        fill: bool,
    ) -> Result<(Fetched, apply::Plan, Vec<SecretNeed>)> {
        let fetched = self.fetch_linked(id, None).await?;
        self.plan_fetched(id, fetched, take, fill).await
    }

    /// Notes that the server's repo can't be read, or (`None`) that it can again. A new
    /// problem goes in the activity log, once.
    fn repo_problem(&self, id: &str, problem: Option<String>) {
        let mut all = super::lock(&self.repo_problems);
        let Some(problem) = problem else {
            all.remove(id);
            return;
        };
        if all.insert(id.to_string(), problem.clone()).is_none() {
            drop(all);
            self.log(
                id,
                Activity::new(
                    Kind::Install,
                    format!("Couldn't look for changes to its blueprint. {problem}"),
                )
                .event("blueprint_unreadable"),
            );
        }
    }

    /// Refuses an untrusted blueprint a private repo of someone else's: the machine's
    /// GitHub sign-in may read it, but whoever wrote the blueprint may not.
    async fn check_private_plugins(
        &self,
        link: &BlueprintLink,
        loaded: &Loaded,
        server: &str,
        token: Option<&str>,
    ) -> Result<()> {
        // A folder here is already this computer's own.
        let trusted = link.trusted || local_folder(&link.repo).is_some();
        let (false, Some(token), Some(server)) =
            (trusted, token, loaded.blueprint.servers.get(server))
        else {
            return Ok(());
        };
        let owner = |repo: &str| repo.split('/').next().unwrap_or("").to_ascii_lowercase();
        let ours = bp::lock::github_repo_of(&normalize_repo(&link.repo)).map(|r| owner(&r));
        let mut looked = BTreeSet::new();
        for name in &server.plugins {
            let Some(repo) = loaded
                .blueprint
                .plugins
                .get(name)
                .and_then(|p| p.github.as_deref())
            else {
                continue;
            };
            if ours.as_deref() == Some(owner(repo).as_str()) || !looked.insert(repo) {
                continue;
            }
            if bp::lock::is_private(&self.http, repo, token).await? {
                return Err(Error::InvalidState(format!(
                    "{name} comes from {repo}, a private repo that isn't the blueprint owner's. This machine's GitHub sign-in downloads it only for a blueprint you trust."
                )));
            }
        }
        Ok(())
    }

    /// The linked server's blueprint, fetched; it has to still have the server.
    async fn fetch_linked(&self, id: &str, commit: Option<String>) -> Result<Fetched> {
        let link = self.link(id)?;
        let paths = self.paths.clone();
        let fetched = blocking(move || fetch_at(&paths, &link, commit.as_deref())).await?;
        self.repo_problem(id, None);
        let server = self.link(id)?.server;
        if !fetched.loaded.blueprint.servers.contains_key(&server) {
            return Err(Error::InvalidState(format!(
                "The blueprint has no server {server:?} any more."
            )));
        }
        Ok(fetched)
    }

    async fn plan_fetched(
        self: &Arc<Self>,
        id: &str,
        fetched: Fetched,
        take: BTreeSet<String>,
        fill: bool,
    ) -> Result<(Fetched, apply::Plan, Vec<SecretNeed>)> {
        let link = self.link(id)?;
        let server = link.server.clone();
        let needs = self.needs(id, &fetched.loaded, &server);
        let missing = needs.iter().any(|n| !n.set && !n.optional);
        let values = self.values(id, &fetched.loaded, &server)?;
        let lookup = |name: &str| values.get(name).cloned();
        let (plugin_dir, fit) = fetched.loaded.fit(&server);
        let folder = self.paths.server(id);
        let old = read_state(&self.paths, id)?;
        let paths = self.paths.clone();
        let token = blocking(move || Ok(crate::integrations::github::token(&paths))).await?;
        self.check_private_plugins(&link, &fetched.loaded, &server, token.as_deref())
            .await?;
        let plan = apply::plan(
            &self.http,
            &fetched.loaded.root,
            &fetched.loaded.blueprint,
            &fetched.loaded.lock,
            &Target {
                name: &server,
                folder: &folder,
                plugin_dir,
                fit,
            },
            &old,
            &Options {
                cache: self.paths.blueprint_cache(),
                github_token: token,
                commit: bp::lock::github_repo_of(&normalize_repo(&link.repo)).map(|repo| {
                    bp::lock::Commit {
                        repo,
                        sha: fetched.commit.clone(),
                    }
                }),
                locked: false,
                dev: link.dev && local_folder(&link.repo).is_some(),
                take,
                values: (fill && !missing).then_some(&lookup as apply::Values),
                known: read_releases(&self.paths, id)
                    .into_iter()
                    .find(|r| r.ok && r.commit == fetched.commit)
                    .map(|r| r.pins)
                    .unwrap_or_default(),
            },
        )
        .await?;
        Ok((fetched, plan, needs))
    }

    /// Applies a sync to a stopped server: files, then settings. What it replaces is
    /// copied into `undo` first.
    async fn apply_sync(
        self: &Arc<Self>,
        id: &str,
        fetched: &Fetched,
        plan: apply::Plan,
        undo: &Path,
        check: Option<Vec<String>>,
    ) -> Result<()> {
        let folder = self.paths.server(id);
        let undo2 = undo.to_path_buf();
        let mut state = plan.state.clone();
        blocking(move || apply::apply(&plan, &folder, Some(&undo2))).await?;
        // `once` commands not run yet (this version of them) wait for the server to run.
        let server = self.link(id)?.server;
        if let Some((hash, commands)) = once_commands(&fetched.loaded, &server)
            && state.once_done.as_deref() != Some(hash.as_str())
        {
            state.once_pending = Some((hash, commands));
        }
        // Synced while stopped: checked at its next start.
        if let Some(lines) = check {
            state.check_pending = Some((fetched.commit.clone(), lines));
        }
        write_state(&self.paths, id, &state)?;
        let settings = self.setting_changes(id, &fetched.loaded, &self.link(id)?.server)?;
        let java = self.java_for(id, &fetched.loaded, &self.link(id)?.server)?;
        let commit = fetched.commit.clone();
        let subject = fetched.subject.clone();
        // Keys are the blueprint's egg's settings; values follow the server's own egg.
        let recipe = self.recipe(&self.config(id)?.recipe);
        let egg = fetched.loaded.recipe(&self.link(id)?.server).ok();
        self.modify_config(id, |c| {
            for (key, value, _) in &settings {
                if key == JAVA_KEY {
                    c.java = java.clone();
                } else {
                    check_variable(egg.as_ref().or(recipe.as_ref()), key, value)?;
                    c.values.insert(key.clone(), value.clone());
                }
            }
            // The egg's own rules, as for a value typed in Settings.
            if let Some(recipe) = &recipe {
                recipe.check_values(&c.values)?;
            }
            if let Some(link) = &mut c.blueprint {
                link.sync_at_next_start = false;
                link.queued = None;
                link.synced = Some(Synced {
                    commit,
                    subject,
                    at: chrono::Local::now(),
                });
            }
            Ok(())
        })?;
        prune_undo(&self.paths.blueprint(id).join("undo"));
        Ok(())
    }

    /// Puts a server back as it was before a sync: its files from `undo` (when the sync
    /// got as far as writing), and its saved state and settings.
    async fn put_back(
        self: &Arc<Self>,
        id: &str,
        undo: &Path,
        state_before: &State,
        config_before: &crate::ServerConfig,
        backup: Option<&str>,
    ) -> Result<()> {
        // The game version changed: the backup from before has every file.
        if let Some(name) = backup {
            blueprint_version::undo(self, id, config_before, name).await?;
        } else if undo.join(apply::UNDO_LIST).is_file() {
            let folder = self.paths.server(id);
            let undo2 = undo.to_path_buf();
            blocking(move || apply::undo(&folder, &undo2)).await?;
        }
        write_state(&self.paths, id, state_before)?;
        self.modify_config(id, |c| {
            c.values = config_before.values.clone();
            c.java = config_before.java.clone();
            if let (Some(now), Some(before)) = (&mut c.blueprint, &config_before.blueprint) {
                now.synced = before.synced.clone();
            }
            Ok(())
        })
    }

    /// Waits for the blueprint's `check` lines in this run's console.
    async fn wait_for_check(&self, id: &str, lines: &[String]) -> std::result::Result<(), String> {
        let began = Instant::now();
        loop {
            let missing: Vec<&String> = lines.iter().filter(|l| !self.console_has(id, l)).collect();
            if missing.is_empty() {
                return Ok(());
            }
            match self.state(id) {
                Ok(ServerState::Running | ServerState::Starting) => {}
                _ => return Err("It stopped before saying it started.".into()),
            }
            if began.elapsed() > START_TIMEOUT {
                return Err(format!(
                    "It never said {}.",
                    missing
                        .iter()
                        .map(|m| format!("{m:?}"))
                        .collect::<Vec<_>>()
                        .join(" or ")
                ));
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }
}

/// One sync of a linked server.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Release {
    pub commit: String,
    pub subject: String,
    pub at: chrono::DateTime<chrono::Local>,
    /// Files written or removed.
    pub changed: usize,
    /// It synced (and, when it was restarted, started).
    pub ok: bool,
    pub message: String,
    /// Plugins looked up at this sync (`github` ones), with the hash of each file:
    /// rolling back to this commit installs exactly these again.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pins: BTreeMap<String, bp::lock::Pin>,
}

fn releases_path(paths: &crate::storage::paths::Paths, id: &str) -> PathBuf {
    paths.blueprint(id).join("releases.json")
}

fn read_releases(paths: &crate::storage::paths::Paths, id: &str) -> Vec<Release> {
    std::fs::read_to_string(releases_path(paths, id))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Adds a sync to the history (the newest 50 are kept). A sync of the same commit
/// that changed nothing isn't a new release.
fn record_release(paths: &crate::storage::paths::Paths, id: &str, release: Release) {
    let mut all = read_releases(paths, id);
    if release.changed == 0
        && release.ok
        && all
            .first()
            .is_some_and(|r| r.commit == release.commit && r.ok)
    {
        return;
    }
    all.insert(0, release);
    all.truncate(50);
    if let Ok(text) = serde_json::to_string_pretty(&all) {
        let _ = std::fs::create_dir_all(paths.blueprint(id));
        let _ = crate::storage::store::write_atomic(&releases_path(paths, id), text.as_bytes());
    }
}

/// Two links to the same blueprint: the same repo, path and branch.
fn same_blueprint(a: &BlueprintLink, b: &BlueprintLink) -> bool {
    normalize_repo(&a.repo) == normalize_repo(&b.repo)
        && a.path.as_deref().unwrap_or("") == b.path.as_deref().unwrap_or("")
        && a.r#ref.as_deref().unwrap_or("") == b.r#ref.as_deref().unwrap_or("")
}

/// Keeps the newest five undo copies.
fn prune_undo(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut names: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    names.sort();
    let n = names.len();
    for path in names.into_iter().take(n.saturating_sub(5)) {
        let _ = std::fs::remove_dir_all(path);
    }
}

impl Core {
    /// Links a server to a blueprint after checking it: the repo is fetched and the
    /// blueprint read, and it has to have the server named.
    pub async fn blueprint_link(&self, id: &str, mut link: BlueprintLink) -> Result<Preview> {
        let inner = self.inner.clone();
        inner.config(id)?;
        check_address(&link.repo)?;
        link.repo = normalize_repo(&link.repo);
        link.synced = None;
        link.sync_at_next_start = false;
        link.queued = None;
        if link.sync_before_start && !link.trusted {
            return Err(Error::InvalidState(ONLY_TRUSTED.into()));
        }
        link.profile = link
            .profile
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty());
        let paths = inner.paths.clone();
        let probe = link.clone();
        let fetched = blocking(move || fetch(&paths, &probe)).await?;
        if !fetched.loaded.blueprint.servers.contains_key(&link.server) {
            let names: Vec<&String> = fetched.loaded.blueprint.servers.keys().collect();
            return Err(Error::InvalidState(format!(
                "The blueprint has no server {:?}; it has {}.",
                link.server,
                names
                    .iter()
                    .map(|n| n.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
        inner.modify_config(id, |c| {
            c.blueprint = Some(link.clone());
            Ok(())
        })?;
        let _ = std::fs::remove_file(state_path(&inner.paths, id));
        inner.log(
            id,
            Activity::new(
                Kind::Settings,
                format!("Linked to the blueprint in {}", shown_address(&link.repo)),
            )
            .event("blueprint_linked"),
        );
        self.blueprint_preview(id).await
    }

    /// Why a linked server's repo couldn't be read when Raptr last looked, if it couldn't.
    pub fn blueprint_problem(&self, id: &str) -> Option<String> {
        super::lock(&self.inner.repo_problems).get(id).cloned()
    }

    /// Whether anyone can read this repo, without this machine's sign-ins.
    pub(crate) async fn repo_is_public(&self, repo: &str) -> Result<bool> {
        let (paths, url) = (self.inner.paths.clone(), normalize_repo(repo));
        blocking(move || Ok(is_public(&paths, &url))).await
    }

    /// Unlinks a server. Its files stay as they are.
    pub fn blueprint_unlink(&self, id: &str) -> Result<()> {
        self.inner.repo_problem(id, None);
        self.inner.modify_config(id, |c| {
            c.blueprint = None;
            Ok(())
        })?;
        let _ = std::fs::remove_dir_all(self.inner.paths.blueprint(id));
        Ok(())
    }

    /// What a blueprint in a repo brings, before anything is made or linked: its
    /// servers, plugins and eggs from the repo, and whether its servers could run in a
    /// container here.
    pub async fn blueprint_servers(
        &self,
        repo: &str,
        r#ref: Option<String>,
        path: Option<String>,
    ) -> Result<Summary> {
        check_address(repo)?;
        let paths = self.inner.paths.clone();
        let link = BlueprintLink {
            repo: normalize_repo(repo),
            r#ref,
            path,
            server: String::new(),
            sync_before_start: false,
            sync_at_next_start: false,
            queued: None,
            synced: None,
            pinned: None,
            auto: Default::default(),
            latest: None,
            dev: false,
            trusted: false,
            profile: None,
        };
        let local = local_folder(&link.repo).is_some();
        let fetched = blocking(move || fetch(&paths, &link)).await?;
        let b = &fetched.loaded.blueprint;
        let containers = crate::runtime::docker::docker_status().await
            == crate::runtime::docker::DockerStatus::Running;
        Ok(Summary {
            servers: b.servers.keys().cloned().collect(),
            profiles: b.profiles.keys().cloned().collect(),
            plugins: b.plugins.keys().cloned().collect(),
            repo_eggs: b
                .servers
                .iter()
                .filter(|(_, s)| matches!(s.egg, bp::EggRef::Repo { .. }))
                .map(|(n, _)| n.clone())
                .collect(),
            once: b.servers.values().any(|s| s.once.is_some()),
            local,
            containers,
        })
    }

    /// What a sync would do now. Nothing changes.
    pub async fn blueprint_preview(&self, id: &str) -> Result<Preview> {
        let inner = self.inner.clone();
        // Values a template needs that aren't there yet (a server of the network not
        // linked yet) don't stop the preview: they're a note, and the sync waits.
        let (fetched, plan, secrets, waiting) =
            match inner.plan_sync(id, BTreeSet::new(), true).await {
                Ok((f, p, s)) => (f, p, s, None),
                Err(Error::InvalidState(why)) if why.starts_with("These values are needed") => {
                    let (f, p, s) = inner.plan_sync(id, BTreeSet::new(), false).await?;
                    (f, p, s, Some(why))
                }
                Err(e) => return Err(e),
            };
        let link = inner.link(id)?;
        let db_plan = super::blueprint_databases::plan(&inner, id, &fetched.loaded)?;
        let mut notes = plan.notes.clone();
        let new_database = db_plan.steps.iter().any(|s| {
            matches!(
                s,
                bp::databases::Step::Make { .. } | bp::databases::Step::Link { .. }
            )
        });
        notes.extend(waiting.map(|why| {
            if new_database && why.contains("db.") {
                "Files that use its databases are filled in when it syncs, once they're linked."
                    .to_string()
            } else {
                why
            }
        }));
        if secrets.iter().any(|s| !s.set && !s.optional) {
            notes.push("Fill in the secrets it needs; files that use them are made then.".into());
        }
        let mut settings: Vec<String> = inner
            .setting_changes(id, &fetched.loaded, &link.server)?
            .into_iter()
            .map(|(_, _, words)| words)
            .collect();
        match inner.version_step(id, &fetched.loaded, &link.server) {
            Some(Step::Change(to)) => settings.insert(
                0,
                format!(
                    "Version: {} → {to} (backed up first)",
                    inner.version_now(id)?
                ),
            ),
            Some(Step::Leave(why)) => notes.push(why),
            None => {}
        }
        if let Some((_, Step::Leave(why))) = inner.port_step(id, &fetched.loaded, &link.server) {
            notes.push(why);
        }
        let (databases, db_notes) = super::blueprint_databases::words(&inner, id, &db_plan);
        notes.extend(db_notes);
        let once_done = read_state(&inner.paths, id)?.once_done;
        let once = once_commands(&fetched.loaded, &link.server)
            .filter(|(hash, _)| once_done.as_deref() != Some(hash))
            .map(|(_, commands)| commands)
            .unwrap_or_default();
        let config = inner.config(id)?;
        Ok(Preview {
            once,
            profiles: fetched.loaded.blueprint.profiles.keys().cloned().collect(),
            trusted: link.trusted,
            runs_here: config.backend == crate::model::BackendKind::Native,
            databases,
            commit: fetched.commit,
            subject: fetched.subject,
            synced: link.synced.map(|s| s.commit),
            changes: plan.changes,
            notes,
            secrets,
            settings,
        })
    }

    /// Sets (or, with an empty value, clears) one of a linked server's secrets.
    pub fn blueprint_set_secret(&self, id: &str, name: &str, value: &str) -> Result<()> {
        self.inner.link(id)?;
        if !bp::format::is_env_name(name) {
            return Err(Error::InvalidState("That isn't a secret's name.".into()));
        }
        let changing = super::lock(&self.inner.blueprint_secrets);
        let mut secrets = read_secrets(&self.inner.paths, id)?;
        if value.is_empty() {
            secrets.0.remove(name);
        } else {
            secrets.0.insert(name.to_string(), value.to_string());
        }
        write_secrets(&self.inner.paths, id, &secrets)?;
        drop(changing);
        // Files filled in with it are made again at the next start.
        self.inner.modify_config(id, |c| {
            if let Some(link) = &mut c.blueprint {
                link.refill();
            }
            Ok(())
        })
    }

    /// Changes how a linked server syncs. Syncing new commits by itself at the next
    /// start is only for a blueprint the user trusts: it skips the preview.
    pub fn blueprint_settings(
        &self,
        id: &str,
        sync_before_start: Option<bool>,
        auto: Option<crate::model::AutoSync>,
        trusted: Option<bool>,
        profile: Option<String>,
    ) -> Result<()> {
        use crate::model::AutoSync;
        self.inner.modify_config(id, |c| {
            let link = c.blueprint.as_mut().ok_or_else(|| {
                Error::InvalidState("This server isn't linked to a blueprint.".into())
            })?;
            // Its values reach the server at the next sync, which says so if the
            // blueprint has no such profile. Empty: the blueprint as written.
            if let Some(profile) = profile {
                let profile = profile.trim().to_string();
                link.profile = (!profile.is_empty()).then_some(profile);
            }
            if let Some(on) = trusted {
                link.trusted = on;
            }
            if let Some(on) = sync_before_start {
                if on && !link.trusted {
                    return Err(Error::InvalidState(ONLY_TRUSTED.into()));
                }
                link.sync_before_start = on;
            }
            if let Some(auto) = auto {
                if auto == AutoSync::NextStart && !link.trusted {
                    return Err(Error::InvalidState(ONLY_TRUSTED.into()));
                }
                link.auto = auto;
            }
            if !link.trusted {
                if link.auto == AutoSync::NextStart {
                    link.auto = AutoSync::Notify;
                }
                link.sync_before_start = false;
                link.dev = false;
            }
            Ok(())
        })
    }

    /// Looks at the server's branch for a new commit now (as the watcher does every few
    /// minutes). Returns the newest commit.
    pub async fn blueprint_check(&self, id: &str) -> Result<String> {
        let link = self.inner.link(id)?;
        if local_folder(&link.repo).is_some() {
            return Err(Error::InvalidState(
                "A blueprint in a folder on this computer has no branch to look at.".into(),
            ));
        }
        let paths = self.inner.paths.clone();
        let (url, r#ref) = (normalize_repo(&link.repo), link.r#ref.clone());
        let latest = blocking(move || Ok(ls_remote(&paths, &url, r#ref.as_deref()))).await?;
        if let Err(e) = &latest
            && e.access
        {
            self.inner.repo_problem(id, Some(e.message.clone()));
        }
        let latest = latest?;
        self.inner.repo_problem(id, None);
        check_latest(&self.inner, id, &latest);
        Ok(latest)
    }

    /// A linked server's syncs, newest first.
    pub fn blueprint_releases(&self, id: &str) -> Result<Vec<Release>> {
        self.inner.link(id)?;
        Ok(read_releases(&self.inner.paths, id))
    }

    /// Pins a linked server to a commit (an earlier release, or another server's), or
    /// with `None` has it follow its branch again. The next sync uses it.
    pub fn blueprint_pin(&self, id: &str, commit: Option<String>) -> Result<()> {
        let link = self.inner.link(id)?;
        if commit.is_some() && local_folder(&link.repo).is_some() {
            return Err(Error::InvalidState(
                "A blueprint in a folder on this computer is used as it is; it can't be pinned."
                    .into(),
            ));
        }
        if let Some(c) = &commit {
            check_commit(c)?;
        }
        self.inner.modify_config(id, |c| {
            if let Some(link) = &mut c.blueprint {
                link.pinned = commit.clone();
                // A sync waiting for the next start was for what it followed before; its
                // files are still filled in again.
                if std::mem::take(&mut link.sync_at_next_start) {
                    link.queued = None;
                    link.refill();
                }
            }
            Ok(())
        })
    }

    /// Pins a linked server to exactly what another one (following the same blueprint)
    /// last synced and started with.
    pub fn blueprint_promote(&self, id: &str, from: &str) -> Result<String> {
        let to = self.inner.link(id)?;
        let source = self.inner.link(from)?;
        if normalize_repo(&to.repo) != normalize_repo(&source.repo) {
            return Err(Error::InvalidState(
                "The two servers follow different blueprints.".into(),
            ));
        }
        let good = read_releases(&self.inner.paths, from)
            .into_iter()
            .find(|r| r.ok)
            .map(|r| r.commit)
            .or(source.synced.map(|s| s.commit))
            .ok_or_else(|| Error::InvalidState("That server hasn't synced yet.".into()))?;
        self.blueprint_pin(id, Some(good.clone()))?;
        Ok(good)
    }

    /// Syncs a linked server. Stopped, it's synced now. Running: with `restart`, it's
    /// stopped, synced, started and watched (and put back as it was if it doesn't
    /// start); without, the sync waits for its next start. `take` names files changed
    /// on the server to replace anyway. `commit` is the one the preview showed: that's
    /// what syncs, whatever the branch has got since (without it, the newest).
    pub fn blueprint_sync(
        &self,
        id: &str,
        commit: Option<String>,
        take: Vec<String>,
        restart: bool,
    ) -> impl std::future::Future<Output = Result<SyncOutcome>> + 'static {
        let inner = self.inner.clone();
        let id = id.to_string();
        self.spawn(async move {
            let link = inner.link(&id)?;
            // A folder is used as it is.
            let commit = commit.filter(|_| local_folder(&link.repo).is_none());
            if let Some(c) = &commit {
                check_commit(c)?;
                if link
                    .pinned
                    .as_ref()
                    .is_some_and(|p| !c.starts_with(p.as_str()) && !p.starts_with(c.as_str()))
                {
                    return Err(Error::InvalidState(
                        "It was pinned to another commit meanwhile. Look at its changes again."
                            .into(),
                    ));
                }
            }
            sync(&inner, &id, commit, take.into_iter().collect(), restart).await
        })
    }
}

async fn sync(
    inner: &Arc<Inner>,
    id: &str,
    commit: Option<String>,
    take: BTreeSet<String>,
    restart: bool,
) -> Result<SyncOutcome> {
    let running = inner.state(id)?.can_stop();
    if running && !restart {
        if let Some(why) = untrusted_here(&inner.config(id)?) {
            return Err(Error::InvalidState(why));
        }
        // What it is now is what was asked for, not what it is when it next starts.
        let commit = match commit {
            None if local_folder(&inner.link(id)?.repo).is_none() => {
                Some(inner.fetch_linked(id, None).await?.commit)
            }
            given => given,
        };
        let queued = QueuedSync {
            commit: commit.clone(),
            take: take.into_iter().collect(),
        };
        inner.modify_config(id, |c| {
            if let Some(link) = &mut c.blueprint {
                link.sync_at_next_start = true;
                link.queued = Some(queued);
            }
            Ok(())
        })?;
        return Ok(SyncOutcome {
            commit: commit.unwrap_or_default(),
            changed: 0,
            checked: false,
            message: "It syncs when it next starts.".into(),
        });
    }
    inner.set_busy(id, Some("Syncing its blueprint…".into()))?;
    let result = sync_claimed(inner, id, commit, take, running).await;
    let _ = inner.set_busy(id, None);
    if let Err(e) = &result {
        inner.say(id, format!("Sync failed: {e}"));
        inner.log(
            id,
            Activity::new(Kind::Install, format!("Blueprint sync failed: {e}"))
                .event("blueprint_sync_failed"),
        );
    }
    result
}

async fn sync_claimed(
    inner: &Arc<Inner>,
    id: &str,
    commit: Option<String>,
    take: BTreeSet<String>,
    running: bool,
) -> Result<SyncOutcome> {
    let make = super::blueprint_databases::make;
    sync_claimed_with(inner, id, commit, take, running, make).await
}

/// [`sync_claimed`], with how a database is made (tests make them without a container
/// engine).
pub(super) async fn sync_claimed_with<F, Fut>(
    inner: &Arc<Inner>,
    id: &str,
    commit: Option<String>,
    take: BTreeSet<String>,
    running: bool,
    make: F,
) -> Result<SyncOutcome>
where
    F: Fn(Arc<Inner>, crate::databases::DbEngine, String) -> Fut,
    Fut: std::future::Future<Output = Result<String>>,
{
    if let Some(why) = untrusted_here(&inner.config(id)?) {
        return Err(Error::InvalidState(why));
    }
    let fetched = inner.fetch_linked(id, commit).await?;
    let server = inner.link(id)?.server;
    let missing: Vec<String> = inner
        .needs(id, &fetched.loaded, &server)
        .iter()
        .filter(|n| !n.set && !n.optional)
        .map(|n| n.name.clone())
        .collect();
    if !missing.is_empty() {
        return Err(Error::InvalidState(format!(
            "Fill in its secrets first: {}.",
            missing.join(", ")
        )));
    }
    // Its databases first, so the files can use them.
    let plugins = super::blueprint_databases::prepare(inner, id, &fetched.loaded, make).await?;
    let (fetched, plan, _) = inner.plan_fetched(id, fetched, take, true).await?;
    let changed = plan
        .changes
        .iter()
        .filter(|c| c.change != apply::ChangeKind::ChangedOnServer)
        .count();
    let pins = plan.resolved.clone();
    let config_before = inner.config(id)?;
    let state_before = read_state(&inner.paths, id)?;
    let check: Vec<String> = fetched
        .loaded
        .blueprint
        .servers
        .get(&server)
        .map(|s| s.check.clone())
        .unwrap_or_default();
    if running {
        send_to_fallback(inner, id, &fetched.loaded).await;
        inner.say(id, "Stopping to sync its blueprint…".into());
        stop_and_wait(inner, id).await?;
    }
    inner.say(
        id,
        format!("Syncing {} ({})…", fetched.commit, fetched.subject),
    );
    // A newer game version first: its plugins are for it.
    let version = match inner.version_step(id, &fetched.loaded, &server) {
        Some(Step::Change(to)) => {
            match blueprint_version::change(inner, id, &to, Installer::Download).await {
                Ok(backup) => Some((to, backup)),
                Err(e) => {
                    if running {
                        let _ = super::update::start_and_wait(inner, id).await;
                    }
                    return Err(e);
                }
            }
        }
        _ => None,
    };
    let backup = version.as_ref().map(|(_, name)| name.as_str());
    let undo = inner
        .paths
        .blueprint(id)
        .join("undo")
        .join(chrono::Local::now().format("%Y%m%d-%H%M%S%3f").to_string());
    // A stopped server's `check` waits for its next start.
    let check_later = (!running && (changed > 0 || version.is_some()) && !check.is_empty())
        .then(|| check.clone());
    if let Err(e) = inner
        .apply_sync(id, &fetched, plan, &undo, check_later)
        .await
    {
        // Half a sync is worse than none: everything goes back as it was.
        inner.say(
            id,
            format!("The sync failed ({e}). Putting it back as it was…"),
        );
        if let Err(back) = inner
            .put_back(id, &undo, &state_before, &config_before, backup)
            .await
        {
            inner.say(id, format!("Couldn't put everything back: {back}"));
        }
        if running {
            let _ = super::update::start_and_wait(inner, id).await;
        }
        return Err(e);
    }
    super::blueprint_databases::connect_plugins(inner, id, &plugins);
    refill_peers(inner, id, &config_before);
    let mut checked = false;
    if running {
        let verdict = match start_and_watch(inner, id, WATCH.min(Duration::from_secs(30))).await {
            Ok(()) => inner.wait_for_check(id, &check).await,
            Err(Fail::Cancelled) => Err("It was stopped.".into()),
            Err(Fail::Broken(why)) => Err(why),
        };
        if let Err(why) = verdict {
            inner.say(id, format!("{why} Putting it back as it was…"));
            let _ = stop_and_wait(inner, id).await;
            inner
                .put_back(id, &undo, &state_before, &config_before, backup)
                .await?;
            let _ = super::update::start_and_wait(inner, id).await;
            let message = format!("{why} The sync was undone and the server runs as before.");
            record_release(
                &inner.paths,
                id,
                Release {
                    commit: fetched.commit.clone(),
                    subject: fetched.subject.clone(),
                    at: chrono::Local::now(),
                    changed,
                    ok: false,
                    message: message.clone(),
                    pins: BTreeMap::new(),
                },
            );
            return Err(Error::InvalidState(message));
        }
        checked = true;
        run_once(inner, id).await;
    }
    let message = if let Some((to, _)) = &version {
        format!("Synced {} and updated it to {to}.", fetched.commit)
    } else if changed == 0 {
        format!("Already up to date with {}.", fetched.commit)
    } else if !running && !check.is_empty() {
        format!(
            "Synced {} ({changed} change{}). Its check runs when it next starts.",
            fetched.commit,
            if changed == 1 { "" } else { "s" }
        )
    } else {
        format!(
            "Synced {} ({changed} change{}).",
            fetched.commit,
            if changed == 1 { "" } else { "s" }
        )
    };
    inner.say(id, message.clone());
    inner.log(
        id,
        Activity::new(Kind::Install, message.clone())
            .event("blueprint_synced")
            .subject(fetched.commit.as_str()),
    );
    record_release(
        &inner.paths,
        id,
        Release {
            commit: fetched.commit.clone(),
            subject: fetched.subject.clone(),
            at: chrono::Local::now(),
            changed,
            ok: true,
            message: message.clone(),
            pins,
        },
    );
    Ok(SyncOutcome {
        commit: fetched.commit,
        changed,
        checked,
        message,
    })
}

/// Whether a server syncs before this start.
pub(crate) fn due(inner: &Inner, id: &str) -> bool {
    inner
        .config(id)
        .ok()
        .and_then(|c| c.blueprint)
        .is_some_and(|l| l.due())
}

/// The sync before a start: what was approved for it, not whatever the branch has by now.
async fn sync_queued(inner: &Arc<Inner>, id: &str) -> Result<SyncOutcome> {
    let link = inner.link(id)?;
    let commit = if local_folder(&link.repo).is_some() {
        None
    } else {
        link.start_commit()?
    };
    let take = link
        .queued
        .filter(|_| link.sync_at_next_start)
        .map(|q| q.take.into_iter().collect())
        .unwrap_or_default();
    sync_claimed(inner, id, commit, take, false).await
}

/// After a sync that changed the server's port: the rest of its network has it in their
/// files (a proxy's list of servers), so those are filled in again at their next start.
fn refill_peers(inner: &Inner, id: &str, before: &crate::ServerConfig) {
    let port = |c: &crate::ServerConfig| ["PORT", "SERVER_PORT"].map(|k| c.values.get(k).cloned());
    if inner.config(id).is_ok_and(|now| port(&now) == port(before)) {
        return;
    }
    for (peer, _) in inner.network(id).into_iter().filter(|(peer, _)| peer != id) {
        let _ = inner.modify_config(&peer, |c| {
            if let Some(link) = &mut c.blueprint {
                link.refill();
            }
            Ok(())
        });
    }
}

/// Syncs, then starts. A failed sync stops the start and says why.
pub(crate) async fn sync_then_start(inner: Arc<Inner>, id: String) {
    let result = async {
        inner.set_busy(&id, Some("Syncing its blueprint…".into()))?;
        inner.say(&id, "Syncing its blueprint before it starts…".into());
        let synced = sync_queued(&inner, &id).await;
        let _ = inner.set_busy(&id, None);
        synced?;
        inner.start(&id)?;
        if once_waiting(&inner, &id) {
            inner.rt.spawn(once_after_start(inner.clone(), id.clone()));
        }
        Ok::<(), Error>(())
    }
    .await;
    if let Err(e) = result {
        inner.say(&id, format!("It didn't start: {e}"));
        inner.log(
            &id,
            Activity::new(
                Kind::Install,
                format!("Blueprint sync before starting failed: {e}"),
            )
            .event("blueprint_sync_failed"),
        );
    }
}

// ---- Save as blueprint -------------------------------------------------------------

/// What "Save as blueprint" wrote.
#[derive(Debug, Clone, Serialize)]
pub struct Saved {
    /// The blueprint file.
    pub file: String,
    /// The server's name in it.
    pub server: String,
    /// Config files kept.
    pub files: Vec<String>,
    /// Plugins found on Modrinth and pinned ("viaversion 5.12.3").
    pub plugins: Vec<String>,
    /// Jars nobody publishes: left out, for the user to add (`path` or `url`).
    pub jars: Vec<String>,
    /// Secrets taken out, by name and where they were.
    pub secrets: Vec<String>,
    /// Config files left out because Raptr couldn't read them to take secrets out
    /// (JSON or XML it couldn't parse).
    pub left_out: Vec<String>,
    /// The server now follows it.
    pub linked: bool,
}

/// `My SMP!` → `my-smp`.
fn slug(name: &str) -> String {
    let mut out: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    while out.contains("--") {
        out = out.replace("--", "-");
    }
    let out: String = out.trim_matches('-').chars().take(40).collect();
    if out.is_empty() { "server".into() } else { out }
}

fn sha512_file(path: &Path) -> Result<String> {
    use std::io::Read as _;
    let mut file = std::fs::File::open(path).map_err(Error::io("open", path))?;
    let mut hasher = sha2::Sha512::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(Error::io("read", path))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

impl Core {
    /// Writes a blueprint of a server into `folder` (new, or empty): what it runs, its
    /// plugins (pinned when Modrinth knows them, otherwise listed for the user to add), its config files
    /// with secrets taken out, and the lock. With `link`, the server then follows it,
    /// with the secrets kept in Raptr.
    pub async fn blueprint_save(
        &self,
        id: &str,
        folder: PathBuf,
        link: bool,
        overlays: bool,
    ) -> Result<Saved> {
        use crate::blueprint::lock::{Lock, LockedServer, Pin};
        use crate::blueprint::save;
        use std::fmt::Write as _;

        let inner = self.inner.clone();
        let folder = PathBuf::from(shellexpand_home(&folder.to_string_lossy()));
        if !folder.is_absolute() {
            return Err(Error::InvalidState(
                "Give the folder's whole path, like ~/Projects/my-server.".into(),
            ));
        }
        let config = inner.config(id)?;
        if inner.state(id)? == ServerState::Installing {
            return Err(Error::InvalidState("Wait until it's installed.".into()));
        }
        if folder.exists()
            && std::fs::read_dir(&folder)
                .map_err(Error::io("read", &folder))?
                .flatten()
                .any(|e| e.file_name() != ".DS_Store" && e.file_name() != ".git")
        {
            return Err(Error::InvalidState(format!(
                "{} isn't empty: pick a new folder (or an empty one).",
                folder.display()
            )));
        }
        std::fs::create_dir_all(&folder).map_err(Error::io("create folder", &folder))?;
        let server_dir = inner.paths.server(id);
        let recipe = inner.recipe(&config.recipe);
        let name = slug(&config.name);

        // What it runs: a library egg by id, or its own egg copied in.
        let library = crate::catalog::library::entries().iter().find(|e| {
            e.native.as_deref() == Some(config.recipe.as_str())
                || config.recipe == format!("lib-{}", e.id.replace('/', "-"))
        });
        let egg_line = match library {
            Some(entry) => format!("egg = {}", save::quote(&entry.id)),
            None => {
                // An imported egg: `<data>/eggs/<id>/`, whose native type is `<id>-native`.
                let egg_id = config
                    .recipe
                    .strip_suffix("-native")
                    .unwrap_or(&config.recipe)
                    .to_string();
                let from = inner.paths.eggs().join(&egg_id);
                if egg_id.contains(['/', '\\']) || !from.join("egg.yaml").is_file() {
                    return Err(Error::InvalidState(
                        "Raptr can't tell which egg this server was made from.".into(),
                    ));
                }
                let to = folder.join("eggs").join(&egg_id);
                crate::storage::files::copy_recursive(&from, &to)?;
                format!(
                    "egg = {{ path = {} }}",
                    save::quote(&format!("eggs/{egg_id}"))
                )
            }
        };
        let (plugin_dir, fit) = crate::blueprint::fit_of(recipe.as_ref(), config.version.clone());
        // Its linked databases: in the blueprint by label, their passwords never.
        let databases = save_databases(&inner, id)?;

        // Configs, with secrets taken out.
        let mut taken: BTreeMap<String, String> = BTreeMap::new();
        let mut secret_notes = Vec::new();
        let mut asks: BTreeMap<String, String> = BTreeMap::new();
        let mut kept = Vec::new();
        let mut unreadable = Vec::new();
        // The defaults to compare with, from a throwaway copy of the same server type.
        let defaults = if overlays {
            if recipe.as_ref().is_some_and(|r| r.eula.is_some()) && !config.eula_accepted {
                return Err(Error::InvalidState(
                    "Accept its EULA first: comparing needs a throwaway copy started once.".into(),
                ));
            }
            inner.say(
                id,
                "Starting a throwaway copy to see what's changed from the defaults…".into(),
            );
            Some(
                fresh_defaults(
                    &inner.paths,
                    &config,
                    server_dir.join(&plugin_dir),
                    &plugin_dir,
                )
                .await?,
            )
        } else {
            None
        };
        let mut merges: Vec<String> = Vec::new();
        let declared: Vec<String> = recipe
            .as_ref()
            .map(|r| r.config_files.iter().map(|f| f.path.clone()).collect())
            .unwrap_or_default();
        // Only eggs with a plugin folder of their own have one to look in.
        let takes_plugins = recipe.as_ref().is_some_and(|r| {
            r.addons.iter().any(|a| {
                matches!(
                    a.kind,
                    crate::catalog::recipe::AddonKind::Plugin
                        | crate::catalog::recipe::AddonKind::Mod
                )
            })
        });
        let plugin_dir = if takes_plugins {
            plugin_dir
        } else {
            String::new()
        };
        for rel in save::pick_files(&server_dir, &plugin_dir, &declared) {
            let Ok(text) = std::fs::read_to_string(server_dir.join(&rel)) else {
                continue;
            };
            // A database's details become `{{db.<label>.…}}`, filled in at each sync.
            let text = databases.template(&rel, text);
            let with_database = text.contains("{{db.");
            let Some((text, found)) = save::scrub(&rel, &text, &mut taken) else {
                // JSON or XML it couldn't read to take secrets out of: not kept.
                unreadable.push(rel);
                continue;
            };
            // Only what changed, when there's a default to compare with (and nothing
            // secret in it: templates are whole files).
            if found.is_empty()
                && !with_database
                && let Some((_, dir)) = &defaults
                && let Some(format) = crate::blueprint::format::Format::of(&rel)
                && let Ok(default) = std::fs::read_to_string(dir.join(&rel))
                && let Some(only) = save::overlay(format, &text, &default)
            {
                if only.is_empty() {
                    continue;
                }
                let dest = folder.join("server/overlays").join(&rel);
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent).map_err(Error::io("create folder", parent))?;
                }
                std::fs::write(&dest, only).map_err(Error::io("write", &dest))?;
                merges.push(rel);
                continue;
            }
            let out = if found.is_empty() && !with_database {
                rel.clone()
            } else {
                format!("{rel}.tmpl")
            };
            for f in &found {
                secret_notes.push(format!("{} ({})", f.name, f.key));
                asks.insert(f.name.clone(), f.key.clone());
            }
            let dest = folder.join("server/files").join(&out);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(Error::io("create folder", parent))?;
            }
            std::fs::write(&dest, text).map_err(Error::io("write", &dest))?;
            kept.push(out);
        }

        // The egg's settings: memory, plain variables, and secret ones.
        let mut variables: BTreeMap<String, String> = BTreeMap::new();
        for (key, value) in &config.values {
            if matches!(key.as_str(), "MEMORY" | "PORT" | "SERVER_PORT") || value.is_empty() {
                continue;
            }
            let var = recipe
                .as_ref()
                .and_then(|r| r.variables.iter().find(|v| v.key == *key));
            if var.is_some_and(|v| v.kind == crate::catalog::recipe::VariableKind::Port) {
                continue;
            }
            if var.is_some_and(|v| v.hidden) || save::secret_key(key) {
                if !taken.contains_key(key) {
                    taken.insert(key.clone(), value.clone());
                    secret_notes.push(format!("{key} (a setting)"));
                    let label = var.map(|v| v.label.clone()).unwrap_or_else(|| key.clone());
                    asks.insert(key.clone(), label);
                }
                continue;
            }
            if var.is_some_and(|v| v.default == *value) {
                continue;
            }
            variables.insert(key.clone(), value.clone());
        }

        // Plugins: pinned when Modrinth knows them, otherwise left out and listed.
        let mut jars: Vec<(String, PathBuf, String)> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(server_dir.join(&plugin_dir))
            && !plugin_dir.is_empty()
        {
            for e in entries.flatten() {
                let file = e.file_name().to_string_lossy().into_owned();
                if e.path().is_file() && file.to_ascii_lowercase().ends_with(".jar") {
                    let hash = sha512_file(&e.path())?;
                    jars.push((file, e.path(), hash));
                }
            }
        }
        jars.sort();
        let hashes: Vec<String> = jars.iter().map(|(_, _, h)| h.clone()).collect();
        let known = crate::minecraft::modrinth::identify(&inner.http, &hashes)
            .await
            .unwrap_or_default();
        let mut plugin_defs = String::new();
        let mut plugin_names = Vec::new();
        let mut pinned = Vec::new();
        let mut left_out = Vec::new();
        let mut locked = LockedServer::default();
        for (file, _, hash) in &jars {
            let mut pname = match known.get(hash) {
                Some((slug_, _)) => slug(slug_),
                None => slug(file.trim_end_matches(".jar")),
            };
            while plugin_names.contains(&pname) {
                pname.push_str("-2");
            }
            match known.get(hash) {
                Some((project, f)) => {
                    let def = crate::blueprint::format::Plugin {
                        modrinth: Some(project.clone()),
                        version: Some(f.version.clone()),
                        ..Default::default()
                    };
                    let _ = writeln!(
                        plugin_defs,
                        "\n[plugins.{pname}]\nmodrinth = {}\nversion = {}",
                        save::quote(project),
                        save::quote(&f.version)
                    );
                    locked.plugins.insert(
                        pname.clone(),
                        Pin {
                            wants: crate::blueprint::lock::wants(&def, &fit),
                            version: Some(f.version.clone()),
                            file: f.filename.clone(),
                            url: f.url.clone(),
                            sha512: Some(hash.clone()),
                            sha256: None,
                            inside: None,
                            private: false,
                        },
                    );
                    pinned.push(format!("{pname} {}", f.version));
                }
                None => {
                    // Nobody publishes it: left out (a jar can be big, and may not be
                    // the user's to share), for them to add as `path` or `url`.
                    left_out.push(file.clone());
                    continue;
                }
            }
            plugin_names.push(pname);
        }

        // The blueprint.
        let mut text = String::new();
        let _ = writeln!(text, "#:schema {}", crate::blueprint::SCHEMA_URL);
        let _ = writeln!(
            text,
            "# A blueprint of {}, made by Raptr. See https://raptr.dev/docs/blueprints/",
            config.name
        );
        let _ = writeln!(text, "format = 1\nname = {}\n", save::quote(&config.name));
        let _ = writeln!(text, "[servers.{name}]\n{egg_line}");
        if !config.version.is_empty() {
            let _ = writeln!(text, "version = {}", save::quote(&config.version));
        }
        if let Some(memory) = config
            .values
            .get("MEMORY")
            .and_then(|m| m.parse::<u64>().ok())
        {
            let _ = writeln!(text, "memory = {memory}");
        }
        if !kept.is_empty() && merges.is_empty() {
            text.push_str("files = { copy = \"server/files\" }\n");
        }
        if !plugin_names.is_empty() {
            let list: Vec<String> = plugin_names.iter().map(|n| save::quote(n)).collect();
            let _ = writeln!(text, "plugins = [{}]", list.join(", "));
        }
        if !taken.is_empty() {
            let list: Vec<String> = taken.keys().map(|n| save::quote(n)).collect();
            let _ = writeln!(text, "secrets = [{}]", list.join(", "));
        }
        if !databases.links.is_empty() {
            let list: Vec<String> = databases
                .links
                .iter()
                .map(|l| save::quote(&l.label))
                .collect();
            let _ = writeln!(text, "databases = [{}]", list.join(", "));
        }
        if !variables.is_empty() {
            text.push_str(&format!("\n[servers.{name}.variables]\n"));
            for (k, v) in &variables {
                let _ = writeln!(text, "{k} = {}", save::quote(v));
            }
        }
        if !merges.is_empty() {
            let _ = writeln!(text, "\n[servers.{name}.files]");
            if !kept.is_empty() {
                text.push_str("copy = \"server/files\"\n");
            }
            text.push_str("merge = [\n");
            for rel in &merges {
                let _ = writeln!(
                    text,
                    "  {{ file = {}, into = {} }},",
                    save::quote(&format!("server/overlays/{rel}")),
                    save::quote(rel)
                );
            }
            text.push_str("]\n");
        }
        text.push_str(&plugin_defs);
        for l in &databases.links {
            let _ = writeln!(text, "\n[databases.{}]", l.label);
            if l.engine != crate::databases::DbEngine::Mariadb {
                let engine = serde_json::to_value(l.engine)
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_default();
                let _ = writeln!(text, "engine = {}", save::quote(&engine));
            }
            if !l.plugins.is_empty() {
                let list: Vec<String> = l.plugins.iter().map(|p| save::quote(p)).collect();
                let _ = writeln!(text, "plugins = [{}]", list.join(", "));
            }
        }
        if !taken.is_empty() {
            text.push_str("\n[secrets]\n");
            for secret in taken.keys() {
                let ask = asks.get(secret).cloned().unwrap_or_else(|| secret.clone());
                let _ = writeln!(text, "{secret} = {{ ask = {} }}", save::quote(&ask));
            }
        }
        let file = folder.join(crate::blueprint::FILE);
        std::fs::write(&file, &text).map_err(Error::io("write", &file))?;
        // Belt and braces: no database password anywhere in it.
        if let Some(found) = databases.leaked(&folder) {
            for written in [
                "server",
                "jars",
                "eggs",
                crate::blueprint::FILE,
                crate::blueprint::LOCK_FILE,
            ] {
                let path = folder.join(written);
                let _ = std::fs::remove_dir_all(&path).or_else(|_| std::fs::remove_file(&path));
            }
            return Err(Error::InvalidState(format!(
                "A database password was still in {found}, so nothing was saved."
            )));
        }
        if !locked.plugins.is_empty() {
            let mut lock = Lock {
                format: 1,
                ..Default::default()
            };
            lock.servers.insert(name.clone(), locked);
            let path = folder.join(crate::blueprint::LOCK_FILE);
            std::fs::write(&path, lock.to_text()).map_err(Error::io("write", &path))?;
        }
        // It has to read back as a working blueprint.
        crate::blueprint::Loaded::read_in(&file, folder.clone())?;
        if let Some((tmp, _)) = defaults {
            let _ = std::fs::remove_dir_all(tmp);
        }
        kept.extend(merges.iter().map(|m| format!("{m} (only what changed)")));

        if link {
            write_secrets(&inner.paths, id, &Secrets(taken.clone()))?;
            let repo = folder.display().to_string();
            inner.modify_config(id, |c| {
                c.blueprint = Some(BlueprintLink {
                    repo: repo.clone(),
                    r#ref: None,
                    path: None,
                    server: name.clone(),
                    sync_before_start: false,
                    sync_at_next_start: false,
                    queued: None,
                    synced: None,
                    pinned: None,
                    auto: Default::default(),
                    latest: None,
                    dev: false,
                    // The user's own folder, just written from their own server.
                    trusted: true,
                    profile: None,
                });
                Ok(())
            })?;
            let _ = std::fs::remove_file(state_path(&inner.paths, id));
        }
        inner.log(
            id,
            Activity::new(
                Kind::Settings,
                format!("Saved as a blueprint in {}", folder.display()),
            )
            .event("blueprint_saved"),
        );
        Ok(Saved {
            file: file.display().to_string(),
            server: name,
            files: kept,
            plugins: pinned,
            jars: left_out,
            secrets: secret_notes,
            left_out: unreadable,
            linked: link,
        })
    }
}

/// A server's linked databases, for Save as blueprint.
struct SavedDatabases {
    links: Vec<SavedLink>,
    /// Files known to hold a password (plugin settings Raptr wrote, blueprint files
    /// filled in with one), with the label of the database they're for.
    files: BTreeMap<String, String>,
}

struct SavedLink {
    label: String,
    engine: crate::databases::DbEngine,
    plugins: Vec<String>,
    /// Its password and connection URL as this server has them.
    password: Option<String>,
    url: Option<String>,
}

fn save_databases(inner: &Inner, id: &str) -> Result<SavedDatabases> {
    let state = inner.dbs.snapshot();
    let mut files = BTreeMap::new();
    let links = state
        .links_of(id)
        .into_iter()
        .filter_map(|l| {
            let engine = state
                .database(&l.database)
                .and_then(|d| state.host(&d.host))?
                .engine;
            let connection = crate::databases::api::connection(inner, &l.database, Some(id)).ok();
            for plugin in &l.plugins {
                for file in crate::databases::plugins::settings_files(plugin) {
                    files.insert(file, l.label.clone());
                }
            }
            Some(SavedLink {
                label: l.label.clone(),
                engine,
                plugins: l.plugins.clone(),
                url: connection.as_ref().map(|c| c.url(engine)),
                password: connection.map(|c| c.password),
            })
        })
        .collect();
    // Files a blueprint filled in with a database's password.
    // Unknown, they could be saved into the blueprint: an error, not none.
    for file in read_state(&inner.paths, id)?.secret_files {
        files.entry(file).or_default();
    }
    Ok(SavedDatabases { links, files })
}

impl SavedDatabases {
    /// A config file's text with the databases' details as templates: a connected
    /// plugin's settings by their keys, and any password or URL wherever it is.
    fn template(&self, rel: &str, mut text: String) -> String {
        if let Some(label) = self.files.get(rel)
            && let Some(link) = self.links.iter().find(|l| l.label == *label)
        {
            for plugin in &link.plugins {
                if let Some(t) =
                    crate::databases::plugins::templated(plugin, link.engine, rel, &text, label)
                {
                    text = t;
                }
            }
        }
        for link in &self.links {
            if let Some(url) = link.url.as_deref().filter(|u| !u.is_empty()) {
                text = text.replace(url, &format!("{{{{db.{}.url}}}}", link.label));
            }
            if let Some(pw) = link.password.as_deref().filter(|p| p.len() >= 8) {
                text = text.replace(pw, &format!("{{{{db.{}.password}}}}", link.label));
            }
        }
        text
    }

    /// The first file in `folder` that still holds a password, if any.
    fn leaked(&self, folder: &Path) -> Option<String> {
        let passwords: Vec<&str> = self
            .links
            .iter()
            .filter_map(|l| l.password.as_deref())
            .filter(|p| p.len() >= 8)
            .collect();
        if passwords.is_empty() {
            return None;
        }
        walkdir::WalkDir::new(folder)
            .into_iter()
            .filter_entry(|e| e.file_name() != ".git")
            .flatten()
            .filter(|e| e.file_type().is_file())
            .find(|e| {
                std::fs::read(e.path()).is_ok_and(|bytes| {
                    let text = String::from_utf8_lossy(&bytes);
                    passwords.iter().any(|p| text.contains(p))
                })
            })
            .map(|e| {
                e.path()
                    .strip_prefix(folder)
                    .unwrap_or(e.path())
                    .display()
                    .to_string()
            })
    }
}

// ---- Looking for new commits ---------------------------------------------------------

/// How often linked servers' branches are looked at.
const WATCH_EVERY: Duration = Duration::from_secs(10 * 60);

/// Looks at each linked server's branch for new commits, every few minutes: notes the
/// newest, and for servers that want it, queues a sync at their next start.
pub(crate) async fn watcher(inner: Arc<Inner>) {
    tokio::time::sleep(Duration::from_secs(90)).await;
    loop {
        let linked: Vec<(String, BlueprintLink)> = inner
            .server_ids()
            .into_iter()
            .filter_map(|id| inner.config(&id).ok())
            .filter_map(|c| c.blueprint.map(|l| (c.id, l)))
            .filter(|(_, l)| {
                l.auto != crate::model::AutoSync::Off
                    && l.pinned.is_none()
                    && local_folder(&l.repo).is_none()
            })
            .collect();
        for (id, link) in linked {
            let paths = inner.paths.clone();
            let (url, r#ref) = (normalize_repo(&link.repo), link.r#ref.clone());
            let Ok(looked) =
                tokio::task::spawn_blocking(move || ls_remote(&paths, &url, r#ref.as_deref()))
                    .await
            else {
                continue;
            };
            let latest = match looked {
                Ok(latest) => latest,
                Err(e) => {
                    // A sign-in that stopped working is said; no internet passes by itself.
                    if e.access {
                        inner.repo_problem(&id, Some(e.message));
                    }
                    continue;
                }
            };
            inner.repo_problem(&id, None);
            check_latest(&inner, &id, &latest);
        }
        tokio::time::sleep(WATCH_EVERY).await;
    }
}

/// Notes a branch's newest commit for a server, and queues a sync when it wants one.
pub(crate) fn check_latest(inner: &Inner, id: &str, latest: &str) {
    let Ok(config) = inner.config(id) else {
        return;
    };
    let Some(link) = config.blueprint else {
        return;
    };
    if link.latest.as_deref() == Some(latest) {
        return;
    }
    let synced = link.synced.as_ref().map(|s| s.commit.as_str());
    let new = synced != Some(latest);
    let _ = inner.modify_config(id, |c| {
        if let Some(l) = &mut c.blueprint {
            l.latest = Some(latest.to_string());
            // Only a trusted blueprint syncs without the preview.
            if new && l.auto == crate::model::AutoSync::NextStart && l.trusted {
                l.sync_at_next_start = true;
                l.queued = None;
            }
        }
        Ok(())
    });
    if new {
        inner.log(
            id,
            Activity::new(
                Kind::Install,
                format!(
                    "Its blueprint has a new commit ({})",
                    &latest[..latest.len().min(7)]
                ),
            )
            .event("blueprint_new_commit"),
        );
        inner.emit(crate::Event::ServersChanged);
    }
}

/// A fresh copy of a server's type and version, started once so it writes its default
/// config files, in a temporary data folder (borrowing this one's Java). Returns the
/// temporary folder (to remove) and the copy's server folder.
async fn fresh_defaults(
    paths: &crate::storage::paths::Paths,
    config: &crate::ServerConfig,
    plugins_from: PathBuf,
    plugin_dir: &str,
) -> Result<(PathBuf, PathBuf)> {
    let tmp = paths
        .temp()
        .join(format!("defaults-{}-{}", std::process::id(), generated()));
    std::fs::create_dir_all(&tmp).map_err(Error::io("create folder", &tmp))?;
    #[cfg(unix)]
    {
        let _ = std::os::unix::fs::symlink(paths.root().join("runtimes"), tmp.join("runtimes"));
    }
    // An imported egg comes along.
    let egg_id = config
        .recipe
        .strip_suffix("-native")
        .unwrap_or(&config.recipe)
        .to_string();
    let egg = paths.eggs().join(&egg_id);
    if egg.join("egg.yaml").is_file() {
        crate::storage::files::copy_recursive(&egg, &tmp.join("eggs").join(&egg_id))?;
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    let (root, config, plugin_dir) = (tmp.clone(), config.clone(), plugin_dir.to_string());
    // Its own engine, on its own thread (not inside this one's runtime).
    std::thread::spawn(move || {
        let _ = tx.send(boot_once(&root, &config, &plugins_from, &plugin_dir));
    });
    let result = rx
        .await
        .map_err(|_| Error::Other("the throwaway copy stopped unexpectedly".into()))?;
    match result {
        Ok(folder) => Ok((tmp, folder)),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tmp);
            Err(Error::InvalidState(format!(
                "The throwaway copy didn't start: {e}"
            )))
        }
    }
}

fn boot_once(
    root: &Path,
    config: &crate::ServerConfig,
    plugins_from: &Path,
    plugin_dir: &str,
) -> Result<PathBuf> {
    let core = Core::new(crate::storage::paths::Paths::at(root.to_path_buf()))?;
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .map_err(|e| Error::Other(e.to_string()))?;
    let mut values = BTreeMap::new();
    values.insert("PORT".to_string(), port.to_string());
    if let Some(m) = config.values.get("MEMORY") {
        values.insert("MEMORY".to_string(), m.clone());
    }
    let id = core.create(crate::NewServer {
        name: "defaults".into(),
        recipe: config.recipe.clone(),
        version: config.version.clone(),
        values,
        eula_accepted: config.eula_accepted,
        backend: Some(config.backend),
        modpack: None,
        loader_version: config.loader_version.clone(),
        trust_native: false,
    })?;
    let wait = |want: &[ServerState], minutes: u64| -> Result<()> {
        let began = Instant::now();
        loop {
            let state = core.server(&id).map(|s| s.state);
            match state {
                Some(s) if want.contains(&s) => return Ok(()),
                Some(ServerState::InstallFailed) => {
                    return Err(Error::InvalidState("it didn't install".into()));
                }
                Some(ServerState::Crashed) => return Err(Error::InvalidState("it crashed".into())),
                _ => {}
            }
            if began.elapsed() > Duration::from_secs(minutes * 60) {
                return Err(Error::InvalidState("it took too long".into()));
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    };
    wait(&[ServerState::Offline], 15)?;
    // The same plugins, so they write their own defaults too.
    if let Ok(entries) = std::fs::read_dir(plugins_from) {
        let to = core.paths().server(&id).join(plugin_dir);
        let _ = std::fs::create_dir_all(&to);
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            if e.path().is_file() && name.ends_with(".jar") {
                let _ = std::fs::copy(e.path(), to.join(e.file_name()));
            }
        }
    }
    core.start(&id)?;
    wait(&[ServerState::Running], 10)?;
    // Plugins finish writing their files just after "Done".
    std::thread::sleep(Duration::from_secs(5));
    core.stop(&id)?;
    wait(&[ServerState::Offline, ServerState::Crashed], 3)?;
    Ok(core.paths().server(&id))
}

// ---- Networks ----------------------------------------------------------------------

/// Before a network's server restarts: its players go to the fallback server, through
/// the proxy (Velocity's `send <server> <fallback>`), when both run here.
async fn send_to_fallback(inner: &Arc<Inner>, id: &str, loaded: &Loaded) {
    let Some(network) = &loaded.blueprint.network else {
        return;
    };
    let (Some(proxy), Some(fallback)) = (&network.proxy, &network.fallback) else {
        return;
    };
    let Ok(me) = inner.link(id) else {
        return;
    };
    if me.server == *proxy || me.server == *fallback {
        return;
    }
    let peers = inner.network(id);
    let running = |name: &str| {
        peers
            .iter()
            .find(|(_, n)| n == name)
            .map(|(peer, _)| peer.clone())
            .filter(|peer| inner.state(peer).is_ok_and(|s| s == ServerState::Running))
    };
    let (Some(proxy_id), Some(_)) = (running(proxy), running(fallback)) else {
        return;
    };
    if inner
        .send_command(&proxy_id, &format!("send {} {fallback}", me.server))
        .is_ok()
    {
        inner.say(
            id,
            format!("Sent its players to {fallback} while it restarts."),
        );
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

/// A network-wide action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkAction {
    Start,
    Stop,
    Restart,
    Sync,
}

/// Waits until a server is in one of `states` (or has failed).
async fn wait_state(
    inner: &Inner,
    id: &str,
    states: &[ServerState],
    limit: Duration,
) -> Result<()> {
    let began = Instant::now();
    loop {
        let state = inner.state(id)?;
        if states.contains(&state) {
            return Ok(());
        }
        if matches!(state, ServerState::Crashed | ServerState::InstallFailed) {
            return Err(Error::InvalidState(format!(
                "{id} {}",
                state.label().to_lowercase()
            )));
        }
        if began.elapsed() > limit {
            return Err(Error::InvalidState(format!("{id} took too long")));
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

impl Core {
    /// The servers here following the same blueprint as this one, in start order:
    /// `(id, its name in the blueprint)`.
    pub async fn blueprint_network(&self, id: &str) -> Result<Vec<(String, String)>> {
        Ok(self.network_and_blueprint(id).await?.0)
    }

    /// [`Core::blueprint_network`], and the blueprint when it could be fetched.
    async fn network_and_blueprint(
        &self,
        id: &str,
    ) -> Result<(Vec<(String, String)>, Option<Loaded>)> {
        let inner = self.inner.clone();
        let link = inner.link(id)?;
        let paths = inner.paths.clone();
        let loaded = blocking(move || fetch(&paths, &link))
            .await
            .ok()
            .map(|f| f.loaded);
        let order = loaded
            .as_ref()
            .map(|l| l.blueprint.start_order())
            .unwrap_or_default();
        let mut peers = inner.network(id);
        peers.sort_by_key(|(_, name)| order.iter().position(|n| n == name).unwrap_or(usize::MAX));
        Ok((peers, loaded))
    }

    /// Starts, stops, restarts or syncs a whole network, one server at a time in
    /// `after` order (stopping in reverse), each waiting for the one before to start
    /// and pass its `check`. A restarting server's players go to the fallback first.
    pub fn blueprint_network_power(
        &self,
        id: &str,
        action: NetworkAction,
    ) -> impl std::future::Future<Output = Result<String>> + 'static {
        let core = self.clone();
        let id = id.to_string();
        self.spawn(async move {
            let (mut peers, loaded) = core.network_and_blueprint(&id).await?;
            if action == NetworkAction::Stop {
                peers.reverse();
            }
            let inner = core.inner.clone();
            let check_of = |name: &str| -> Vec<String> {
                loaded
                    .as_ref()
                    .and_then(|l| l.blueprint.servers.get(name))
                    .map(|s| s.check.clone())
                    .unwrap_or_default()
            };
            let started = |peer: String, name: String| {
                let inner = inner.clone();
                let check = check_of(&name);
                async move {
                    wait_state(&inner, &peer, &[ServerState::Running], START_TIMEOUT)
                        .await
                        .map_err(|e| Error::InvalidState(format!("{name} didn't start: {e}")))?;
                    inner
                        .wait_for_check(&peer, &check)
                        .await
                        .map_err(|why| Error::InvalidState(format!("{name}: {why}")))
                }
            };
            let mut done = 0;
            for (peer, name) in &peers {
                let state = inner.state(peer)?;
                match action {
                    NetworkAction::Start => {
                        if state.can_stop() {
                            continue;
                        }
                        core.start(peer)?;
                        started(peer.clone(), name.clone()).await?;
                    }
                    NetworkAction::Stop => {
                        if !state.can_stop() {
                            continue;
                        }
                        stop_and_wait(&inner, peer).await?;
                    }
                    NetworkAction::Restart => {
                        if state.can_stop() {
                            if let Some(l) = &loaded {
                                send_to_fallback(&inner, peer, l).await;
                            }
                            stop_and_wait(&inner, peer).await?;
                        }
                        core.start(peer)?;
                        started(peer.clone(), name.clone()).await?;
                    }
                    NetworkAction::Sync => {
                        let restart = state.can_stop();
                        sync(&inner, peer, None, BTreeSet::new(), restart)
                            .await
                            .map_err(|e| Error::InvalidState(format!("{name}: {e}")))?;
                    }
                }
                done += 1;
            }
            Ok(match action {
                NetworkAction::Start => format!("Started {done} server(s)."),
                NetworkAction::Stop => format!("Stopped {done} server(s)."),
                NetworkAction::Restart => format!("Restarted {done} server(s)."),
                NetworkAction::Sync => format!("Synced {done} server(s)."),
            })
        })
    }

    /// Makes the blueprint's servers here (all, or the ones named), each linked to it,
    /// grouped under its name, with free ports, and synced once installed. Returns their
    /// ids. A blueprint the user doesn't trust runs its servers in containers; with no
    /// container engine here, it needs `trusted` (the user's "I trust this blueprint").
    #[allow(clippy::too_many_arguments)]
    pub async fn blueprint_create(
        &self,
        repo: &str,
        r#ref: Option<String>,
        path: Option<String>,
        only: Vec<String>,
        accept_eula: bool,
        trusted: bool,
        profile: Option<String>,
    ) -> Result<Vec<String>> {
        use crate::model::BackendKind;
        check_address(repo)?;
        let inner = self.inner.clone();
        let link = BlueprintLink {
            repo: normalize_repo(repo),
            r#ref,
            path,
            server: String::new(),
            sync_before_start: false,
            sync_at_next_start: false,
            queued: None,
            synced: None,
            pinned: None,
            auto: Default::default(),
            latest: None,
            dev: false,
            trusted,
            profile: profile.filter(|p| !p.trim().is_empty()),
        };
        let paths = inner.paths.clone();
        let probe = link.clone();
        let fetched = blocking(move || fetch(&paths, &probe)).await?;
        let b = &fetched.loaded.blueprint;
        let names: Vec<String> = b
            .start_order()
            .into_iter()
            .filter(|n| only.is_empty() || only.contains(n))
            .collect();
        if let Some(missing) = only.iter().find(|n| !b.servers.contains_key(*n)) {
            return Err(Error::InvalidState(format!(
                "The blueprint has no server {missing:?}."
            )));
        }
        let containers = trusted
            || crate::runtime::docker::docker_status().await
                == crate::runtime::docker::DockerStatus::Running;
        if !containers {
            return Err(Error::InvalidState(
                "No container engine is running here, so this blueprint's servers would run on this computer, where its jars and plugins run as you. Tick \"I trust this blueprint\" if it's yours or you trust whoever made it, or start a container engine.".into(),
            ));
        }
        // Everything is checked before anything is made.
        let mut planned = Vec::new();
        for name in &names {
            let s = &b.servers[name];
            // Untrusted: in a container. Trusted: as the egg prefers.
            let wanted = (!trusted).then_some(BackendKind::Docker);
            let recipe = match &s.egg {
                bp::EggRef::Library(egg) => {
                    self.egg_recipe(egg, wanted).map_err(|e| match (wanted, e) {
                        (Some(_), Error::InvalidState(why)) => Error::InvalidState(format!(
                            "{name}: {why} Tick \"I trust this blueprint\" to run it on this computer."
                        )),
                        (_, e) => e,
                    })?
                }
                bp::EggRef::Repo { path } => {
                    let path = apply::inside_repo(&fetched.loaded.root, path)?;
                    let (recipe, _) = self.import_egg_contained(&path)?;
                    let egg = recipe.id.trim_end_matches("-native").to_string();
                    self.egg_recipe(&egg, wanted).map_err(|_| {
                        Error::InvalidState(format!(
                            "{name}'s egg runs only on this computer, not in a container. Tick \"I trust this blueprint\" to run it here."
                        ))
                    })?
                }
            };
            if recipe.eula.is_some() && !accept_eula {
                return Err(Error::InvalidState(format!(
                    "{name} has a EULA to accept first (Minecraft's: https://aka.ms/MinecraftEULA)."
                )));
            }
            planned.push((name, s, recipe, wanted));
        }
        let title = b.name.clone().unwrap_or_else(|| "Blueprint".into());
        let mut taken_ports: Vec<u16> = Vec::new();
        let mut ids = Vec::new();
        for (name, s, recipe, wanted) in planned {
            let port = pick_port(s.port, &taken_ports);
            taken_ports.push(port);
            let mut values = BTreeMap::new();
            values.insert("PORT".to_string(), port.to_string());
            if let Some(m) = s.memory {
                values.insert("MEMORY".to_string(), m.to_string());
            }
            // In a container, the version is one of the egg's own settings.
            if let (Some(version), Some(key)) =
                (&s.version, blueprint_version::version_setting(&recipe))
            {
                values.insert(key.to_string(), version.clone());
            }
            let id = self.create(crate::NewServer {
                name: format!("{title} {name}"),
                recipe: recipe.id.clone(),
                version: s.version.clone().unwrap_or_default(),
                values,
                eula_accepted: accept_eula,
                backend: wanted,
                modpack: None,
                loader_version: None,
                trust_native: false,
            })?;
            let mut linked = link.clone();
            linked.server = name.clone();
            linked.sync_at_next_start = true;
            // The one just shown, even if it's first synced much later.
            linked.queued = local_folder(repo).is_none().then(|| QueuedSync {
                commit: Some(fetched.commit.clone()),
                take: Vec::new(),
            });
            let group = title.clone();
            inner.modify_config(&id, |c| {
                c.blueprint = Some(linked.clone());
                c.group = Some(group.clone());
                Ok(())
            })?;
            // Synced as soon as it's installed (or at its first start, if it needs
            // secrets filled in first). What it brings was shown before it was made.
            let (inner2, id2) = (inner.clone(), id.clone());
            inner.rt.spawn(async move {
                if wait_state(
                    &inner2,
                    &id2,
                    &[ServerState::Offline],
                    Duration::from_secs(30 * 60),
                )
                .await
                .is_ok()
                {
                    let _ = sync_queued(&inner2, &id2).await;
                }
            });
            ids.push(id);
        }
        inner.emit(crate::Event::ServersChanged);
        Ok(ids)
    }

    /// Turns dev mode on or off for a server linked to a folder on this computer.
    pub fn blueprint_dev(&self, id: &str, on: bool) -> Result<()> {
        let link = self.inner.link(id)?;
        if on && local_folder(&link.repo).is_none() {
            return Err(Error::InvalidState(
                "Dev mode is for a blueprint in a folder on this computer (your checkout).".into(),
            ));
        }
        if on && !link.trusted {
            return Err(Error::InvalidState(
                "Dev mode syncs your changes without the preview, so trust the blueprint first."
                    .into(),
            ));
        }
        self.inner.modify_config(id, |c| {
            if let Some(l) = &mut c.blueprint {
                l.dev = on;
            }
            Ok(())
        })
    }
}

/// The port a new server gets: the one it asks for when it's free, else a free one.
fn pick_port(wanted: Option<u16>, taken: &[u16]) -> u16 {
    let free = |p: u16| !taken.contains(&p) && std::net::TcpListener::bind(("0.0.0.0", p)).is_ok();
    if let Some(p) = wanted.filter(|p| free(*p)) {
        return p;
    }
    (25565..26000).find(|p| free(*p)).unwrap_or_else(|| {
        std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .map(|a| a.port())
            .unwrap_or(25565)
    })
}

// ---- Dev mode ------------------------------------------------------------------------

/// What dev mode watches for a server: its plugins' `dev` builds and the blueprint's
/// files, with when each last changed.
fn dev_fingerprint(loaded: &Loaded, server: &str) -> Vec<(PathBuf, Option<std::time::SystemTime>)> {
    let mut paths: Vec<PathBuf> = vec![loaded.file.clone()];
    if let Some(s) = loaded.blueprint.servers.get(server) {
        for p in &s.plugins {
            if let Some(dev) = loaded.blueprint.plugins.get(p).and_then(|p| p.dev.as_ref()) {
                paths.push(loaded.root.join(dev));
            }
        }
        let mut files: Vec<&bp::format::Files> = s
            .layers
            .iter()
            .filter_map(|l| loaded.blueprint.layers.get(l))
            .collect();
        if let Some(f) = &s.files {
            files.push(f);
        }
        for f in files {
            for e in f.copy.list().into_iter().chain(f.seed.list()) {
                let src = loaded.root.join(&e.file);
                if src.is_dir() {
                    for item in walkdir::WalkDir::new(&src)
                        .max_depth(6)
                        .into_iter()
                        .flatten()
                    {
                        if item.file_type().is_file() {
                            paths.push(item.path().to_path_buf());
                        }
                    }
                } else {
                    paths.push(src);
                }
            }
            for m in &f.merge {
                paths.push(loaded.root.join(&m.file));
            }
        }
    }
    paths
        .into_iter()
        .map(|p| {
            let t = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
            (p, t)
        })
        .collect()
}

/// Dev mode: every few seconds, a dev server's watched files are compared with before;
/// a change (once it has settled) syncs it, restarting it when it runs.
pub(crate) async fn dev_watcher(inner: Arc<Inner>) {
    let mut seen: BTreeMap<String, Vec<(PathBuf, Option<std::time::SystemTime>)>> = BTreeMap::new();
    let mut pending: BTreeMap<String, Instant> = BTreeMap::new();
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let dev: Vec<(String, BlueprintLink)> = inner
            .server_ids()
            .into_iter()
            .filter_map(|id| inner.config(&id).ok())
            .filter_map(|c| c.blueprint.map(|l| (c.id, l)))
            .filter(|(_, l)| l.dev && l.trusted && local_folder(&l.repo).is_some())
            .collect();
        seen.retain(|id, _| dev.iter().any(|(d, _)| d == id));
        for (id, link) in dev {
            let paths = inner.paths.clone();
            let probe = link.clone();
            let Ok(Ok(fetched)) = tokio::task::spawn_blocking(move || fetch(&paths, &probe)).await
            else {
                continue;
            };
            let now = dev_fingerprint(&fetched.loaded, &link.server);
            match seen.get(&id) {
                None => {
                    seen.insert(id, now);
                }
                Some(before) if *before != now => {
                    seen.insert(id.clone(), now);
                    pending.insert(id, Instant::now());
                }
                _ => {
                    // Settled for a moment since the last change: sync.
                    if pending
                        .get(&id)
                        .is_some_and(|t| t.elapsed() >= Duration::from_secs(2))
                        && inner.check_not_busy(&id).is_ok()
                    {
                        pending.remove(&id);
                        let running = inner.state(&id).is_ok_and(|s| s.can_stop());
                        inner.say(&id, "Dev mode: your build changed, syncing…".into());
                        let _ = sync(&inner, &id, None, BTreeSet::new(), running).await;
                    }
                }
            }
        }
    }
}

// ---- `once` commands -----------------------------------------------------------------

/// Types a linked server's waiting `once` commands into its console (it has to be
/// running), and remembers they ran.
pub(crate) async fn run_once(inner: &Arc<Inner>, id: &str) {
    let mut state = match read_state(&inner.paths, id) {
        Ok(state) => state,
        Err(e) => {
            inner.say(
                id,
                format!("Its blueprint's one-time commands can't run: {e}"),
            );
            return;
        }
    };
    let Some((hash, commands)) = state.once_pending.take() else {
        return;
    };
    if inner.state(id).ok() != Some(ServerState::Running) {
        return;
    }
    inner.say(
        id,
        format!(
            "Running its blueprint's one-time commands ({})…",
            commands.len()
        ),
    );
    for command in &commands {
        if let Err(e) = inner.send_command(id, command) {
            inner.say(id, format!("A one-time command didn't go through: {e}"));
            return;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    state.once_done = Some(hash);
    let _ = write_state(&inner.paths, id, &state);
    inner.log(
        id,
        Activity::new(
            Kind::Settings,
            format!("Ran its blueprint's {} one-time command(s)", commands.len()),
        )
        .event("blueprint_once"),
    );
}

/// Whether a server has `once` commands, or a check from a sync while it was stopped,
/// waiting for it to run.
pub(crate) fn once_waiting(inner: &Inner, id: &str) -> bool {
    read_state(&inner.paths, id)
        .is_ok_and(|state| state.once_pending.is_some() || state.check_pending.is_some())
}

/// After a start: once the server runs, the check of a sync done while it was stopped
/// (a failed one is said, logged and marks the release failed), then its waiting
/// `once` commands.
pub(crate) async fn once_after_start(inner: Arc<Inner>, id: String) {
    if wait_state(&inner, &id, &[ServerState::Running], START_TIMEOUT)
        .await
        .is_err()
    {
        return;
    }
    let mut state = match read_state(&inner.paths, &id) {
        Ok(state) => state,
        Err(e) => {
            inner.say(
                &id,
                format!("Its blueprint's sync state can't be read: {e}"),
            );
            return;
        }
    };
    if let Some((commit, lines)) = state.check_pending.take() {
        let _ = write_state(&inner.paths, &id, &state);
        if let Err(why) = inner.wait_for_check(&id, &lines).await {
            let message = format!(
                "Its blueprint's check didn't pass after syncing {}: {why} If it's broken, roll back from its blueprint's History.",
                &commit[..commit.len().min(12)]
            );
            inner.say(&id, message.clone());
            inner.log(
                &id,
                Activity::new(Kind::Install, message.clone()).event("blueprint_check_failed"),
            );
            mark_failed(&inner.paths, &id, &commit, &message);
            return;
        }
        inner.say(&id, "Its blueprint's check passed.".into());
    }
    run_once(&inner, &id).await;
}

/// Marks the newest release of `commit` as failed (its check didn't pass later).
fn mark_failed(paths: &crate::storage::paths::Paths, id: &str, commit: &str, message: &str) {
    let mut all = read_releases(paths, id);
    if let Some(r) = all.iter_mut().find(|r| r.commit == commit) {
        r.ok = false;
        r.message = message.to_string();
        if let Ok(text) = serde_json::to_string_pretty(&all) {
            let _ = crate::storage::store::write_atomic(&releases_path(paths, id), text.as_bytes());
        }
    }
}

/// A blueprint's `variables` entry: one of the egg's variables, on one line.
fn check_variable(
    recipe: Option<&crate::catalog::recipe::Recipe>,
    key: &str,
    value: &str,
) -> Result<()> {
    if value.contains(['\n', '\r', '\0']) {
        return Err(Error::InvalidState(format!(
            "The blueprint's {key} has more than one line."
        )));
    }
    // The memory is Raptr's own (the container's limit), whether or not the egg has it.
    if let Some(recipe) = recipe
        && key != "MEMORY"
        && !recipe.variables.iter().any(|v| v.key == key)
    {
        return Err(Error::InvalidState(format!(
            "The blueprint sets {key}, which isn't one of {}'s settings.",
            recipe.name
        )));
    }
    Ok(())
}

#[cfg(test)]
mod variable_tests {
    #[test]
    fn blueprint_variables_must_be_the_eggs_on_one_line() {
        let recipe = crate::catalog::library::recipe("minecraft/paper").unwrap();
        let key = recipe.variables[0].key.clone();
        assert!(super::check_variable(Some(&recipe), &key, "x").is_ok());
        assert!(super::check_variable(Some(&recipe), "MEMORY", "4096").is_ok());
        assert!(super::check_variable(Some(&recipe), &key, "a\nb").is_err());
        assert!(super::check_variable(Some(&recipe), "LD_PRELOAD", "/x.so").is_err());
    }
}

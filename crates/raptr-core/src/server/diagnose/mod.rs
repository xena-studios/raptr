//! The crash explainer: when a server crashes or fails to install, read what it left
//! behind (its recent console, `logs/latest.log`, the newest crash report) and say
//! what happened in plain words, with a fix where there is one.
//!
//! - The core keeps each server's last [`TAIL_LINES`] console lines from the moment it
//!   starts or installs ([`Inner::note_event`]).
//! - On a crash or a failed install, [`Inner::diagnose`] reads the files off the
//!   runtime's threads, runs the rules (`rules.rs`) once, and sends
//!   [`crate::Event::Diagnosis`]; [`crate::ServerInfo::diagnosis`] keeps it until the
//!   next start.
//! - [`crate::Core::apply_fix`] applies a [`Fix`].

mod rules;
#[cfg(test)]
mod tests;

use std::collections::{HashSet, VecDeque};
use std::future::Future;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use schemars::JsonSchema;
use serde::Serialize;

use crate::catalog::recipe::{AddonKind, RuntimeKind, VariableKind};
use crate::storage::activity::Kind;
use crate::{Error, Event, Result, ServerState};

use super::{Core, Inner, lock};

pub use rules::analyse;

/// Console lines kept per server for the explainer.
const TAIL_LINES: usize = 500;
/// Longer lines are cut before they're kept.
const MAX_KEPT_LINE: usize = 2000;
/// The most read from a log or crash report.
const MAX_FILE_BYTES: u64 = 256 * 1024;
/// Logs and crash reports older than this are from an earlier run.
const FRESH: Duration = Duration::from_secs(15 * 60);
/// Log lines handed to an AI assistant with "Ask AI".
const PROMPT_LINES: usize = 40;

/// What went wrong, in words a person can act on.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Diagnosis {
    /// Short: "It ran out of memory".
    pub title: String,
    /// One or two plain sentences: what happened and what to do.
    pub explanation: String,
    /// What Raptr can do about it with one press.
    pub fix: Option<Fix>,
    /// The log lines that gave it away.
    pub details: Vec<String>,
    /// The end of the console, for "Ask AI".
    #[serde(skip)]
    pub log_tail: Vec<String>,
}

/// A fix Raptr can apply ([`Core::apply_fix`]).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Fix {
    /// Set `MEMORY` to `mb` (`more_mb` more than now).
    RaiseMemory {
        mb: u32,
        more_mb: u32,
    },
    UseJava {
        major: u32,
    },
    /// Install a Modrinth project (`project` is its slug, or its id once resolved).
    InstallAddon {
        #[serde(rename = "addon_kind")]
        kind: AddonKind,
        project: String,
        name: String,
    },
    DisableAddon {
        #[serde(rename = "addon_kind")]
        kind: AddonKind,
        file: String,
    },
    /// Move the server off `port` to a free one.
    PickFreePort {
        port: u16,
    },
    AcceptEula,
    RestoreBackup {
        name: String,
    },
}

impl Fix {
    /// The button's words.
    pub fn label(&self) -> String {
        match self {
            Fix::RaiseMemory { mb, more_mb } if more_mb % 1024 == 0 => {
                format!("Give it {} GB more", more_mb / 1024)
            }
            Fix::RaiseMemory { mb, .. } => format!("Use {} GB", f64::from(*mb) / 1024.0),
            Fix::UseJava { major } => format!("Use Java {major}"),
            Fix::InstallAddon { name, .. } => format!("Install {name}"),
            Fix::DisableAddon { file, .. } => format!("Turn off {file}"),
            Fix::PickFreePort { .. } => "Use a free port".into(),
            Fix::AcceptEula => "Accept the EULA".into(),
            Fix::RestoreBackup { .. } => "Restore the latest backup".into(),
        }
    }
}

impl Diagnosis {
    fn with_details(mut self, details: Vec<String>) -> Self {
        self.details = details;
        self
    }

    /// What "Ask AI" starts the assistant with: the diagnosis and the end of the log.
    pub fn ai_prompt(&self, server_name: &str) -> String {
        let mut out = format!(
            "My server \"{server_name}\" (managed by Raptr; this is its folder, see AGENTS.md) \
             stopped with a problem. Raptr's diagnosis: {}. {}",
            self.title, self.explanation
        );
        if let Some(fix) = &self.fix {
            out.push_str(&format!(" Raptr suggests: {}.", fix.label()));
        }
        out.push_str(
            "\n\nFind the cause and help me fix it. Ask before changing files, and stop the \
             server (raptr MCP tools) before editing its world.\n\nThe last log lines:\n",
        );
        let lines = if self.log_tail.is_empty() {
            &self.details
        } else {
            &self.log_tail
        };
        for line in lines {
            out.push_str(line);
            out.push('\n');
        }
        out
    }
}

/// Everything the rules look at.
#[derive(Debug, Default, Clone)]
pub struct Evidence {
    /// The console since the server started (or began installing), oldest first.
    pub lines: Vec<String>,
    /// The end of `logs/latest.log` and the newest crash report, if fresh.
    pub files: Vec<String>,
    /// The reason the core gave ("The server stopped unexpectedly (exit code 1).").
    pub error: Option<String>,
    pub exit_code: Option<i64>,
    /// An install failed, rather than a run.
    pub install: bool,
    /// The server's `MEMORY`, in MB.
    pub memory_mb: Option<u32>,
    /// This computer's memory, in MB.
    pub machine_mb: Option<u32>,
    pub port: Option<u16>,
    /// The server has a EULA to accept.
    pub eula: bool,
    /// It runs on Java (so its Java version can be set).
    pub java: bool,
    /// The add-on kinds it takes.
    pub kinds: Vec<AddonKind>,
    /// Its add-on files (enabled ones).
    pub addons: Vec<(AddonKind, String)>,
    /// The newest backup's name.
    pub latest_backup: Option<String>,
}

impl Evidence {
    /// Every line to look at, oldest first; the core's reason and the exit code last.
    fn all_lines(&self) -> Vec<std::borrow::Cow<'_, str>> {
        self.files
            .iter()
            .chain(&self.lines)
            .chain(&self.error)
            .map(|l| l.as_str().into())
            .chain(self.exit_code.map(|c| format!("exit code {c}").into()))
            .collect()
    }

    /// The add-on file that's probably the mod or plugin `id`.
    fn addon_file(&self, kind: AddonKind, id: &str) -> Option<String> {
        let norm = |s: &str| {
            s.chars()
                .filter(char::is_ascii_alphanumeric)
                .collect::<String>()
                .to_lowercase()
        };
        let id = norm(id);
        if id.is_empty() {
            return None;
        }
        let files = || self.addons.iter().filter(|(k, _)| *k == kind);
        files()
            .find(|(_, f)| norm(f).starts_with(&id))
            .or_else(|| files().find(|(_, f)| norm(f).contains(&id)))
            .map(|(_, f)| f.clone())
    }
}

/// One server's recent console, and which run it belongs to.
#[derive(Default)]
pub(crate) struct Recent {
    lines: VecDeque<String>,
    /// Bumped at each start and install, so a slow diagnosis of an earlier run is dropped.
    epoch: u64,
}

impl Inner {
    /// Keeps console lines for the explainer; forgets a deleted server's. Called for
    /// every event, so it's quick.
    pub(crate) fn note_event(&self, event: &Event) {
        match event {
            Event::Console { id, line } => {
                let mut all = lock(&self.recent);
                if !all.contains_key(id) {
                    all.insert(id.clone(), Recent::default());
                }
                let Some(recent) = all.get_mut(id) else {
                    return;
                };
                if recent.lines.len() == TAIL_LINES {
                    recent.lines.pop_front();
                }
                let mut text = line.text.clone();
                if text.len() > MAX_KEPT_LINE {
                    let mut cut = MAX_KEPT_LINE;
                    while !text.is_char_boundary(cut) {
                        cut -= 1;
                    }
                    text.truncate(cut);
                }
                recent.lines.push_back(text);
            }
            Event::ServerDeleted { id } => {
                lock(&self.recent).remove(id);
            }
            _ => {}
        }
    }

    /// Whether this run's console has a line containing `needle`.
    pub(crate) fn console_has(&self, id: &str, needle: &str) -> bool {
        lock(&self.recent)
            .get(id)
            .is_some_and(|r| r.lines.iter().any(|l| l.contains(needle)))
    }

    /// A new run or install: forget the last one's console and diagnosis.
    pub(crate) fn clear_diagnosis(&self, id: &str) {
        {
            let mut recent = lock(&self.recent);
            let recent = recent.entry(id.to_string()).or_default();
            recent.lines.clear();
            recent.epoch += 1;
        }
        let had = lock(&self.servers)
            .get_mut(id)
            .and_then(|e| e.diagnosis.take())
            .is_some();
        if had {
            self.emit(Event::Diagnosis {
                id: id.into(),
                diagnosis: None,
            });
        }
    }

    /// Works out why the server crashed or its install failed, in the background, and
    /// sends [`Event::Diagnosis`]. Call once, right after the state changed.
    pub(crate) fn diagnose(self: &Arc<Self>, id: &str, exit_code: Option<i64>) {
        let Ok(config) = self.config(id) else {
            return;
        };
        let (state, error) = match lock(&self.servers).get(id) {
            Some(e) => (e.state, e.last_error.clone()),
            None => return,
        };
        if !matches!(state, ServerState::Crashed | ServerState::InstallFailed) {
            return;
        }
        let (lines, epoch) = match lock(&self.recent).get(id) {
            Some(r) => (r.lines.iter().cloned().collect::<Vec<_>>(), r.epoch),
            None => (Vec::new(), 0),
        };
        let inner = self.clone();
        let id = id.to_string();
        self.rt.spawn(async move {
            let ev = {
                let (inner, id) = (inner.clone(), id.clone());
                tokio::task::spawn_blocking(move || {
                    let mut ev = gather(&inner, &id, &config, state == ServerState::InstallFailed);
                    ev.lines = lines;
                    ev.error = error;
                    ev.exit_code = exit_code;
                    ev
                })
                .await
            };
            let Ok(ev) = ev else {
                return;
            };
            let mut diagnosis = analyse(&ev);
            diagnosis.log_tail = ev.lines[ev.lines.len().saturating_sub(PROMPT_LINES)..].to_vec();
            resolve_addon(&inner.http, &mut diagnosis).await;
            // A new run started meanwhile: this is old news.
            let current = lock(&inner.recent).get(&id).map_or(0, |r| r.epoch);
            if current != epoch {
                return;
            }
            let diagnosis = Arc::new(diagnosis);
            match lock(&inner.servers).get_mut(&id) {
                Some(entry) => entry.diagnosis = Some(diagnosis.clone()),
                None => return,
            }
            // The crash's activity entry gets what it was.
            let event = if state == ServerState::Crashed {
                "crash"
            } else {
                "install_failed"
            };
            let detail = format!(
                "{}. {}",
                diagnosis.title.trim_end_matches('.'),
                diagnosis.explanation
            );
            crate::storage::activity::add_detail(&inner.paths, &id, event, detail.trim());
            inner.emit(Event::Activity { id: id.clone() });
            inner.emit(Event::Diagnosis {
                id,
                diagnosis: Some(diagnosis),
            });
        });
    }
}

/// Reads what the rules need from the server's folder and settings. Blocking.
fn gather(inner: &Inner, id: &str, config: &crate::ServerConfig, install: bool) -> Evidence {
    let folder = inner.paths.server(id);
    let recipe = inner.recipe(&config.recipe);
    let mut files = Vec::new();
    if !install {
        if let Some(text) =
            fresh(&folder.join("logs").join("latest.log")).and_then(|p| read_bounded(&p, true))
        {
            let lines: Vec<&str> = text.lines().collect();
            files.extend(
                lines[lines.len().saturating_sub(TAIL_LINES)..]
                    .iter()
                    .map(|l| l.to_string()),
            );
        }
        if let Some(text) = newest_crash_report(&folder).and_then(|p| read_bounded(&p, false)) {
            files.extend(text.lines().map(str::to_string));
        }
    }
    let mut kinds = Vec::new();
    let mut addons = Vec::new();
    for a in recipe.iter().flat_map(|r| &r.addons) {
        kinds.push(a.kind);
        if a.kind == AddonKind::Datapack {
            continue;
        }
        let dir = crate::minecraft::modrinth::folder(a, &folder);
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".jar") {
                addons.push((a.kind, name));
            }
        }
    }
    let machine_mb = {
        let mut system = sysinfo::System::new();
        system.refresh_memory();
        u32::try_from(system.total_memory() / (1024 * 1024)).ok()
    };
    Evidence {
        files,
        install,
        memory_mb: config.values.get("MEMORY").and_then(|m| m.parse().ok()),
        machine_mb: machine_mb.filter(|m| *m > 0),
        port: recipe.as_ref().and_then(|r| r.main_port(&config.values)),
        eula: recipe.as_ref().is_some_and(|r| r.eula.is_some()),
        java: recipe
            .as_ref()
            .is_some_and(|r| r.runtime == RuntimeKind::Java)
            && config.installed.is_some(),
        kinds,
        addons,
        latest_backup: crate::storage::backup::list(&inner.paths, id)
            .into_iter()
            .next()
            .map(|b| b.name),
        ..Evidence::default()
    }
}

/// `path` if it exists and changed in the last [`FRESH`].
fn fresh(path: &Path) -> Option<PathBuf> {
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
    let age = SystemTime::now()
        .duration_since(modified)
        .unwrap_or_default();
    (age <= FRESH).then(|| path.to_path_buf())
}

/// The newest fresh `crash-reports/*.txt`.
fn newest_crash_report(folder: &Path) -> Option<PathBuf> {
    std::fs::read_dir(folder.join("crash-reports"))
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".txt"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max_by_key(|(modified, _)| *modified)
        .and_then(|(_, path)| fresh(&path))
}

/// At most [`MAX_FILE_BYTES`] of a text file: its end (`tail`) or its start.
fn read_bounded(path: &Path, tail: bool) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if tail && len > MAX_FILE_BYTES {
        file.seek(SeekFrom::Start(len - MAX_FILE_BYTES)).ok()?;
    }
    let mut buf = Vec::new();
    file.take(MAX_FILE_BYTES).read_to_end(&mut buf).ok()?;
    let mut text = String::from_utf8_lossy(&buf).into_owned();
    // Started mid-line: drop the partial first line.
    if tail
        && len > MAX_FILE_BYTES
        && let Some(i) = text.find('\n')
    {
        text.drain(..=i);
    }
    Some(text)
}

/// Turns an add-on's name from the log into its Modrinth project, or drops the fix
/// (and says so) when Modrinth doesn't have it.
async fn resolve_addon(http: &reqwest::Client, diagnosis: &mut Diagnosis) {
    let Some(Fix::InstallAddon { project, name, .. }) = &mut diagnosis.fix else {
        return;
    };
    #[derive(serde::Deserialize)]
    struct Project {
        id: String,
    }
    let found = async {
        http.get(format!("https://api.modrinth.com/v2/project/{project}"))
            .timeout(Duration::from_secs(10))
            .send()
            .await?
            .error_for_status()?
            .json::<Project>()
            .await
    };
    match found.await {
        Ok(p) => *project = p.id,
        Err(_) => {
            let name = name.clone();
            diagnosis.fix = None;
            diagnosis.explanation.push_str(&format!(
                " Raptr couldn't find {name} on Modrinth: get it from the mod or plugin's page."
            ));
        }
    }
}

impl Core {
    /// Applies a diagnosis's fix. Returns a sentence saying what was done; start the
    /// server afterwards.
    pub fn apply_fix(&self, id: &str, fix: &Fix) -> impl Future<Output = Result<String>> + 'static {
        let core = self.clone();
        let (id, fix) = (id.to_string(), fix.clone());
        self.spawn(async move {
            match fix {
                Fix::RaiseMemory { mb, .. } => {
                    set_value(&core, &id, "MEMORY", &mb.to_string())?;
                    Ok(format!("It now has {} MB of memory.", mb))
                }
                Fix::UseJava { major } => {
                    core.set_java_version(&id, major)?;
                    Ok(format!("It now uses Java {major}."))
                }
                Fix::InstallAddon {
                    kind,
                    project,
                    name,
                } => {
                    core.install_addon(&id, kind, &project, None).await?;
                    Ok(format!("Installed {name}."))
                }
                Fix::DisableAddon { kind, file } => {
                    core.set_addon_enabled(&id, kind, &file, false)?;
                    Ok(format!("Turned off {file}."))
                }
                Fix::PickFreePort { port } => {
                    let new = pick_free_port(&core, &id, port)?;
                    Ok(format!("It now uses port {new}."))
                }
                Fix::AcceptEula => {
                    core.inner.modify_config(&id, |config| {
                        config.eula_accepted = true;
                        Ok(())
                    })?;
                    core.inner.log(
                        &id,
                        crate::storage::activity::Event::new(Kind::Settings, "Accepted the EULA")
                            .event("eula"),
                    );
                    Ok("The EULA is accepted.".into())
                }
                Fix::RestoreBackup { name } => {
                    // The world's files only: a linked database (maybe shared, maybe
                    // fine) isn't rolled back by a fix for the world.
                    core.restore_backup_from(&id, &name, None, Some(Vec::new()))
                        .await?;
                    Ok(format!("Restored the backup {name}."))
                }
            }
        })
    }
}

/// Sets one of a stopped server's variables.
fn set_value(core: &Core, id: &str, key: &str, value: &str) -> Result<()> {
    let config = core.inner.config(id)?;
    let mut values = config.values.clone();
    values.insert(key.to_string(), value.to_string());
    core.update_settings(id, &config.name, &values)
}

/// Moves the server's port variable that holds `port` to the next free port.
fn pick_free_port(core: &Core, id: &str, port: u16) -> Result<u16> {
    let config = core.inner.config(id)?;
    let recipe = core
        .inner
        .recipe(&config.recipe)
        .ok_or_else(|| Error::InvalidState("This server's recipe isn't installed.".into()))?;
    let variable = recipe
        .variables
        .iter()
        .filter(|v| v.kind == VariableKind::Port)
        .find(|v| {
            config
                .values
                .get(&v.key)
                .unwrap_or(&v.default)
                .parse::<u16>()
                == Ok(port)
        })
        .or_else(|| {
            recipe
                .variables
                .iter()
                .find(|v| v.kind == VariableKind::Port)
        })
        .ok_or_else(|| Error::InvalidState("This server has no port to change.".into()))?;
    let taken: HashSet<u16> = core
        .servers()
        .iter()
        .filter(|s| s.config.id != id)
        .filter_map(|s| Some(core.inner.recipe(&s.config.recipe)?.ports(&s.config.values)))
        .flatten()
        .map(|(p, _)| p)
        .collect();
    let mine: HashSet<u16> = recipe
        .ports(&config.values)
        .into_iter()
        .map(|(p, _)| p)
        .collect();
    let free = (port.saturating_add(1)..=port.saturating_add(200))
        .find(|p| {
            !taken.contains(p)
                && !mine.contains(p)
                && std::net::TcpListener::bind(("0.0.0.0", *p)).is_ok()
                && std::net::UdpSocket::bind(("0.0.0.0", *p)).is_ok()
        })
        .ok_or_else(|| Error::Other(format!("No free port was found after {port}.")))?;
    set_value(core, id, &variable.key, &free.to_string())?;
    Ok(free)
}

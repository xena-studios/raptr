use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// A server's saved settings: `raptr.toml` in its folder.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ServerConfig {
    /// Folder name and stable id, derived from the name when the server is created.
    #[serde(skip)]
    pub id: String,
    pub name: String,
    /// The recipe this server was made from, by id.
    pub recipe: String,
    /// The game version, as the recipe's provider names it ("1.21.11", "26.3").
    #[serde(default)]
    pub version: String,
    /// The recipe's variables, by key.
    #[serde(default)]
    pub values: BTreeMap<String, String>,
    /// The user read and accepted the recipe's EULA.
    #[serde(default)]
    pub eula_accepted: bool,
    /// What the last successful install found. Missing until the install finishes.
    #[serde(default)]
    pub installed: Option<Installed>,
    /// Start the server again when it crashes.
    #[serde(default)]
    pub auto_restart: bool,
    /// Ask the router (UPnP) to forward the server's ports while it runs.
    #[serde(default)]
    pub upnp: bool,
    /// How the server runs.
    #[serde(default)]
    pub backend: BackendKind,
    /// Start it when Raptr opens.
    #[serde(default)]
    pub autostart: bool,
    /// Old: a daily restart time ("04:00"). Read only to become a schedule on load.
    #[serde(default, skip_serializing)]
    pub restart_at: Option<String>,
    /// The sidebar group it's filed under, if any.
    #[serde(default)]
    pub group: Option<String>,
    /// Multi-step schedules.
    #[serde(default)]
    pub schedules: Vec<crate::schedules::Schedule>,
    /// Made from a Modrinth modpack.
    #[serde(default)]
    pub modpack: Option<crate::minecraft::modpack::ModpackRef>,
    /// A loader version to pin (Fabric loader, Forge/NeoForge build), e.g. from a modpack.
    #[serde(default)]
    pub loader_version: Option<String>,
    #[serde(default)]
    pub backups: BackupSettings,
    /// Stop it after this many minutes with nobody on. Only for servers whose player
    /// count Raptr can read (Minecraft Java, Steam games); `None` is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_when_empty_minutes: Option<u32>,
    /// The person's own domain players join with ("play.example.com").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    /// Set while an install or safe update changes the server's files, so one cut
    /// short by a crash or quit shows as failed instead of Offline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_pending: Option<PendingInstall>,
    /// The blueprint it follows, when it's linked to one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blueprint: Option<BlueprintLink>,
    /// Java's heap and extra flags, when they're set (a blueprint sets them).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub java: Option<JavaTuning>,
    /// It came from a file (an exported server) and runs on this computer: the user
    /// says yes once before its first start, since that runs its programs as them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ask_before_start: bool,
    /// Protected (a production server): kill, delete, restore and version changes only
    /// for owners and admins, and power actions through Raptr Cloud need a reason.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub protected: bool,
    /// What a newer Raptr saved that this one doesn't know, kept as it is.
    #[serde(flatten)]
    pub extra: toml::Table,
}

/// Java's heap and extra flags for a server.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct JavaTuning {
    /// The heap in MiB; otherwise the server's memory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heap_mb: Option<u64>,
    /// Extra JVM flags, after the ones the server type recommends.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<String>,
}

/// Where a linked server's blueprint is and how it syncs. Its secrets aren't here:
/// they're in Raptr's data folder, where the server can't read them.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BlueprintLink {
    /// A Git address (`https://github.com/owner/repo`, `git@…`) or a folder on this
    /// computer.
    pub repo: String,
    /// The branch, tag or commit; empty: the repo's default branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#ref: Option<String>,
    /// Where the blueprint is in the repo, when it isn't found by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Which of the blueprint's servers this is.
    pub server: String,
    /// Sync before every start.
    #[serde(default)]
    pub sync_before_start: bool,
    /// Sync at the next start (a sync asked for while it ran).
    #[serde(default)]
    pub sync_at_next_start: bool,
    /// What that sync brings. Without it, a trusted blueprint's newest commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queued: Option<QueuedSync>,
    /// The last sync.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synced: Option<Synced>,
    /// Pinned to this commit (a release); otherwise it follows `ref`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<String>,
    /// What happens when its branch gets new commits.
    #[serde(default)]
    pub auto: AutoSync,
    /// The newest commit on its branch, when it was last looked at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest: Option<String>,
    /// Dev mode (a folder on this computer only): plugins come from your own builds
    /// (`dev` paths), and a change syncs by itself.
    #[serde(default)]
    pub dev: bool,
    /// The user trusts this blueprint (theirs, or from someone they trust): its plugins
    /// may run on this computer rather than in a container, and it may sync new commits
    /// by itself. Off by default.
    #[serde(default)]
    pub trusted: bool,
    /// The blueprint's profile this server uses (`local`), for what differs on this
    /// machine: memory, heap, JVM flags, variables, port. None: the blueprint as written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
}

/// A sync waiting for the server's next start: just what was asked for, whatever its
/// branch gets meanwhile.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct QueuedSync {
    /// The commit that was approved (none for a folder, which is used as it is).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// Files changed on the server to replace anyway.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub take: Vec<String>,
}

impl BlueprintLink {
    /// Whether it syncs before the next start. Before every one is for a blueprint the
    /// user trusts: it brings new commits without showing them.
    pub fn due(&self) -> bool {
        self.sync_at_next_start || (self.sync_before_start && self.trusted)
    }

    /// Has its files filled in again at the next start (a secret or a database's port
    /// changed), from the commit it has: never a newer one nobody has looked at.
    pub fn refill(&mut self) {
        if let (false, Some(synced)) = (self.sync_at_next_start, &self.synced) {
            self.queued = Some(QueuedSync {
                commit: Some(synced.commit.clone()),
                take: Vec::new(),
            });
            self.sync_at_next_start = true;
        }
    }

    /// The commit a sync at the next start uses; `Ok(None)` is what the link follows (its
    /// pin or its branch), only ever for a trusted blueprint. `Err`: nothing was approved.
    pub fn start_commit(&self) -> crate::Result<Option<String>> {
        if self.trusted && self.sync_before_start {
            return Ok(None);
        }
        let approved = self
            .queued
            .as_ref()
            .and_then(|q| q.commit.clone())
            .filter(|_| self.sync_at_next_start);
        match approved {
            Some(commit) => Ok(Some(commit)),
            None if self.trusted => Ok(None),
            None => match self
                .synced
                .as_ref()
                .map(|s| &s.commit)
                .or(self.pinned.as_ref())
            {
                Some(commit) => Ok(Some(commit.clone())),
                None => Err(crate::Error::InvalidState(
"Nobody has looked at its blueprint's changes yet, and it isn't trusted. Check for changes (Settings → Blueprint) and sync it first.".into(),
)),
            },
        }
    }
}

/// What a linked server does about new commits on its branch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoSync {
    /// Nothing: syncs only when asked.
    Off,
    /// Say there are changes.
    #[default]
    Notify,
    /// Sync at its next start.
    NextStart,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Synced {
    pub commit: String,
    /// The commit's first line.
    #[serde(default)]
    pub subject: String,
    pub at: chrono::DateTime<chrono::Local>,
}

/// An install or safe update that started and hasn't finished.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PendingInstall {
    /// The version or build it was installing.
    pub to: String,
    /// A safe update, which made a backup first.
    #[serde(default)]
    pub update: bool,
}

impl PendingInstall {
    /// What to tell the user after a restart finds it unfinished.
    pub fn message(&self) -> String {
        if self.update {
            format!(
                "The update to {} didn't finish. Reinstall it, or restore the backup \
                 \"Before update to {}\" from the Backups tab.",
                self.to, self.to
            )
        } else {
            "The install didn't finish. Reinstall it.".to_string()
        }
    }
}

/// How a server runs: as a normal process, or in a Docker container.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum BackendKind {
    #[default]
    Native,
    Docker,
}

impl BackendKind {
    pub fn label(self) -> &'static str {
        match self {
            BackendKind::Native => "On this computer",
            BackendKind::Docker => "In Docker",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackupSettings {
    /// Old: automatic backups every N hours. Read only to become a schedule on load.
    #[serde(default, skip_serializing)]
    pub every_hours: Option<u32>,
    /// Which automatic backups this computer keeps; the rest are deleted. Manual backups
    /// are never deleted automatically. Older versions saved a number (keep the newest
    /// N), which reads as `last = N`.
    #[serde(
        default = "default_keep",
        deserialize_with = "crate::storage::backup::retention::deserialize_keep"
    )]
    pub keep: crate::protocol::Retention,
    /// Destinations (by id) every new backup is copied to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub copy_to: Vec<String>,
    /// Which automatic backups each destination keeps, by destination id (the
    /// destination default when one isn't listed).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub copy_keep: BTreeMap<String, crate::protocol::Retention>,
    /// Backups hold dumps of the server's linked databases (on unless turned off).
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub include_databases: bool,
}

fn yes() -> bool {
    true
}

fn is_yes(b: &bool) -> bool {
    *b
}

fn default_keep() -> crate::protocol::Retention {
    crate::storage::backup::retention::LOCAL_DEFAULT
}

impl Default for BackupSettings {
    fn default() -> Self {
        Self {
            every_hours: None,
            keep: default_keep(),
            copy_to: Vec::new(),
            copy_keep: BTreeMap::new(),
            include_databases: true,
        }
    }
}

impl BackupSettings {
    /// What a destination keeps of this server's automatic backups.
    pub fn keep_at(&self, destination: &str) -> crate::protocol::Retention {
        self.copy_keep
            .get(destination)
            .copied()
            .unwrap_or(crate::storage::backup::retention::DESTINATION_DEFAULT)
    }
}

/// How hard a running server is working.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stats {
    /// Share of the whole computer's CPU, 0 to 100.
    pub cpu_percent: f32,
    pub memory_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Installed {
    /// "build 130", "loader 0.20.1".
    #[serde(default)]
    pub build: Option<String>,
    #[serde(default)]
    pub java_major: Option<u32>,
    /// JVM flags the provider recommends (Paper's are Aikar's flags).
    #[serde(default)]
    pub jvm_flags: Vec<String>,
    /// Forge/NeoForge: the folder (relative to the server) holding `unix_args.txt` and
    /// `win_args.txt`, which the server starts from.
    #[serde(default)]
    pub args_dir: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ServerState {
    Installing,
    InstallFailed,
    Offline,
    Starting,
    Running,
    Stopping,
    Crashed,
}

impl ServerState {
    /// The words in the status chip: `[ RUNNING ]`.
    pub fn label(self) -> &'static str {
        match self {
            ServerState::Installing => "INSTALLING",
            ServerState::InstallFailed => "INSTALL FAILED",
            ServerState::Offline => "STOPPED",
            ServerState::Starting => "STARTING",
            ServerState::Running => "RUNNING",
            ServerState::Stopping => "STOPPING",
            ServerState::Crashed => "CRASHED",
        }
    }

    pub fn tone(self) -> Tone {
        match self {
            ServerState::Running => Tone::Ok,
            ServerState::Installing | ServerState::Starting | ServerState::Stopping => Tone::Warn,
            ServerState::InstallFailed | ServerState::Crashed => Tone::Danger,
            ServerState::Offline => Tone::Neutral,
        }
    }

    pub fn can_start(self) -> bool {
        matches!(self, ServerState::Offline | ServerState::Crashed)
    }

    pub fn can_stop(self) -> bool {
        matches!(self, ServerState::Starting | ServerState::Running)
    }

    /// Kill is offered while a process exists, including while it's stopping.
    pub fn can_kill(self) -> bool {
        matches!(
            self,
            ServerState::Starting | ServerState::Running | ServerState::Stopping
        )
    }

    pub fn accepts_commands(self) -> bool {
        matches!(self, ServerState::Starting | ServerState::Running)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Ok,
    Warn,
    Danger,
    Neutral,
}

/// What the UI shows for one server.
#[derive(Debug, Clone)]
pub struct ServerInfo {
    pub config: ServerConfig,
    pub state: ServerState,
    /// Why the last install or start failed, in words a person can act on.
    pub last_error: Option<String>,
    /// A long job in progress ("Backing up…"); the server can't start meanwhile.
    pub busy: Option<String>,
    pub stats: Option<Stats>,
    /// Who's on, for Minecraft Java servers that answer the status ping.
    pub players: Option<Players>,
    /// The server failed because it needs a newer Java: this major version.
    pub java_hint: Option<u32>,
    /// Why it last crashed or failed to install, in plain words, until the next start.
    pub diagnosis: Option<std::sync::Arc<crate::server::diagnose::Diagnosis>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Players {
    pub online: u32,
    pub max: u32,
    pub names: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineSource {
    Stdout,
    Stderr,
    /// Raptr talking: "Downloading Java 21…", "Server stopped".
    Raptr,
}

#[derive(Debug, Clone)]
pub struct ConsoleLine {
    pub source: LineSource,
    pub text: String,
}

#[derive(Debug, Clone)]
pub enum Event {
    /// A server was added, removed, or its settings changed. Re-read [`crate::Core::servers`].
    ServersChanged,
    /// A server was deleted. Forget anything kept for it (its console, panels), so a new
    /// server that gets the same id starts clean. `ServersChanged` follows.
    ServerDeleted {
        id: String,
    },
    StateChanged {
        id: String,
        state: ServerState,
        error: Option<String>,
    },
    Console {
        id: String,
        line: ConsoleLine,
    },
    /// Sent every couple of seconds while a server runs, and `None` once it stops.
    Stats {
        id: String,
        stats: Option<Stats>,
    },
    BusyChanged {
        id: String,
        busy: Option<String>,
    },
    /// A backup was made, restored or deleted. Re-read [`crate::Core::backups`].
    BackupsChanged {
        id: String,
    },
    /// A database host, database or link changed (or a host's state). Re-read
    /// [`crate::Core::db_hosts`] and [`crate::Core::databases`].
    DatabasesChanged,
    /// A database host's state changed. `DatabasesChanged` follows.
    DbHostState {
        id: String,
        state: crate::databases::HostState,
        error: Option<String>,
    },
    /// A watched, running database host's numbers, every few seconds
    /// ([`crate::databases::metrics`]).
    DbHostStats {
        id: String,
        metrics: std::sync::Arc<crate::databases::metrics::HostMetrics>,
    },
    /// A database import, export or host backup moved on or ended.
    DatabaseJob(crate::protocol::DatabaseJob),
    /// A database host alert, or (`ok`) its recovery.
    DbAlert {
        id: String,
        kind: crate::protocol::DbAlertKind,
        text: String,
        ok: bool,
    },
    /// Sent every ~10 seconds for running Minecraft servers; `None` when it stops.
    Players {
        id: String,
        players: Option<Players>,
    },
    /// The console showed the server needs a newer Java.
    JavaHint {
        id: String,
        major: Option<u32>,
    },
    /// What the crash explainer made of a crash or failed install; `None` once the
    /// server starts or installs again.
    Diagnosis {
        id: String,
        diagnosis: Option<std::sync::Arc<crate::server::diagnose::Diagnosis>>,
    },
    /// Something was added to the server's activity log.
    Activity {
        id: String,
    },
}

/// What a new server needs.
#[derive(Debug, Clone)]
pub struct NewServer {
    pub name: String,
    pub recipe: String,
    pub version: String,
    /// Values for the recipe's variables; missing ones get their defaults.
    pub values: BTreeMap<String, String>,
    pub eula_accepted: bool,
    /// `None` picks the recipe's first (preferred) backend.
    pub backend: Option<BackendKind>,
    /// Make it from a Modrinth modpack (with its pinned loader version).
    pub modpack: Option<crate::minecraft::modpack::ModpackRef>,
    pub loader_version: Option<String>,
    /// The user saw and agreed to what an imported egg's `native:` block runs on this
    /// computer (see [`crate::Core::native_egg_warning`]).
    pub trust_native: bool,
}

#[cfg(test)]
mod blueprint_link_tests {
    use super::*;

    fn link(trusted: bool) -> BlueprintLink {
        let text = format!("repo = \"a/b\"\nserver = \"game\"\ntrusted = {trusted}\n");
        let mut link: BlueprintLink = toml::from_str(&text).unwrap();
        link.synced = Some(Synced {
            commit: "aaaaaaa".into(),
            subject: String::new(),
            at: chrono::Local::now(),
        });
        link
    }

    #[test]
    fn an_untrusted_link_never_starts_on_a_commit_nobody_looked_at() {
        let mut l = link(false);
        // Saved by an older Raptr: queued, or before every start, with no commit.
        l.sync_before_start = true;
        assert!(!l.due());
        l.sync_at_next_start = true;
        assert!(l.due());
        assert_eq!(l.start_commit().unwrap(), Some("aaaaaaa".into()));
        l.queued = Some(QueuedSync {
            commit: Some("bbbbbbb".into()),
            take: Vec::new(),
        });
        assert_eq!(l.start_commit().unwrap(), Some("bbbbbbb".into()));
        l.queued = None;
        l.synced = None;
        assert!(l.start_commit().is_err());
    }

    #[test]
    fn a_refill_keeps_the_commit_and_never_replaces_a_waiting_sync() {
        for trusted in [false, true] {
            let mut l = link(trusted);
            l.refill();
            assert_eq!(l.start_commit().unwrap(), Some("aaaaaaa".into()));
        }
        // New commits by themselves (trusted, `next_start`): the newest, still.
        let mut l = link(true);
        l.sync_at_next_start = true;
        l.refill();
        assert_eq!(l.start_commit().unwrap(), None);
        // Not synced yet: nothing to fill in.
        let mut l = link(true);
        l.synced = None;
        l.refill();
        assert!(!l.due());
    }
}

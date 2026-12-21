//! The parameters and results of every method. Field docs are what AI tools read, so
//! they say what to pass in plain words.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::catalog::recipe::AddonKind;
pub use crate::catalog::recipe::Feature;
use crate::server::diagnose::Fix;

// Shared ---------------------------------------------------------------------------

/// No parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoParams {}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ServerId {
    /// The server's id, from list_servers.
    pub id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StartServer {
    /// The server's id, from list_servers.
    pub id: String,
    /// Needed once for a server that came from a file and runs on this computer (the
    /// start fails asking for it): its programs run as the user. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
    /// Why (at most 200 characters), for the activity log. A protected server needs one
    /// through Raptr Cloud.
    #[serde(default)]
    pub reason: Option<String>,
}

/// Stop, restart or kill a server.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PowerParams {
    /// The server's id, from list_servers.
    pub id: String,
    /// Why (at most 200 characters), for the activity log. A protected server needs one
    /// through Raptr Cloud.
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShareServer {
    /// The server's id, from list_servers.
    pub id: String,
    /// Must be true when an AI tool calls this. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Confirmed {
    /// The server's id, from list_servers.
    pub id: String,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

/// A server's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Installing,
    InstallFailed,
    /// Installed and not running.
    Stopped,
    Starting,
    Running,
    Stopping,
    Crashed,
}

impl From<crate::ServerState> for State {
    fn from(state: crate::ServerState) -> Self {
        use crate::ServerState as S;
        match state {
            S::Installing => State::Installing,
            S::InstallFailed => State::InstallFailed,
            S::Offline => State::Stopped,
            S::Starting => State::Starting,
            S::Running => State::Running,
            S::Stopping => State::Stopping,
            S::Crashed => State::Crashed,
        }
    }
}

/// Where a server runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Runtime {
    /// On this computer, as a normal program.
    Native,
    /// In a container (Docker, Podman, …).
    #[serde(alias = "docker")]
    Container,
}

impl From<Runtime> for crate::BackendKind {
    fn from(runtime: Runtime) -> Self {
        match runtime {
            Runtime::Native => crate::BackendKind::Native,
            Runtime::Container => crate::BackendKind::Docker,
        }
    }
}

impl From<crate::BackendKind> for Runtime {
    fn from(backend: crate::BackendKind) -> Self {
        match backend {
            crate::BackendKind::Native => Runtime::Native,
            crate::BackendKind::Docker => Runtime::Container,
        }
    }
}

/// Settings by key; numbers and true/false are taken as text.
fn text_values<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<String, String>, D::Error> {
    let raw: Option<BTreeMap<String, Value>> = Option::deserialize(d)?;
    raw.unwrap_or_default()
        .into_iter()
        .map(|(key, value)| {
            let text = match value {
                Value::String(s) => s,
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => {
                    return Err(serde::de::Error::custom(format!(
                        "value {key:?} must be text"
                    )));
                }
            };
            Ok((key, text))
        })
        .collect()
}

// Hello ----------------------------------------------------------------------------

#[derive(Debug, Serialize, JsonSchema)]
pub struct Hello {
    /// Always `raptr`.
    pub app: String,
    /// Raptr's version.
    pub version: String,
    /// The protocol's version ([`crate::protocol::VERSION`]).
    pub protocol: u32,
    /// The desktop app answers (it has a window); `raptr serve` doesn't.
    pub window: bool,
    /// The app that started this engine for itself (`raptr serve --guest marble`), when
    /// one did. A guest engine hands its servers over (`handoff`) when the Raptr app opens.
    pub guest: Option<String>,
    pub pid: u32,
    pub data_dir: String,
    pub methods: Vec<String>,
    /// The computer this engine runs on.
    pub machine: super::MachineInfo,
    /// Its id in Raptr Cloud when it's linked (so an app that also reaches it over SSH
    /// can tell they're the same engine).
    pub link_machine_id: Option<String>,
    /// Who this connection is and what it may do, so apps hide what it can't.
    pub caller: CallerInfo,
}

/// Who a connection is, in `hello`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CallerInfo {
    pub kind: CallerKind,
    pub perms: CallerPerms,
    /// The team role from the link token (owner, admin, operator, viewer, guest…), for
    /// show only.
    pub role: Option<String>,
    /// The person's (or service account's) name from the link token.
    pub name: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CallerKind {
    /// The machine's own user: this computer, or over SSH.
    Owner,
    /// Someone through Raptr Cloud.
    Link,
}

/// What a caller may do: permissions on every server (`machine`), on single servers, and
/// on servers in a group (`group` in list_servers). `admin` is only ever in `machine`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CallerPerms {
    pub machine: Vec<super::Permission>,
    pub servers: BTreeMap<String, Vec<super::Permission>>,
    pub groups: BTreeMap<String, Vec<super::Permission>>,
    /// May do what protected servers keep for owners and admins (kill, delete, restore,
    /// version changes).
    pub protected: bool,
}

impl CallerPerms {
    /// Whether `permission` is held on server `id` (in group `group`).
    pub fn allows_on(&self, permission: super::Permission, id: &str, group: Option<&str>) -> bool {
        self.machine.contains(&permission)
            || (permission != super::Permission::Admin
                && (self
                    .servers
                    .get(id)
                    .is_some_and(|p| p.contains(&permission))
                    || group
                        .and_then(|g| self.groups.get(g))
                        .is_some_and(|p| p.contains(&permission))))
    }

    /// Whether `permission` is held anywhere (`admin` only counts machine-wide).
    pub fn anywhere(&self, permission: super::Permission) -> bool {
        self.machine.contains(&permission)
            || (permission != super::Permission::Admin
                && self
                    .servers
                    .values()
                    .chain(self.groups.values())
                    .any(|p| p.contains(&permission)))
    }
}

impl CallerInfo {
    /// Whether this caller may call `method` somewhere: `admin` methods need it
    /// machine-wide, the others anywhere, and `local_only` ones only the owner.
    pub fn may_call(&self, method: &super::Method) -> bool {
        if self.kind == CallerKind::Owner {
            return true;
        }
        !method.local_only && self.perms.anywhere(method.needs_permission())
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Shown {
    pub shown: bool,
}

/// What `handoff` did: the servers it stopped, which the next owner starts again.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HandedOff {
    pub resume: Vec<String>,
}

// Servers ----------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct PlayerCount {
    pub online: u32,
    pub max: u32,
    /// Who's on (in server_status), when the server shares it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub names: Option<Vec<String>>,
}

/// A server, briefly.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ServerSummary {
    pub id: String,
    pub name: String,
    /// `Minecraft: Java Edition`, `Valheim`, …
    pub game: Option<String>,
    /// The server type it's made from.
    pub recipe: String,
    pub version: String,
    pub state: State,
    /// The port players join on.
    pub port: Option<u16>,
    pub players: Option<PlayerCount>,
    /// The sidebar group it's in, if any.
    pub group: Option<String>,
    /// Kill, delete, restore and version changes are for owners and admins only, and
    /// power actions through Raptr Cloud need a reason.
    pub protected: bool,
    /// It runs on the computer itself, not in a container. Raptr Cloud callers without
    /// `admin` can't change its files, add-ons or what it runs: that could run programs
    /// as the computer's owner.
    pub native: bool,
}

/// A crash or failed install, explained.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DiagnosisView {
    /// Short: "It ran out of memory".
    pub title: String,
    /// What happened and what to do, in plain words.
    pub explanation: String,
    /// What Raptr can do about it with one press.
    pub fix: Option<Fix>,
    /// The fix as a button would say it.
    pub fix_label: Option<String>,
    /// The log lines that gave it away.
    pub details: Vec<String>,
}

/// A server in detail.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ServerDetails {
    #[serde(flatten)]
    pub summary: ServerSummary,
    /// The server type's name: `Paper`, `Valheim`.
    pub recipe_name: Option<String>,
    pub runtime: Runtime,
    /// What went wrong last.
    pub last_error: Option<String>,
    /// A job running on it (an install, a backup, an update), in words.
    pub busy: Option<String>,
    /// Where players on this network join.
    pub address: Option<String>,
    pub memory_mb: Option<u64>,
    pub cpu_percent: Option<f64>,
    pub folder: String,
    pub auto_restart: bool,
    pub autostart: bool,
    /// The add-on kinds it takes.
    pub addon_kinds: Vec<AddonKind>,
    /// Its game's console takes commands (some, like Valheim's, take none).
    pub takes_commands: bool,
    /// The config files its egg names, and the keys Raptr writes into them before
    /// each start.
    pub config_files: Vec<ConfigFileView>,
    /// What its backups leave out: the game's own files, which a reinstall puts back
    /// (`ShooterGame/Binaries`, `steamcmd`). A restore leaves them as they are.
    pub backup_skip: Vec<String>,
    /// Where its mods come from (Thunderstore, uMod), for games other than Minecraft.
    pub mods: Option<super::ModsInfo>,
    /// Its Steam Workshop setting, for games that have one.
    pub workshop: Option<super::WorkshopInfo>,
    /// Raptr knows where its game keeps its worlds (game_worlds_list), for games other
    /// than Minecraft.
    pub game_worlds: bool,
    /// What else Raptr can do for it: what its egg lists that Raptr can do for its
    /// game. Each has its own page.
    pub features: Vec<Feature>,
    /// The Java version it needs, when it's missing.
    pub java_needed: Option<u32>,
    pub diagnosis: Option<DiagnosisView>,
    /// The Modrinth modpack it was made from (modpack_create), so a client can install
    /// the same pack. Null for other servers and for packs made from a file.
    pub modpack: Option<super::ServerModpack>,
}

/// A config file a server's egg names.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ConfigFileView {
    /// Relative to the server's folder.
    pub path: String,
    /// properties, ini, json, yaml, xml, or file (lines that start with each key).
    pub format: String,
    /// Keys Raptr sets before each start: a hand edit to one of these is replaced.
    pub managed: Vec<ManagedKey>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ManagedKey {
    pub key: String,
    /// The server setting it comes from (its label), when it's one.
    pub setting: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateServer {
    /// A name for the server.
    pub name: String,
    /// The egg, from eggs_search (e.g. minecraft/paper, steam/valheim, software/redis).
    #[serde(default)]
    pub egg: Option<String>,
    /// A preset id, from eggs_search's presets (e.g. survival-with-friends): its egg,
    /// settings, add-ons and backups.
    #[serde(default)]
    pub preset: Option<String>,
    /// The game version, for eggs that run on this computer; defaults to the newest
    /// stable one.
    #[serde(default)]
    pub version: Option<String>,
    /// Settings by key, from eggs_search's variables (e.g. {"MEMORY": "4096", "PORT":
    /// "25565"}); missing ones get defaults.
    #[serde(default, deserialize_with = "text_values")]
    pub values: BTreeMap<String, String>,
    /// The user read and accepted the EULA.
    #[serde(default)]
    pub accept_eula: bool,
    /// native (on this computer) or container. Leave it out to let Raptr pick: native
    /// when the egg runs that way here.
    #[serde(default, alias = "backend")]
    pub runtime: Option<Runtime>,
    /// Needed for an imported egg that runs on this computer (its own commands run as
    /// the user): the call fails saying what it runs. Show the user, and pass true only
    /// once they agree.
    #[serde(default)]
    pub confirm: bool,
    /// With a Minecraft preset that turns the whitelist on (its `whitelist`): the
    /// players' names to let in, added while it installs. Ask the user who should join;
    /// without names nobody can until they're added (players_list, player_action).
    #[serde(default)]
    pub whitelist: Vec<String>,
    /// With a Minecraft preset: players to let in and make operators (usually the
    /// owner's own name).
    #[serde(default)]
    pub operators: Vec<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Created {
    pub id: String,
    pub version: String,
    pub state: State,
    /// What to do next.
    pub next: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportServer {
    /// A server folder on this computer, or a .zip/.tar.gz of one.
    pub path: String,
    /// A name; defaults to the folder's.
    #[serde(default)]
    pub name: Option<String>,
    /// The game version, when Raptr can't tell.
    #[serde(default)]
    pub version: Option<String>,
    /// The user read and accepted the EULA.
    #[serde(default)]
    pub accept_eula: bool,
    /// Must be true when an AI tool calls this. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ImportStarted {
    pub id: String,
    /// What Raptr found, in words.
    pub detected: String,
    pub recipe: String,
    pub notes: Vec<String>,
    pub state: State,
    pub next: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Deleted {
    pub deleted: String,
}

// The console ------------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SendCommand {
    /// The server's id, from list_servers.
    pub id: String,
    /// One console command, without a leading slash.
    pub command: String,
    /// Needed from AI tools for commands that hand out powers (op, deop, lp/luckperms,
    /// permission commands). Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Sent {
    pub sent: String,
    /// Pass it to console_tail as since to read the reply.
    pub cursor: u64,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConsoleTail {
    /// The server's id, from list_servers.
    pub id: String,
    /// How many lines (default 100, max 2000).
    #[serde(default)]
    pub lines: Option<u64>,
    /// Only lines after this cursor.
    #[serde(default)]
    pub since: Option<u64>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ConsoleLine {
    /// Its number; 0 for lines read from the game's own log.
    pub seq: u64,
    /// `server` (the game), `raptr` (Raptr's own notes) or `log` (from logs/latest.log).
    pub source: String,
    pub text: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ConsoleLines {
    pub lines: Vec<ConsoleLine>,
    /// Pass it as since next time for only newer lines.
    pub cursor: u64,
    /// More newer lines than were returned.
    pub more: bool,
    /// Lines that scrolled away before they could be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missed: Option<u64>,
    /// Where the lines came from, when not the live console.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

// Files ------------------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListFiles {
    /// The server's id, from list_servers.
    pub id: String,
    /// The folder ("" or omitted for the top).
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct FileEntry {
    pub name: String,
    /// Relative to the server's folder.
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    /// RFC 3339.
    pub modified: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadFile {
    /// The server's id, from list_servers.
    pub id: String,
    /// The file, relative to the server's folder.
    pub path: String,
    /// Return the bytes as base64 (up to 8 MB), e.g. to show an image. Text is read
    /// otherwise (up to 4 MB).
    #[serde(default)]
    pub as_base64: bool,
}

/// How a file's content is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Encoding {
    Text,
    Base64,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct FileText {
    pub path: String,
    /// The text, or base64 of the bytes (see encoding). Empty for a binary file read
    /// as text.
    pub content: String,
    pub encoding: Encoding,
    /// Bytes.
    pub size: u64,
    /// RFC 3339. Pass it back to write_file as expected_modified.
    pub modified: Option<String>,
    /// It isn't text (it has a NUL byte in its first 8 KB, or isn't UTF-8).
    pub binary: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WriteFile {
    /// The server's id, from list_servers.
    pub id: String,
    /// The file, relative to the server's folder.
    pub path: String,
    /// The whole new text.
    pub content: String,
    /// The modified time read_file gave. If the file has changed since, nothing is
    /// written and the call fails with a conflict (-32003).
    #[serde(default)]
    pub expected_modified: Option<String>,
    /// Needed from AI tools for files that run or change how the server starts: Java
    /// argument files (*args*.txt, user_jvm_args.txt), scripts (.sh, .bat, .cmd, .ps1,
    /// .command) and programs. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Written {
    pub path: String,
    pub bytes: usize,
    /// When it changed now (RFC 3339).
    pub modified: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeleteFile {
    /// The server's id, from list_servers.
    pub id: String,
    /// The file or folder.
    pub path: String,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Trashed {
    pub trashed: String,
}

// Add-ons ----------------------------------------------------------------------------

/// How add-on search results are ordered.
#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AddonSort {
    #[default]
    Relevance,
    Downloads,
    /// Most followed.
    Follows,
    /// Newest first.
    Newest,
    /// Most recently updated.
    Updated,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddonsSearch {
    /// The server's id, from list_servers.
    pub id: String,
    /// plugin, mod or datapack. Optional when the server takes only one kind.
    #[serde(default)]
    pub kind: Option<AddonKind>,
    /// Search words.
    #[serde(default)]
    pub query: Option<String>,
    /// relevance (default), downloads, follows, newest or updated.
    #[serde(default)]
    pub sort: AddonSort,
    /// Only add-ons in all of these categories (names from addon_categories, like "economy").
    #[serde(default)]
    pub categories: Vec<String>,
    /// Skip this many results, for the next page (30 a page).
    #[serde(default)]
    pub offset: u32,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct AddonHit {
    /// Pass it to addons_install as project.
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub downloads: u64,
    /// How many follow it on Modrinth.
    pub follows: u64,
    /// Its icon (an https URL), if it has one.
    pub icon_url: Option<String>,
    /// Its categories, as Modrinth names them ("economy", "utility").
    pub categories: Vec<String>,
    /// When it last changed (RFC 3339).
    pub updated: String,
    /// Its featured gallery image (an https URL), if any.
    pub gallery: Option<String>,
    /// Its theme colour (0xRRGGBB), if Modrinth has one.
    pub color: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddonsInstall {
    /// The server's id, from list_servers.
    pub id: String,
    /// plugin, mod or datapack. Optional when the server takes only one kind.
    #[serde(default)]
    pub kind: Option<AddonKind>,
    /// The Modrinth project id or slug, from addons_search.
    pub project: String,
    /// A version id from addon_project to install that one. The newest fitting one when left out.
    #[serde(default)]
    pub version: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct AddonsInstalled {
    /// The files added.
    pub installed: Vec<String>,
    pub note: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddonsList {
    /// The server's id, from list_servers.
    pub id: String,
    /// plugin, mod or datapack. Optional when the server takes only one kind.
    #[serde(default)]
    pub kind: Option<AddonKind>,
    /// Also ask Modrinth for updates (slower).
    #[serde(default)]
    pub check_updates: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct InstalledAddon {
    pub file: String,
    pub name: String,
    pub enabled: bool,
    /// Set when Modrinth knows the file.
    pub project_id: Option<String>,
    /// Its Modrinth slug, when known.
    pub slug: Option<String>,
    /// Its one-line description, when Modrinth knows it.
    pub description: Option<String>,
    /// Its icon (an https URL), when known.
    pub icon_url: Option<String>,
    pub version: Option<String>,
    /// A newer version for this server.
    pub update: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddonCategoriesQuery {
    /// The server's id, from list_servers.
    pub id: String,
    /// plugin, mod or datapack. Optional when the server takes only one kind.
    #[serde(default)]
    pub kind: Option<AddonKind>,
}

/// A Modrinth category to narrow a search by.
#[derive(Debug, Serialize, JsonSchema)]
pub struct AddonCategory {
    /// What to pass to addons_search ("economy").
    pub name: String,
    /// Its group: "categories", "features", "performance impact"…
    pub header: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddonProjectQuery {
    /// The server's id, from list_servers.
    pub id: String,
    /// plugin, mod or datapack. Optional when the server takes only one kind.
    #[serde(default)]
    pub kind: Option<AddonKind>,
    /// The Modrinth project id or slug.
    pub project: String,
}

/// An add-on's page: everything Modrinth says about it, what fits this server, and
/// whether it's installed.
#[derive(Debug, Serialize, JsonSchema)]
pub struct AddonProject {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    /// One line.
    pub description: String,
    /// The long description, in Markdown (it may hold some HTML). Not sanitised.
    pub body: String,
    pub icon_url: Option<String>,
    /// Its theme colour (0xRRGGBB), if Modrinth has one.
    pub color: Option<u32>,
    pub downloads: u64,
    pub follows: u64,
    pub categories: Vec<String>,
    pub license: Option<AddonLicense>,
    pub links: AddonLinks,
    pub gallery: Vec<AddonImage>,
    /// When it was first published (RFC 3339).
    pub published: String,
    /// When it last changed (RFC 3339).
    pub updated: String,
    /// The people behind it, owner first.
    pub authors: Vec<AddonAuthor>,
    /// Its versions that fit this server (game version and loader), newest first, at most 50.
    pub versions: Vec<AddonVersion>,
    /// Some version fits this server.
    pub fits: bool,
    /// What else the newest fitting version needs; installing brings these too.
    pub requires: Vec<AddonRef>,
    /// The installed copy, when it's in the server.
    pub installed: Option<InstalledAddon>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct AddonLicense {
    /// SPDX id ("MIT"), or "LicenseRef-…".
    pub id: String,
    pub name: String,
    pub url: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct AddonLinks {
    /// Its page on Modrinth.
    pub page: String,
    pub source: Option<String>,
    pub issues: Option<String>,
    pub wiki: Option<String>,
    pub discord: Option<String>,
    /// Where to support the authors.
    pub donate: Vec<AddonDonation>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct AddonDonation {
    /// "Patreon", "Ko-fi", "Other"…
    pub platform: String,
    pub url: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct AddonImage {
    /// The image (an https URL).
    pub url: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub featured: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct AddonAuthor {
    pub name: String,
    /// "Owner", "Developer"…
    pub role: String,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct AddonVersion {
    /// Pass it to addons_install as version.
    pub id: String,
    pub name: String,
    pub number: String,
    /// release, beta or alpha.
    pub channel: String,
    /// When it came out (RFC 3339).
    pub published: String,
    pub downloads: u64,
    /// What changed, in Markdown. Not sanitised.
    pub changelog: Option<String>,
    /// The game versions it's for.
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
}

/// Another add-on, named.
#[derive(Debug, Serialize, JsonSchema)]
pub struct AddonRef {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub icon_url: Option<String>,
    /// Already in the server.
    pub installed: bool,
}

// Updates and settings -----------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UpdateCheck {
    /// The server's id, from list_servers.
    pub id: String,
    /// Ask the provider now instead of using the last answer.
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct UpdateCheckResult {
    pub id: String,
    /// The installed build, when the server has builds.
    pub build: Option<String>,
    /// A newer build of the same game version (update_server installs it).
    pub new_build: Option<String>,
    /// A newer game version: the user's call, never installed by update_server.
    pub new_version: Option<String>,
    /// A Steam game: an update backs up its saves and settings, but if the new build
    /// doesn't run, Steam can't put the older one back.
    pub steam: bool,
    pub next: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct UpdateStarted {
    pub id: String,
    pub updating: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SettingsView {
    pub data_dir: String,
    /// The app's settings (the webhook address is hidden).
    pub settings: Value,
}

// Minecraft players and worlds ---------------------------------------------------------

/// What to do to a player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayerActionKind {
    Kick,
    Ban,
    Unban,
    Op,
    Deop,
    WhitelistAdd,
    WhitelistRemove,
    WhitelistOn,
    WhitelistOff,
}

impl From<PlayerActionKind> for crate::minecraft::players::Action {
    fn from(kind: PlayerActionKind) -> Self {
        use crate::minecraft::players::Action as A;
        match kind {
            PlayerActionKind::Kick => A::Kick,
            PlayerActionKind::Ban => A::Ban,
            PlayerActionKind::Unban => A::Unban,
            PlayerActionKind::Op => A::Op,
            PlayerActionKind::Deop => A::Deop,
            PlayerActionKind::WhitelistAdd => A::WhitelistAdd,
            PlayerActionKind::WhitelistRemove => A::WhitelistRemove,
            PlayerActionKind::WhitelistOn => A::WhitelistOn,
            PlayerActionKind::WhitelistOff => A::WhitelistOff,
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlayerAction {
    /// The server's id, from list_servers.
    pub id: String,
    /// kick, ban, unban, op, deop, whitelist_add, whitelist_remove, whitelist_on or
    /// whitelist_off.
    pub action: PlayerActionKind,
    /// The player's name (not needed for whitelist_on/off).
    #[serde(default)]
    pub player: Option<String>,
    /// For kick and ban.
    #[serde(default)]
    pub reason: Option<String>,
    /// Needed from AI tools for op and deop. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorldSwitch {
    /// The server's id, from list_servers.
    pub id: String,
    /// The world's name, from worlds_list.
    pub world: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct WorldSwitched {
    pub active: String,
    pub note: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorldReset {
    /// The server's id, from list_servers.
    pub id: String,
    /// The world's name; defaults to the active one.
    #[serde(default)]
    pub world: Option<String>,
    /// A seed for the new world (empty for random).
    #[serde(default)]
    pub seed: Option<String>,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct WorldWasReset {
    /// The world that was deleted.
    pub reset: String,
    pub note: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorldSeed {
    /// The server's id, from list_servers.
    pub id: String,
    /// The seed.
    pub seed: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SeedSet {
    pub seed: String,
    pub note: String,
}

// Eggs -------------------------------------------------------------------------------

/// A part of the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EggCategory {
    Minecraft,
    Games,
    Voice,
    Apps,
    Other,
    /// Eggs the user imported.
    Imported,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EggsSearch {
    /// Words to look for in names and descriptions; empty lists everything.
    #[serde(default)]
    pub query: Option<String>,
    /// minecraft, games, voice, apps or other.
    #[serde(default)]
    pub category: Option<EggCategory>,
    /// At most this many (default 20).
    #[serde(default)]
    pub limit: Option<u64>,
}

/// A licence to accept before making the server.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Eula {
    pub title: String,
    pub url: String,
}

/// One setting a server takes.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Setting {
    pub key: String,
    pub label: String,
    pub default: String,
    pub help: Option<String>,
    /// The values it takes, when it's a choice (`true`/`false` or `1`/`0`: a switch).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
    /// "text", "number" or "port".
    pub kind: String,
    /// Shown under Advanced: most people never change it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub advanced: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<i64>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct EggEntry {
    /// Pass it to create_server as egg.
    pub egg: String,
    pub name: String,
    pub description: String,
    pub category: EggCategory,
    /// How it runs here: native (on this computer), container, or both.
    pub runs: Vec<Runtime>,
    /// This computer's CPU can run it (natively or under emulation).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_run: Option<bool>,
    /// Why not, or that it runs under emulation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// It has versions to pick (see versions).
    pub has_versions: bool,
    pub eula: Option<Eula>,
    /// Its settings, for create_server's values (the way it runs by default).
    pub variables: Vec<Setting>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub imported: bool,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct PresetEntry {
    /// Pass it to create_server as preset.
    pub preset: String,
    pub name: String,
    pub description: String,
    pub egg: String,
    /// The add-ons it installs.
    pub addons: Vec<String>,
    /// It turns the whitelist on: ask who should join and pass their names as
    /// create_server's whitelist (and the owner's as operators), or nobody can.
    pub whitelist: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct EggsFound {
    /// How many matched (entries may be fewer: see limit).
    pub total: usize,
    pub entries: Vec<EggEntry>,
    pub presets: Vec<PresetEntry>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VersionsQuery {
    /// The egg, from eggs_search (e.g. minecraft/paper).
    pub egg: String,
    /// Include snapshots and pre-releases.
    #[serde(default)]
    pub include_unstable: bool,
    /// At most this many (default 50).
    #[serde(default)]
    pub limit: Option<u64>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct GameVersion {
    pub id: String,
    /// A full release, not a snapshot or pre-release.
    pub stable: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EggImport {
    /// A file or egg folder on this computer.
    #[serde(default)]
    pub path: Option<String>,
    /// An https address of an egg file.
    #[serde(default)]
    pub url: Option<String>,
    /// Must be true when an AI tool calls this. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct EggImported {
    /// Pass it to create_server as egg.
    pub egg: String,
    pub name: String,
    /// What couldn't be translated, in words.
    pub notes: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EggExport {
    /// The egg, from eggs_search.
    pub egg: String,
    /// Leave Raptr's x-raptr key out.
    #[serde(default)]
    pub plain: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct EggExported {
    pub name: String,
    /// `PTDL_v2`.
    pub format: String,
    /// The egg as Pterodactyl JSON.
    pub json: String,
}

// Events -----------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Subscribe {
    /// Only these servers' events (all servers when left out). Events about the list of
    /// servers always come.
    #[serde(default)]
    pub servers: Option<Vec<String>>,
    /// Console lines (default true).
    #[serde(default = "yes")]
    pub console: bool,
    /// CPU, memory and player counts, and database hosts' numbers (default true).
    #[serde(default = "yes")]
    pub stats: bool,
}

fn yes() -> bool {
    true
}

impl Default for Subscribe {
    fn default() -> Self {
        Subscribe {
            servers: None,
            console: true,
            stats: true,
        }
    }
}

impl Subscribe {
    /// Whether this subscriber wants `event`.
    pub fn wants(&self, event: &Event) -> bool {
        let kind = match event {
            Event::Console { .. } => self.console,
            Event::Stats { .. } | Event::Players { .. } | Event::DbHostStats { .. } => self.stats,
            _ => true,
        };
        kind && match (&self.servers, event.server()) {
            (Some(servers), Some(id)) => servers.iter().any(|s| s == id),
            _ => true,
        }
    }
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Subscribed {
    pub subscribed: bool,
    /// Events arrive as `{"jsonrpc": "2.0", "method": "event", "params": <event>}`.
    pub method: String,
}

/// Something that happened in the engine, pushed to subscribers.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// A server was added, removed, or its settings changed: re-read list_servers.
    ServersChanged,
    ServerDeleted {
        id: String,
    },
    State {
        id: String,
        state: State,
        error: Option<String>,
    },
    /// A console line, numbered like console_tail's cursor.
    Console {
        id: String,
        line: ConsoleLine,
    },
    /// Every couple of seconds while it runs; both empty once it stops.
    Stats {
        id: String,
        cpu_percent: Option<f64>,
        memory_mb: Option<u64>,
    },
    /// Every ~10 seconds for running Minecraft servers; empty once it stops.
    Players {
        id: String,
        players: Option<PlayerCount>,
    },
    /// A job started or finished (an install, a backup, an update).
    Busy {
        id: String,
        busy: Option<String>,
    },
    BackupsChanged {
        id: String,
    },
    /// A database host, database or link changed (or a host's state): re-read
    /// db_hosts_list and databases_list.
    DatabasesChanged,
    /// The console showed it needs a newer Java.
    JavaHint {
        id: String,
        major: Option<u32>,
    },
    /// What the crash explainer made of a crash; empty once it runs again.
    Diagnosis {
        id: String,
        diagnosis: Option<DiagnosisView>,
    },
    /// Something was added to its activity log.
    Activity {
        id: String,
    },
    /// A database host started, stopped or failed: patch it in db_hosts_list's result.
    DbHostState {
        id: String,
        state: super::DbHostState,
        error: Option<String>,
    },
    /// Every few seconds while a running database host is watched (db_host_metrics).
    DbHostStats {
        id: String,
        metrics: super::DbHostMetrics,
    },
    /// A database import, export or host backup moved on or ended.
    DatabaseJob {
        job: super::DatabaseJob,
    },
    /// A database host alert (down, disk, connections, backup), or with ok its recovery.
    DbAlert {
        id: String,
        kind: super::DbAlertKind,
        text: String,
        ok: bool,
    },
    /// Machines were added, renamed or removed: re-read machines_list.
    MachinesChanged,
    /// A line from a command machine_install, machine_start or machine_update runs.
    MachineOutput {
        machine: String,
        line: String,
    },
    /// Linking to Raptr Cloud moved on (a code, linked, unlinked) or its connection
    /// changed: re-read link_status.
    LinkChanged,
    /// This subscriber fell behind and missed events: re-read what it shows.
    Lagged {
        missed: u64,
    },
}

impl Event {
    /// The server it's about, if it's about one.
    pub fn server(&self) -> Option<&str> {
        match self {
            Event::ServersChanged
            | Event::DatabasesChanged
            | Event::DbHostState { .. }
            | Event::DbHostStats { .. }
            | Event::DatabaseJob { .. }
            | Event::DbAlert { .. }
            | Event::MachinesChanged
            | Event::MachineOutput { .. }
            | Event::LinkChanged
            | Event::Lagged { .. } => None,
            Event::ServerDeleted { id }
            | Event::State { id, .. }
            | Event::Console { id, .. }
            | Event::Stats { id, .. }
            | Event::Players { id, .. }
            | Event::Busy { id, .. }
            | Event::BackupsChanged { id }
            | Event::JavaHint { id, .. }
            | Event::Diagnosis { id, .. }
            | Event::Activity { id } => Some(id),
        }
    }

    /// Dropped first when a subscriber can't keep up; the rest are never dropped.
    pub fn is_chatty(&self) -> bool {
        matches!(
            self,
            Event::Console { .. }
                | Event::Stats { .. }
                | Event::Players { .. }
                | Event::DbHostStats { .. }
        )
    }
}

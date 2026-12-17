//! The parameters and results of the app-wide methods: settings, the tools on this
//! computer, AI tools, container engines, the doctor and the playit.gg account.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Change app settings: pass only what changes. Same names as settings_get's.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsSet {
    /// system, light or dark.
    #[serde(default)]
    pub theme: Option<String>,
    /// standard, high-contrast or calm.
    #[serde(default)]
    pub theme_style: Option<String>,
    /// Look for new versions of Raptr.
    #[serde(default)]
    pub check_for_updates: Option<bool>,
    /// stable or beta.
    #[serde(default)]
    pub update_channel: Option<String>,
    /// Open Raptr when the person logs in.
    #[serde(default)]
    pub open_at_login: Option<bool>,
    /// Closing the window leaves Raptr and its servers running in the menu bar or tray.
    #[serde(default)]
    pub keep_running_in_menu_bar: Option<bool>,
    /// System notifications for crashes, failed installs and servers becoming ready.
    #[serde(default)]
    pub notifications: Option<bool>,
    /// 12 to 24.
    #[serde(default)]
    pub text_size: Option<u32>,
    /// A Discord or Slack webhook for alerts; "" removes it.
    #[serde(default)]
    pub webhook_url: Option<String>,
    /// Also tell the webhook when servers start and stop.
    #[serde(default)]
    pub webhook_power_events: Option<bool>,
    /// Tell the webhook when a database host stops by itself (default on).
    #[serde(default)]
    pub webhook_db_down: Option<bool>,
    /// Tell the webhook when the disk a database host's data is on is nearly full.
    #[serde(default)]
    pub webhook_db_disk: Option<bool>,
    /// Tell the webhook when a database host's connections stay near the most it takes.
    #[serde(default)]
    pub webhook_db_connections: Option<bool>,
    /// Tell the webhook when a database host's scheduled backup fails.
    #[serde(default)]
    pub webhook_db_backups: Option<bool>,
    /// An editor id from tools_list; "" picks one.
    #[serde(default)]
    pub preferred_editor: Option<String>,
    /// A terminal id from tools_list; "" picks one.
    #[serde(default)]
    pub preferred_terminal: Option<String>,
    /// An AI assistant id from tools_list; "" picks the first installed.
    #[serde(default)]
    pub preferred_assistant: Option<String>,
    /// The MCP tool groups AI tools get besides core, which is always on: games,
    /// databases, blueprints, network, advanced, or all. Set up AI tools again to use
    /// them (ai_tools_list says which are out of date).
    #[serde(default)]
    pub mcp_tools: Option<Vec<String>>,
    /// Run servers in a container when they can run either way.
    #[serde(default)]
    pub prefer_containers: Option<bool>,
    /// A container engine id from container_engines; "" uses the first that answers.
    #[serde(default)]
    pub container_engine: Option<String>,
    /// Keep the computer awake while a server runs.
    #[serde(default)]
    pub keep_awake: Option<bool>,
    /// Ask public services for this network's internet address (for databases open to
    /// the internet). Default on.
    #[serde(default)]
    pub look_up_internet_address: Option<bool>,
    /// Sidebar groups that are folded shut.
    #[serde(default)]
    pub collapsed_groups: Option<Vec<String>>,
    /// Keep this machine connected to Raptr Cloud while it's linked (default on). Only
    /// from this computer.
    #[serde(default)]
    pub cloud_link: Option<bool>,
    /// Allow Raptr Cloud sessions without end-to-end encryption (default off; for
    /// debugging a self-hosted Cloud, and only honoured for a Cloud on this computer:
    /// localhost, 127.0.0.1 or ::1). Only from this computer.
    #[serde(default)]
    pub cloud_allow_unencrypted: Option<bool>,
}

/// A tool Raptr can open.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Tool {
    pub id: String,
    pub name: String,
    /// Installed on this computer.
    pub installed: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Tools {
    pub editors: Vec<Tool>,
    pub terminals: Vec<Tool>,
    /// AI assistants with a terminal CLI (Claude Code, Codex, Gemini CLI…).
    pub assistants: Vec<Tool>,
    /// "Finder", "File Explorer", "Files".
    pub file_manager: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct AiToolView {
    pub id: String,
    pub name: String,
    pub installed: bool,
    /// Raptr is in its MCP config already.
    pub registered: bool,
    /// The file that would change, if it's set up through one.
    pub config: Option<String>,
    /// What to paste to do it by hand.
    pub snippet: String,
    /// ai_tool_setup can do it.
    pub can_set_up: bool,
    /// Set up, but with other tool groups than the settings' mcp_tools: set it up
    /// again to update it.
    pub outdated: bool,
    pub note: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AiToolId {
    /// From ai_tools_list.
    pub tool: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct EngineView {
    /// Pass it as container_engine to settings_set.
    pub id: String,
    pub name: String,
    pub version: String,
    /// Used for containers now.
    pub in_use: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Engines {
    /// Engines that answer.
    pub engines: Vec<EngineView>,
    /// What's wrong, when none answers.
    pub problem: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DoctorCheck {
    pub title: String,
    /// ok, warn or fail.
    pub status: String,
    pub detail: String,
    pub fix: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PlayitAccount {
    /// not_linked, linking or linked.
    pub state: String,
    /// While linking: the page where the person approves this computer.
    pub url: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct CrashReport {
    /// Where the report is.
    pub file: String,
    /// The report: version, OS, what failed and the last log lines (nothing private).
    pub text: String,
    /// Nobody has seen it yet: Raptr closed unexpectedly last time.
    pub unseen: bool,
}

/// Where servers are kept (Settings → Storage).
#[derive(Debug, Serialize, JsonSchema)]
pub struct StorageView {
    /// Raptr's data folder: settings, keys, secrets and logs (and servers, unless they're
    /// kept elsewhere).
    pub data_dir: String,
    /// Where servers, their backups and the trash are.
    pub servers_dir: String,
    /// servers_dir is a folder the person picked, not the data folder.
    pub custom: bool,
    /// How much servers, their backups and the trash take, in bytes (not while moving).
    pub size_bytes: Option<u64>,
    /// Free space on servers_dir's disk, in bytes, when it's known.
    pub free_bytes: Option<u64>,
    /// The move under way, or the last one.
    pub moving: Option<StorageMove>,
}

/// A move of servers to another folder.
#[derive(Debug, Serialize, JsonSchema)]
pub struct StorageMove {
    /// Where to.
    pub to: String,
    pub phase: StorageMovePhase,
    pub done_bytes: u64,
    pub total_bytes: u64,
    /// Why it failed (nothing was moved then).
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StorageMovePhase {
    /// Stopping the servers that run (they start again afterwards).
    Stopping,
    /// Copying, and checking each copy.
    Copying,
    Switching,
    /// Removing the old copy.
    Cleaning,
    Done,
    Failed,
}

/// Move servers, their backups and the trash to another folder.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StorageMoveParams {
    /// An empty folder on this computer (an external drive, say), by its full path; ""
    /// moves them back into the data folder.
    pub to: String,
}

/// Which folder to open.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StorageFolder {
    /// The data folder.
    Data,
    /// Where servers are kept.
    Servers,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StorageOpen {
    pub folder: StorageFolder,
}

/// What removing Raptr from this computer takes away (Settings → About).
#[derive(Debug, Clone, Default, Serialize, JsonSchema)]
pub struct UninstallPlan {
    /// Removed either way.
    pub remove: Vec<UninstallItem>,
    /// Removed only with delete_data: servers, backups, settings, databases.
    pub data: Vec<UninstallItem>,
    /// What the data folder and the servers folder take on disk, in bytes.
    pub data_bytes: u64,
    /// How to delete the app itself afterwards, on this computer.
    pub app: String,
}

/// One thing Raptr put on this computer.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct UninstallItem {
    pub kind: UninstallKind,
    /// What it is, in a few words.
    pub what: String,
    /// Its file or folder, when it has one.
    pub path: Option<String>,
    /// A folder's size, in bytes.
    pub bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum UninstallKind {
    /// Running servers, stopped first.
    Servers,
    /// This machine's link to Raptr Cloud.
    Cloud,
    /// This computer signed in to Raptr Cloud.
    Device,
    /// The `raptr serve` service install.sh set up.
    Service,
    /// Opening at login.
    LoginItem,
    /// Raptr in an AI tool's MCP settings.
    AiTool,
    /// The `raptr` command, or a link to it.
    Command,
    /// The app's window data and caches.
    AppData,
    /// The data folder: settings, keys, logs and (usually) servers and backups.
    DataFolder,
    /// The folder servers and backups were moved to (Settings → Storage).
    ServersFolder,
    /// Raptr's containers, volumes and networks (databases, servers) and its images.
    Containers,
}

/// Remove Raptr from this computer.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UninstallParams {
    /// Also delete the data folder, the servers folder (servers, backups, settings) and
    /// Raptr's database containers and volumes. Off: they stay.
    #[serde(default)]
    pub delete_data: bool,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

/// What removing Raptr did.
#[derive(Debug, Clone, Default, Serialize, JsonSchema)]
pub struct UninstallReport {
    /// Each thing done, in order.
    pub steps: Vec<UninstallStep>,
    /// Folders left in place (the data, unless it was deleted).
    pub kept: Vec<String>,
    /// What's left to do by hand.
    pub notes: Vec<String>,
    /// How to delete the app itself.
    pub app: String,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct UninstallStep {
    pub what: String,
    pub ok: bool,
    /// Why it didn't work.
    pub error: Option<String>,
}

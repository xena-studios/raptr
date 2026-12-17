//! The parameters and results of the methods that manage a server beyond starting and
//! stopping it: its settings, files, backups, add-ons, schedules, activity, fixes and
//! network.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Runtime, Setting};
use crate::catalog::recipe::AddonKind;

// Server settings --------------------------------------------------------------------

/// One of the server's settings (a variable of its egg) and its value now.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct SettingValue {
    #[serde(flatten)]
    pub setting: Setting,
    /// The value it has now.
    pub value: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ServerSettings {
    pub id: String,
    pub name: String,
    /// The egg's settings (memory, ports, game options…) with their values.
    pub values: Vec<SettingValue>,
    /// Start it whenever Raptr opens.
    pub autostart: bool,
    /// Restart it when it crashes (up to 3 times in 10 minutes).
    pub auto_restart: bool,
    /// Forward its ports on the router (UPnP) while it runs.
    pub upnp: bool,
    /// Stop it after this many minutes with nobody playing; null is off.
    pub stop_when_empty_minutes: Option<u32>,
    /// Whether Raptr can count its players (needed for stop_when_empty_minutes).
    pub counts_players: bool,
    /// Install new builds of its version nightly, safely.
    pub auto_update: bool,
    /// Back up automatically every N hours, from its enabled backup schedules (as
    /// backups_overview's every_hours); null is off.
    pub backup_every_hours: Option<u32>,
    /// How many automatic backups to keep.
    pub backups_keep: u32,
    pub group: Option<String>,
    /// Kill, delete, restore and version changes are for owners and admins only, and
    /// power actions through Raptr Cloud need a reason.
    pub protected: bool,
    pub runtime: Runtime,
    /// The ways this server's egg can run here.
    pub runtimes: Vec<Runtime>,
    /// The Java version it runs on (Java servers only).
    pub java: Option<u32>,
    /// Java versions to pick from (Java servers only).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub java_choices: Vec<u32>,
    /// The message in the server list (Minecraft only).
    pub motd: Option<String>,
    /// The game version.
    pub version: String,
    /// Whether the version can change (the egg lists versions).
    pub has_versions: bool,
    /// How much memory to give it, for servers with a MEMORY setting.
    pub memory: Option<MemoryAdvice>,
}

/// How much memory a server should get on this computer.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MemoryAdvice {
    /// What Raptr suggests, in MB: what the game needs, within half this computer's memory.
    pub recommended_mb: u32,
    /// This computer's memory, in MB.
    pub total_mb: u64,
    /// What the other running servers are set to use, in MB.
    pub others_mb: u64,
}

/// Change any of a server's settings; leave out what stays.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ServerSettingsSet {
    /// The server's id, from list_servers.
    pub id: String,
    /// A new name.
    #[serde(default)]
    pub name: Option<String>,
    /// Egg settings by key (from server_settings). The server must be stopped; they apply
    /// on the next start.
    #[serde(default)]
    pub values: Option<BTreeMap<String, String>>,
    /// Start it whenever Raptr opens.
    #[serde(default)]
    pub autostart: Option<bool>,
    /// Restart it when it crashes.
    #[serde(default)]
    pub auto_restart: Option<bool>,
    /// Forward its ports on the router (UPnP) while it runs.
    #[serde(default)]
    pub upnp: Option<bool>,
    /// Minutes with nobody playing before it stops; 0 turns it off.
    #[serde(default)]
    pub stop_when_empty_minutes: Option<u32>,
    /// Install new builds of its version nightly, safely.
    #[serde(default)]
    pub auto_update: Option<bool>,
    /// Hours between automatic backups (1 to 24): makes or changes its one "Automatic
    /// backup" schedule; 0 removes it.
    #[serde(default)]
    pub backup_every_hours: Option<u32>,
    /// How many automatic backups to keep.
    #[serde(default)]
    pub backups_keep: Option<u32>,
    /// A sidebar group; "" takes it out of its group.
    #[serde(default)]
    pub group: Option<String>,
    /// The Java version to run on (Java servers only; from java_choices).
    #[serde(default)]
    pub java: Option<u32>,
    /// The message in the server list (Minecraft only).
    #[serde(default)]
    pub motd: Option<String>,
    /// The person's own domain people join with ("play.example.com"); "" clears it.
    #[serde(default)]
    pub domain: Option<String>,
    /// Protect it: kill, delete, restore and version changes only for owners and admins,
    /// and a reason for power actions through Raptr Cloud. Needs the admin permission.
    #[serde(default)]
    pub protected: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangeVersion {
    /// The server's id, from list_servers.
    pub id: String,
    /// The version to move to, from versions. The server must be stopped; it's backed up
    /// first.
    pub version: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Done {
    /// What happened, in a sentence.
    pub message: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DiskUsage {
    /// Bytes the server's folder takes.
    pub used: u64,
    /// Bytes free on its disk.
    pub free: u64,
}

// Files ------------------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileCreate {
    /// The server's id, from list_servers.
    pub id: String,
    /// The folder to make it in ("" for the server's folder).
    #[serde(default)]
    pub dir: String,
    /// The new file's or folder's name.
    pub name: String,
    /// Make a folder instead of an empty file.
    #[serde(default)]
    pub folder: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileRename {
    /// The server's id, from list_servers.
    pub id: String,
    /// The file or folder.
    pub path: String,
    /// Its new name (a name, not a path).
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FilesMove {
    /// The server's id, from list_servers.
    pub id: String,
    /// The files or folders to move.
    pub paths: Vec<String>,
    /// The folder to move them into ("" for the server's folder).
    pub to: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FilePath {
    /// The server's id, from list_servers.
    pub id: String,
    /// A file or folder, relative to the server's folder.
    pub path: String,
}

/// An archive's format.
#[derive(Debug, Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Archive {
    #[default]
    Zip,
    TarGz,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FilesCompress {
    /// The server's id, from list_servers.
    pub id: String,
    /// The folder they're in.
    #[serde(default)]
    pub dir: String,
    /// Names in that folder.
    pub names: Vec<String>,
    /// zip (default) or tar_gz.
    #[serde(default)]
    pub format: Archive,
    /// The archive's name, without its extension.
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FilesImport {
    /// The server's id, from list_servers.
    pub id: String,
    /// The folder to copy them into.
    #[serde(default)]
    pub dir: String,
    /// Files or folders on this computer (absolute paths).
    pub sources: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FilesExport {
    /// The server's id, from list_servers.
    pub id: String,
    /// The files or folders to copy out, relative to the server's folder.
    pub paths: Vec<String>,
    /// A folder on this computer (absolute path). Nothing there is replaced: a taken
    /// name gets "(2)".
    pub to: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FilesPull {
    /// The server's id, from list_servers.
    pub id: String,
    /// The folder to download into ("" for the server's folder).
    #[serde(default)]
    pub dir: String,
    /// A public http(s) address.
    pub url: String,
    /// The file's name; the address's last part if left out.
    #[serde(default)]
    pub name: Option<String>,
    /// Must be true when an AI tool calls this. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct JobStarted {
    /// Follow it with transfers_list; stop it with transfer_cancel.
    pub job: u64,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransferCancel {
    /// The server's id, from list_servers.
    pub id: String,
    /// The transfer, from transfers_list.
    pub job: u64,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct TransferCancelled {
    /// False if it wasn't running.
    pub cancelled: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SftpHostKey {
    /// The SFTP server's host name or address.
    pub host: String,
    /// Its port (22 if left out).
    #[serde(default)]
    pub port: Option<u16>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct HostKey {
    /// "ssh-ed25519", "rsa-sha2-512", …
    pub algorithm: String,
    /// "SHA256:…", as ssh shows it. Show it to the person, then pass it to
    /// files_sftp_import.
    pub fingerprint: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FilesSftpImport {
    /// The server's id, from list_servers.
    pub id: String,
    /// The folder to copy into ("" for the server's folder).
    #[serde(default)]
    pub dir: String,
    /// The SFTP server's host name or address.
    pub host: String,
    /// Its port (22 if left out).
    #[serde(default)]
    pub port: Option<u16>,
    /// The user name to sign in as.
    pub user: String,
    /// The password (or pass private_key).
    #[serde(default)]
    pub password: Option<String>,
    /// A private key (OpenSSH or PuTTY format), instead of a password.
    #[serde(default)]
    pub private_key: Option<String>,
    /// The private key's passphrase, if it has one.
    #[serde(default)]
    pub passphrase: Option<String>,
    /// The file or folder to copy, on the SFTP server.
    pub remote_path: String,
    /// The fingerprint from sftp_host_key the person accepted. The import stops if the
    /// server's key doesn't match it.
    pub fingerprint: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PathResult {
    /// The path it has now, relative to the server's folder.
    pub path: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PathsResult {
    pub paths: Vec<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Count {
    pub count: usize,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct TrashItem {
    /// Pass it to trash_restore or trash_purge.
    pub entry: String,
    /// Where it was.
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub deleted: String,
    /// "goes in 5 days".
    pub expires: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrashEntryParams {
    /// The server's id, from list_servers.
    pub id: String,
    /// From trash_list.
    pub entry: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrashPurge {
    /// The server's id, from list_servers.
    pub id: String,
    /// From trash_list.
    pub entry: String,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

/// What opens a server's folder or file.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OpenWith {
    /// The preferred code editor.
    Editor,
    /// A terminal in the folder.
    Terminal,
    /// The system's file manager.
    Reveal,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenPath {
    /// The server's id, from list_servers.
    pub id: String,
    /// A file or folder in it; "" is the server's folder.
    #[serde(default)]
    pub path: String,
    pub with: OpenWith,
}

// Backups and add-ons ------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddonFile {
    /// The server's id, from list_servers.
    pub id: String,
    /// plugin, mod or datapack; needed only when the server takes several.
    #[serde(default)]
    pub kind: Option<AddonKind>,
    /// The add-on's file, from addons_list.
    pub file: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddonToggle {
    /// The server's id, from list_servers.
    pub id: String,
    /// plugin, mod or datapack; needed only when the server takes several.
    #[serde(default)]
    pub kind: Option<AddonKind>,
    /// The add-on's file, from addons_list.
    pub file: String,
    /// On or off.
    pub enabled: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddonRemove {
    /// The server's id, from list_servers.
    pub id: String,
    /// plugin, mod or datapack; needed only when the server takes several.
    #[serde(default)]
    pub kind: Option<AddonKind>,
    /// The add-on's file, from addons_list.
    pub file: String,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

// Schedules ---------------------------------------------------------------------------

/// A day of the week.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Day {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

/// When a schedule runs, in this computer's time, or what sets it off.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ScheduleWhen {
    /// At a time ("HH:MM", 24-hour) on some days, and at any more times on those days.
    Daily {
        time: String,
        days: Vec<Day>,
        /// More times on the same days ("HH:MM").
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        more_times: Vec<String>,
    },
    /// Every so many minutes (5 to 1440). Counted from `from` (or midnight), and only
    /// between `from` and `until` and on `days` when given.
    Every {
        minutes: u32,
        /// Start of the window ("HH:MM"); runs are counted from it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        /// End of the window ("HH:MM"), included.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until: Option<String>,
        /// Only on these days. Every day when left out.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        days: Option<Vec<Day>>,
    },
    /// Once a month on `day` (1 to 31; shorter months use their last day) at `time`.
    Monthly { day: u8, time: String },
    /// Once, at `at` ("YYYY-MM-DDTHH:MM", this computer's time).
    Once { at: String },
    /// A cron expression: minute hour day-of-month month day-of-week ("0 */6 * * 1-5").
    Cron { expr: String },
    /// Each time the server finishes starting.
    Started,
    /// Each time the server crashes.
    Crashed,
    /// When nobody has been online for `minutes` (1 to 1440), once each time it empties.
    /// Only for games Raptr can count players in.
    Empty { minutes: u32 },
}

/// Who has to be online for a run to go ahead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayersCondition {
    /// Whoever's on.
    #[default]
    Any,
    /// Only when nobody is online.
    None,
    /// Only when someone is online.
    Some,
}

/// One thing a schedule does, in order.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ScheduleStep {
    /// Type a command into the console.
    Command {
        text: String,
    },
    /// Tell every player something, with the game's own command. Only for games that
    /// can announce.
    Say {
        text: String,
    },
    Wait {
        seconds: u32,
    },
    /// Count down to what comes next, telling players: "<about> in 5 minutes", then at
    /// 1 minute and 10 seconds. Takes `minutes` (1 to 60). Only for games that can
    /// announce.
    Warn {
        minutes: u32,
        /// What's coming, as the start of a sentence: "The server restarts".
        about: String,
    },
    /// Wait until nobody is online, for at most `max_minutes` (1 to 1440), then go on
    /// either way.
    WaitForEmpty {
        max_minutes: u32,
    },
    Backup,
    Restart,
    Stop,
    Start,
    /// Install the newest build of its version, safely.
    UpdateServer,
}

/// A schedule as written: pass one to schedule_save.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduleSpec {
    /// Leave out to add a new one; pass an existing id to change it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// What it's called ("Nightly restart").
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Skip a run while the server isn't running (unless a step starts it).
    #[serde(default = "yes")]
    pub only_when_running: bool,
    /// Who has to be online for a run to go ahead (default: anyone).
    #[serde(default)]
    pub players: PlayersCondition,
    /// When it runs.
    pub when: ScheduleWhen,
    /// What it does, in order.
    pub steps: Vec<ScheduleStep>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ScheduleView {
    #[serde(flatten)]
    pub spec: ScheduleSpec,
    /// "Every day at 4:00 AM · next at 4:00 AM".
    pub status: String,
    /// The steps in one line: "say … → wait 4m → backup → restart".
    pub summary: String,
    /// When it runs next, if it does.
    pub next_run: Option<String>,
    pub last_run: Option<String>,
    /// Whether the last run finished; false when a step failed. None before the first.
    pub last_ok: Option<bool>,
    /// How the last run ended: "Done" or why it stopped.
    pub last_message: Option<String>,
    /// Its runs in the next 7 days, soonest first (at most 300). Empty for event triggers.
    pub upcoming: Vec<String>,
    /// Running right now.
    pub running: bool,
}

/// A ready-made schedule to start from.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ScheduleTemplate {
    /// A stable name for it ("nightly_restart").
    pub key: String,
    /// "Restart every night".
    pub title: String,
    /// One sentence on what it does.
    pub description: String,
    /// The schedule to pass to schedule_save, changed as you like.
    pub schedule: ScheduleSpec,
}

/// Ready-made schedules, and what this server's game allows.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ScheduleTemplates {
    pub templates: Vec<ScheduleTemplate>,
    /// The game can announce to players, so warn steps work.
    pub can_announce: bool,
    /// Raptr can count the players, so player conditions, wait_for_empty and the empty
    /// trigger work.
    pub counts_players: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SchedulePreviewQuery {
    /// The server's id, from list_servers.
    pub id: String,
    /// The timing to look at.
    pub when: ScheduleWhen,
}

/// What a timing means, before saving it.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SchedulePreview {
    /// In plain words: "Weekdays at 4:00 AM", "When the server starts".
    pub describe: String,
    /// Its next 5 runs, soonest first. Empty for event triggers or when it never runs.
    pub upcoming: Vec<String>,
    /// What's wrong with it, if anything.
    pub problem: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduleSave {
    /// The server's id, from list_servers.
    pub id: String,
    /// The schedule; with an id it replaces that one.
    pub schedule: ScheduleSpec,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduleRef {
    /// The server's id, from list_servers.
    pub id: String,
    /// The schedule's id, from schedules_list.
    pub schedule: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduleToggle {
    /// The server's id, from list_servers.
    pub id: String,
    /// The schedule's id, from schedules_list.
    pub schedule: String,
    /// On or off.
    pub enabled: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScheduleDelete {
    /// The server's id, from list_servers.
    pub id: String,
    /// The schedule's id, from schedules_list.
    pub schedule: String,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

// Activity ----------------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActivityQuery {
    /// The server's id, from list_servers.
    pub id: String,
    /// At most this many, newest first (default 200).
    #[serde(default)]
    pub limit: Option<usize>,
    /// Only entries older than this (RFC 3339): the last entry's time, for the next page.
    #[serde(default)]
    pub before: Option<String>,
    /// Only these kinds (power, crash, install, settings, backup, files, addons, schedule,
    /// players, network).
    #[serde(default)]
    pub kinds: Option<Vec<String>>,
    /// Only entries whose text or detail has this (any case).
    #[serde(default)]
    pub search: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ActivityExport {
    /// One server's id, from list_servers; without it, every server's activity.
    #[serde(default)]
    pub id: Option<String>,
    /// Only entries from this time on (RFC 3339).
    #[serde(default)]
    pub since: Option<String>,
    /// json or csv.
    pub format: ExportFormat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Json,
    Csv,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ActivityExported {
    pub format: ExportFormat,
    /// A file name to save it as.
    pub filename: String,
    /// The export: a JSON array of entries, or CSV with the columns
    /// time,server,kind,event,text,actor,by,detail,subject. Newest first.
    pub content: String,
    /// Entries in it.
    pub count: usize,
    /// Older entries were left out to keep it under 600 KiB.
    pub truncated: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct ActivityEntry {
    pub time: String,
    /// power, crash, install, settings, backup, files, addons, schedule, players, network
    /// or alert (database hosts').
    pub kind: String,
    pub text: String,
    /// Who did it: you (the app or the raptr command), ai (an AI tool), schedule, auto
    /// (automatic backups, updates, restart after a crash, stop when empty), cloud
    /// (someone through Raptr Cloud) or raptr.
    #[serde(default)]
    pub actor: Option<String>,
    /// Who exactly, for cloud: "Ada via Raptr Cloud (Ada's Mac)".
    #[serde(default)]
    pub by: Option<String>,
    /// More about it: the settings changed (old → new), the files, a crash's diagnosis.
    #[serde(default)]
    pub detail: Option<String>,
    /// What happened, for grouping: start, stop, crash, join, leave, backup, restore…
    #[serde(default)]
    pub event: Option<String>,
    /// Who or what it was about: a player's name, a file, an add-on, a backup's name.
    #[serde(default)]
    pub subject: Option<String>,
    /// The server tab it belongs to (backups, files, addons, players, config, network…).
    #[serde(default)]
    pub tab: Option<String>,
}

// Fixes and Ask AI -------------------------------------------------------------------

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AskAi {
    /// The server's id, from list_servers.
    pub id: String,
    /// What to ask; without it, the server's last problem is explained with its log.
    #[serde(default)]
    pub question: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Opened {
    /// What was opened ("Claude Code in Terminal").
    pub opened: String,
}

// Network ------------------------------------------------------------------------------

#[derive(Debug, Serialize, JsonSchema)]
pub struct PortInfo {
    pub key: String,
    pub label: String,
    pub port: u16,
    /// tcp, udp or both.
    pub protocol: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct NetworkInfo {
    /// The address people on the same network join with.
    pub lan_address: Option<String>,
    /// This computer's address on the network.
    pub lan_ip: Option<String>,
    pub ports: Vec<PortInfo>,
    /// Ports are forwarded on the router (UPnP) while it runs.
    pub upnp: bool,
    pub playit: PlayitShare,
    /// The person's own domain for it ("play.example.com"), when they set one.
    #[serde(default)]
    pub domain: Option<String>,
    /// It's a Minecraft Java or Bedrock server (the checks and the list preview work).
    #[serde(default)]
    pub minecraft: bool,
    /// It takes Bedrock players: a Bedrock server, or Java with Geyser.
    #[serde(default)]
    pub bedrock_port: Option<u16>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct PlayitShare {
    /// off, waiting, connecting, online or problem.
    pub phase: String,
    /// The address players anywhere use, once there is one.
    pub address: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Reachable {
    pub reachable: bool,
    /// The public address that was tested.
    pub address: String,
    pub detail: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct RouterView {
    /// The internet address the router says it has.
    pub public_ip: String,
    /// The internet provider shares one address between customers (CGNAT), so port
    /// forwarding can't reach this computer; use playit.gg instead.
    pub behind_cgnat: bool,
    /// The router's address on the network, for its admin page.
    #[serde(default)]
    pub gateway: Option<String>,
}

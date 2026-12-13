//! Databases (decision 0010): database hosts, the databases in them, and their links to
//! servers.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A database engine: MariaDB, MySQL, PostgreSQL, Valkey (Redis-compatible, one database
/// per host) or MongoDB (documents, not tables).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DbEngine {
    #[default]
    Mariadb,
    Mysql,
    Postgres,
    Valkey,
    Mongodb,
}

/// What a database host is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DbHostState {
    Stopped,
    Starting,
    Running,
    Stopping,
    /// It didn't start, or stopped by itself (see last_error).
    Failed,
    /// Its data is gone (the container engine was reset or switched): restore a backup.
    DataGone,
    /// No container engine is running.
    NoEngine,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbHostView {
    pub id: String,
    pub name: String,
    pub engine: DbEngine,
    /// The version line: "11.4", "17", "8.1".
    pub version: String,
    /// The release it runs: "11.4.14" (its line, when Raptr's versions table doesn't
    /// have its image).
    pub release: String,
    /// Its port on this computer (127.0.0.1 only).
    pub port: u16,
    pub memory_mb: u32,
    /// Stays on when no linked server runs.
    pub keep_running: bool,
    pub state: DbHostState,
    pub last_error: Option<String>,
    /// How many databases it holds.
    pub databases: u32,
    /// Bytes on disk, when known.
    pub size_bytes: Option<u64>,
    /// Who else can connect: off (only this computer and its linked servers), lan or
    /// internet (see db_host_reach).
    pub reach: DbReachMode,
    /// RFC 3339.
    pub created: String,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DatabaseLinkView {
    pub server: String,
    /// The server's name in Raptr.
    pub server_name: String,
    /// How the server knows it: its variables' prefix and its templates' name.
    pub label: String,
    /// Plugins whose settings Raptr writes for it ("luckperms").
    pub plugins: Vec<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DatabaseView {
    /// `<host>/<name>`.
    pub id: String,
    pub host: String,
    pub host_name: String,
    pub engine: DbEngine,
    /// Its name in the engine.
    pub name: String,
    /// Its user in the engine.
    pub user: String,
    pub links: Vec<DatabaseLinkView>,
    pub size_bytes: Option<u64>,
    /// RFC 3339.
    pub created: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabasesList {
    /// Only this server's linked databases.
    #[serde(default)]
    pub server: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DbHostCreate {
    /// A name; defaults to the engine's ("MariaDB").
    #[serde(default)]
    pub name: Option<String>,
    /// mariadb (the default), mysql, postgres, valkey or mongodb. A Valkey host holds one
    /// database.
    #[serde(default)]
    pub engine: DbEngine,
    /// Defaults to the engine's (512 for MariaDB, MySQL, PostgreSQL and MongoDB, 128 for
    /// Valkey).
    #[serde(default)]
    pub memory_mb: Option<u32>,
    /// A version ("11.4", "11.8", "17", "18", "8.1", "9.1", "8.0") or one of its tested
    /// releases; defaults to the engine's first version, newest release.
    #[serde(default)]
    pub version: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DbHostId {
    /// The host's id, from db_hosts_list.
    pub id: String,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DbHostAction {
    Start,
    Stop,
    Restart,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DbHostPower {
    /// The host's id, from db_hosts_list.
    pub id: String,
    /// start, stop or restart.
    pub action: DbHostAction,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DbHostSettings {
    /// The host's id, from db_hosts_list.
    pub id: String,
    /// Used from its next start.
    #[serde(default)]
    pub memory_mb: Option<u32>,
    /// Stay on when no linked server runs.
    #[serde(default)]
    pub keep_running: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DbHostDelete {
    /// The host's id, from db_hosts_list.
    pub id: String,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DbHostLogs {
    /// The host's id, from db_hosts_list.
    pub id: String,
    /// How many of the newest lines (default 200).
    #[serde(default)]
    pub lines: Option<u32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseCreate {
    /// The host to make it in; empty: the engine's first host, made the first time (for
    /// valkey, a host of its own).
    #[serde(default)]
    pub host: Option<String>,
    /// Which engine when no host is given: mariadb (the default), mysql, postgres, valkey
    /// or mongodb.
    #[serde(default)]
    pub engine: Option<DbEngine>,
    /// What it's for: "luckperms". Letters, digits and _.
    pub label: String,
    /// Link it to this server (its name becomes `<server>_<label>`).
    #[serde(default)]
    pub server: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseId {
    /// The database's id (`<host>/<name>`), from databases_list.
    pub id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseDelete {
    /// The database's id, from databases_list.
    pub id: String,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseLink {
    /// The database's id, from databases_list.
    pub id: String,
    /// The server's id, from list_servers.
    pub server: String,
    /// How the server knows it; defaults to the database's name.
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseUnlink {
    /// The database's id, from databases_list.
    pub id: String,
    /// The server's id, from list_servers.
    pub server: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseConnectionQuery {
    /// The database's id, from databases_list.
    pub id: String,
    /// For this server (its address depends on how it runs); empty: from this computer.
    #[serde(default)]
    pub server: Option<String>,
}

/// How to reach a database, without its password (database_password has it).
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DatabaseConnection {
    pub host: String,
    pub port: u16,
    pub database: String,
    pub user: String,
    /// `mysql://user@host:port/database` (`postgres://…`, `redis://user@host:port`,
    /// `mongodb://user@host:port/database?authSource=database`), without the password.
    pub url: String,
    /// The environment variables the server gets (when asked for a server).
    pub variables: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabasePasswordQuery {
    /// The database's id, from databases_list.
    pub id: String,
    /// Must be true when an AI tool calls this. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DatabasePassword {
    pub password: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabasePluginsQuery {
    /// The server's id, from list_servers.
    pub server: String,
}

/// A plugin on a server whose database settings Raptr can write.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DatabasePlugin {
    /// "luckperms".
    pub id: String,
    pub name: String,
    /// It's in the server's plugins or mods.
    pub installed: bool,
    /// It already keeps data in its own files, which would be moved across (or, for
    /// plugins Raptr can't move, left behind).
    pub has_local_data: bool,
    /// Raptr can move its data across.
    pub can_move_data: bool,
    /// Where the plugin explains moving its data itself (a web page), for plugins
    /// Raptr can't move.
    pub notes: Option<String>,
    /// The engines Raptr can set it up for (a database of another engine is refused).
    pub engines: Vec<DbEngine>,
    /// The database it uses now, when Raptr set it up.
    pub database: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseUsePlugin {
    /// The database's id, from databases_list (linked to the server).
    pub id: String,
    /// The server's id, from list_servers.
    pub server: String,
    /// The plugin's id, from database_plugins.
    pub plugin: String,
    /// Switch even though the plugin has data in its own files that Raptr can't move
    /// (has_local_data without can_move_data): it starts empty in the database and the
    /// old files stay. Ask the user first.
    #[serde(default)]
    pub start_empty: bool,
    /// Must be true when an AI tool calls this. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DbHostRestore {
    /// The host's id, from db_hosts_list.
    pub id: String,
    /// The backup's name, from db_host_backups.
    pub backup: String,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

/// How a host's update is going.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DbUpdateState {
    Running,
    Done,
    /// It didn't work, and the host is back as it was.
    RolledBack,
    /// It didn't work, and going back didn't either: see message.
    Failed,
}

/// A host's latest update since Raptr started.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbHostUpdateProgress {
    /// The release it ran: "11.4.13".
    pub from: String,
    /// The release it's going to: "11.4.14".
    pub to: String,
    /// A move to another version, into a new volume.
    pub major: bool,
    pub state: DbUpdateState,
    /// What it did so far, oldest first.
    pub steps: Vec<String>,
    /// What it's doing right now (a download's progress).
    pub detail: Option<String>,
    /// How it ended, in a sentence.
    pub message: Option<String>,
}

/// What a host can go back to after a major move.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbHostGoBackView {
    /// The version it ran before: "11.4".
    pub version: String,
    /// Until when its old data is kept (RFC 3339).
    pub until: String,
}

/// What a database host can update to.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbHostUpdates {
    pub id: String,
    /// The version line: "11.4".
    pub version: String,
    /// The release it runs: "11.4.13".
    pub release: String,
    /// A newer release of its version, which db_host_update installs in place (backed up
    /// first, rolled back if it doesn't check clean).
    pub patch: Option<String>,
    /// Newer versions ("11.8"): each a major move with db_host_update's to, into a new
    /// volume, with every linked server stopped first.
    pub majors: Vec<String>,
    /// After a major move: the version db_host_go_back returns to, for 7 days.
    pub go_back: Option<DbHostGoBackView>,
    /// Its latest update since Raptr started.
    pub progress: Option<DbHostUpdateProgress>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DbHostUpdate {
    /// The host's id, from db_hosts_list.
    pub id: String,
    /// Empty: its newer patch release. Or a version from db_host_updates' majors ("11.8")
    /// for a major move, or one of its releases.
    #[serde(default)]
    pub to: Option<String>,
    /// Must be true when an AI tool calls this. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbHostUpdateStarted {
    pub id: String,
    pub from: String,
    pub to: String,
    pub major: bool,
    pub next: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DbHostGoBack {
    /// The host's id, from db_hosts_list.
    pub id: String,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

/// A linked database in a server's backup.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct BackupDatabase {
    /// The database's id (`<host>/<name>`), from databases_list.
    pub id: String,
    /// Its name in the engine.
    pub name: String,
    /// How the server knew it ("luckperms").
    pub label: String,
    pub engine: DbEngine,
    /// Why it isn't in the backup ("its host didn't start: …"); empty when it is.
    pub skipped: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseRestore {
    /// The database's id, from databases_list.
    pub id: String,
    /// The backup's name, from database_backups.
    pub backup: String,
    /// The server whose backup it is (from database_backups); empty: one of its host's
    /// own backups.
    #[serde(default)]
    pub server: Option<String>,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

/// A backup that holds a database: one of its host's own, or a server's.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DatabaseBackup {
    /// Pass it to database_restore as backup.
    pub name: String,
    /// The server whose backup it is; empty for the host's own backups.
    pub server: Option<String>,
    /// The server's or the host's name.
    pub source_name: String,
    /// RFC 3339.
    pub created: String,
    pub automatic: bool,
    /// Its note ("Before restore").
    pub label: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseImport {
    /// The database's id, from databases_list.
    pub id: String,
    /// A .sql or .sql.gz file on this computer (absolute path); for Valkey, a .rdb
    /// snapshot, which replaces all its data. MongoDB: a mongodump archive (.archive,
    /// .archive.gz) or a collection's documents as JSON (.json, .json.gz: one per line, or
    /// an array), named after the collection.
    pub file: String,
    /// Must be true: the file's SQL runs in the database. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseExport {
    /// The database's id, from databases_list.
    pub id: String,
    /// A folder on this computer (absolute path) to save `<name>-<date>.sql.gz` in (Valkey:
    /// `.rdb`, MongoDB: `.archive.gz`, a mongodump archive), or a new file's path ending in
    /// .sql.gz (.rdb, .archive.gz). Nothing there is replaced.
    pub to: String,
    /// AI tools: must be true (the database's data is written to a file on this
    /// computer, which could be a server's folder). Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseJobKind {
    Import,
    Export,
    /// A backup of a whole host: its database is the host's id.
    Backup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseJobState {
    Running,
    Done,
    Failed,
    Cancelled,
}

/// An import or export, and how far it's got.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DatabaseJob {
    /// Pass it to database_job_cancel.
    pub job: u64,
    /// The database's id (for a backup, the host's).
    pub database: String,
    pub kind: DatabaseJobKind,
    /// The file it reads (import) or writes (export); for a backup, its note.
    pub file: String,
    /// What it's doing now: "Backing up first…", "Importing…".
    pub step: String,
    /// Bytes of the file read (import) or written (export) so far.
    pub done: u64,
    /// The file's size, for an import.
    pub total: Option<u64>,
    pub state: DatabaseJobState,
    /// Why it failed, or what happened after a cancel or failure.
    pub error: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DatabaseJobStarted {
    /// Follow it with database_jobs; stop it with database_job_cancel.
    pub job: u64,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseJobsQuery {
    /// Only this database's jobs (its id); empty: every database's.
    #[serde(default)]
    pub id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DatabaseJobCancel {
    /// The job, from database_jobs.
    pub job: u64,
}

/// Who can connect to a database host besides this computer and its linked servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DbReachMode {
    /// Nobody else (the default).
    #[default]
    Off,
    /// Computers on the local network that are on the list.
    Lan,
    /// Computers anywhere that are on the list; TLS always.
    Internet,
}

/// An address or network allowed to connect.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DbAllowEntry {
    /// An address (192.168.1.20, fd00::7) or a network (192.168.1.0/24, 2001:db8::/32).
    pub address: String,
    /// What it is: "Alex's laptop".
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DbHostReachSet {
    /// The host's id, from db_hosts_list.
    pub id: String,
    /// off, lan (computers on the local network) or internet.
    pub mode: DbReachMode,
    /// Who may connect: the whole list, replacing it. Empty: keep the current list.
    #[serde(default)]
    pub allow: Option<Vec<DbAllowEntry>>,
    /// The port other computers connect to. Empty: the current one, or the next free one
    /// from Raptr's range (33306+ for MariaDB, 34306+ for MySQL, 35432+ for PostgreSQL,
    /// 36379+ for Valkey, 39017+ for MongoDB).
    #[serde(default)]
    pub port: Option<u16>,
    /// Refuse connections that don't use TLS (the default). Always on for internet.
    #[serde(default)]
    pub require_tls: Option<bool>,
    /// For internet: forward the port on the router (UPnP) while the host runs.
    #[serde(default)]
    pub upnp: Option<bool>,
    /// Other names clients use for this computer (a DNS name pointing at it), added to
    /// the host's certificate. The whole list, replacing it.
    #[serde(default)]
    pub names: Option<Vec<String>>,
    /// Must be true to allow every address (0.0.0.0/0 or ::/0) over the internet: then
    /// anyone can try passwords. Ask the user first, with that warning.
    #[serde(default)]
    pub everyone: bool,
    /// Must be true when an AI tool lets in anything that can't connect now (a wider
    /// mode, more addresses, TLS off, UPnP). Ask the user first. Closing never needs it.
    #[serde(default)]
    pub confirm: bool,
}

/// How another computer connects to one database (without its password).
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbRemoteConnection {
    pub database: String,
    pub user: String,
    /// For apps and plugins: `postgres://…?sslmode=verify-full&sslrootcert=…`,
    /// `jdbc:mariadb://…?sslMode=verify-full`, `rediss://…`, `mongodb://…?tls=true&…`.
    pub url: String,
    /// The engine's own client, asking for the password.
    pub command: String,
}

/// A recent line in the host's activity: a refused connection, a change.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbReachNote {
    /// RFC 3339.
    pub time: String,
    pub text: String,
    pub detail: Option<String>,
}

/// A database host's setting for other computers, and how it's going.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DbHostReach {
    pub id: String,
    pub mode: DbReachMode,
    /// The port other computers connect to (0 until it's first opened).
    pub port: u16,
    pub allow: Vec<DbAllowEntry>,
    pub require_tls: bool,
    pub upnp: bool,
    pub names: Vec<String>,
    /// Raptr is listening for other computers now (only while the host runs).
    pub listening: bool,
    /// Why other computers can't connect though it's open (its port is taken, it isn't
    /// running, a firewall).
    pub problem: Option<String>,
    /// The router's answer, with UPnP.
    pub router: Option<String>,
    /// Connections refused and let through since Raptr started listening.
    pub refused: u64,
    pub passed: u64,
    /// Where other computers connect: `192.168.1.20:33306`.
    pub addresses: Vec<String>,
    /// This computer's local network, to allow: `192.168.1.0/24`.
    pub suggested: Option<String>,
    /// The host has its CA certificate (db_host_ca).
    pub has_ca: bool,
    /// The CA certificate's file name: `raptr-mariadb-ca.pem`.
    pub ca_file: String,
    pub connections: Vec<DbRemoteConnection>,
    /// Refused connections and changes, newest first.
    pub recent: Vec<DbReachNote>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DbHostReachSaved {
    /// What happened: "Saved.", "Saved. MariaDB restarted to turn TLS on."
    pub message: String,
    pub reach: DbHostReach,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DbHostCaQuery {
    /// The host's id, from db_hosts_list.
    pub id: String,
    /// Also save it to this new file on this computer (an absolute path ending in .pem
    /// or .crt). Nothing there is replaced.
    #[serde(default)]
    pub save_to: Option<String>,
}

/// A host's CA certificate: what clients on other computers check its certificate
/// against.
#[derive(Debug, Serialize, JsonSchema)]
pub struct DbHostCa {
    /// PEM.
    pub pem: String,
    /// A name to save it as: `raptr-mariadb-ca.pem`.
    pub file_name: String,
    /// Where it was saved, when asked to.
    pub saved_to: Option<String>,
}

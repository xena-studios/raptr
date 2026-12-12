//! Backups and where they're kept: a server's backups (on this computer and copied to
//! destinations), what's in one, putting files back, and the destinations themselves
//! (a folder such as an external drive or a NAS, or S3-compatible storage).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// "local" (this computer) or a destination's id.
pub type Location = String;

#[derive(Debug, Serialize, JsonSchema)]
pub struct Backup {
    /// Pass it to backup_restore.
    pub name: String,
    /// RFC 3339.
    pub created: String,
    /// The size of everything in it.
    pub size: u64,
    pub automatic: bool,
    /// How much new data it stored (compressed); the rest it shares with other backups.
    #[serde(default)]
    pub added: u64,
    /// Why Raptr made it, when it says ("Before update to build 130"), or the user's note.
    #[serde(default)]
    pub label: Option<String>,
    /// Where it is: "local" and/or destination ids. A backup only at a destination is
    /// downloaded when it's restored.
    #[serde(default)]
    pub locations: Vec<Location>,
    /// A .zip from an older version of Raptr: kept on this computer only.
    #[serde(default)]
    pub legacy: bool,
    /// The server's linked databases in it (backup_restore puts them back too), and any
    /// that were skipped, with why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub databases: Vec<super::BackupDatabase>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BackupCreate {
    /// The server's id, from list_servers.
    pub id: String,
    /// A note shown with it ("Before the end fight").
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BackupRestore {
    /// The server's id, from list_servers.
    pub id: String,
    /// The backup's name, from backups_list.
    pub name: String,
    /// Where to restore it from ("local" or a destination id); by default this computer
    /// if it's here, otherwise the first destination that has it.
    #[serde(default)]
    pub from: Option<Location>,
    /// The databases in it (ids, from backups_list) to put back too; all of them when
    /// left out, [] for none. The servers using them must be stopped.
    #[serde(default)]
    pub databases: Option<Vec<String>>,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Restored {
    pub restored: String,
    /// The databases put back too (ids).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub databases: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BackupDelete {
    /// The server's id, from list_servers.
    pub id: String,
    /// The backup's name, from backups_list.
    pub name: String,
    /// Where to delete it from ("local" and/or destination ids); everywhere by default.
    #[serde(default)]
    pub from: Option<Vec<Location>>,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BackupLabel {
    /// The server's id, from list_servers.
    pub id: String,
    /// The backup's name, from backups_list.
    pub name: String,
    /// The note; empty removes it.
    pub label: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BackupFiles {
    /// The server's id, from list_servers.
    pub id: String,
    /// The backup's name, from backups_list.
    pub name: String,
    /// A folder in the backup ("world/region"); the server's folder by default.
    #[serde(default)]
    pub path: Option<String>,
}

/// One file or folder in a backup.
#[derive(Debug, Serialize, JsonSchema)]
pub struct BackupFile {
    /// Relative to the server's folder, with `/`.
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    /// For a folder, everything in it.
    pub size: u64,
    /// For a file: whether the server's copy now differs (changed or deleted since).
    #[serde(default)]
    pub changed: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BackupRestoreFiles {
    /// The server's id, from list_servers.
    pub id: String,
    /// The backup's name, from backups_list.
    pub name: String,
    /// Files and folders to put back ("world/playerdata", "server.properties").
    pub paths: Vec<String>,
    /// Must be true: what's at those paths now goes to the server's trash. Ask first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct FilesRestored {
    /// How many of the chosen paths came back.
    pub restored: u32,
    /// What happened, in a sentence.
    pub message: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BackupCopy {
    /// The server's id, from list_servers.
    pub id: String,
    /// The backup's name, from backups_list.
    pub name: String,
    /// The destination's id, from backup_destinations_list.
    pub to: String,
}

/// A server's backups at a glance: space used, the schedule's retention, and each
/// destination's copying.
#[derive(Debug, Serialize, JsonSchema)]
pub struct BackupsOverview {
    /// Space the backups take on this computer (shared data counted once).
    pub local_bytes: u64,
    /// Free space on the disk that holds them.
    pub local_free: u64,
    /// Which automatic backups are kept on this computer.
    pub keep: Retention,
    /// The destinations this server's backups are copied to, with how that's going.
    pub copies: Vec<CopyStatus>,
    /// Automatic backups: every N hours (from the server's backup schedule); null is off.
    pub every_hours: Option<u32>,
    /// When the next automatic backup is due (RFC 3339).
    pub next: Option<String>,
    /// Backups hold dumps of the server's linked databases.
    pub include_databases: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct CopyStatus {
    /// The destination's id.
    pub destination: String,
    pub name: String,
    pub kind: DestinationKind,
    /// idle, copying, or failed.
    pub state: CopyState,
    /// While copying: bytes sent of the total to send.
    pub done: u64,
    pub total: u64,
    /// Which backups it keeps.
    pub keep: Retention,
    /// The last time everything was copied (RFC 3339).
    pub last_copied: Option<String>,
    /// Why the last copy failed.
    pub error: Option<String>,
    /// Space the server's backups take there, when known.
    pub used_bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CopyState {
    Idle,
    Copying,
    Failed,
}

/// Which automatic backups to keep (manual ones are never deleted automatically). A
/// backup stays if any rule keeps it: the newest `last`, then the newest of each of the
/// last `daily` days, `weekly` weeks and `monthly` months.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Retention {
    pub last: u32,
    #[serde(default)]
    pub daily: u32,
    #[serde(default)]
    pub weekly: u32,
    #[serde(default)]
    pub monthly: u32,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BackupSettingsSet {
    /// The server's id, from list_servers.
    pub id: String,
    /// Which automatic backups this computer keeps.
    #[serde(default)]
    pub keep: Option<Retention>,
    /// The destinations to copy every new backup to (ids); [] copies nowhere.
    #[serde(default)]
    pub copy_to: Option<Vec<String>>,
    /// Which automatic backups the destinations keep (by id; leave one out to keep its
    /// rules).
    #[serde(default)]
    pub copy_keep: Option<std::collections::BTreeMap<String, Retention>>,
    /// Whether backups hold dumps of the server's linked databases (on by default).
    #[serde(default)]
    pub include_databases: Option<bool>,
}

// Destinations -----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DestinationKind {
    /// A folder on this computer: an external drive, a synced folder, a mounted NAS.
    Folder,
    /// S3 or S3-compatible storage: AWS S3, Backblaze B2, Cloudflare R2, Wasabi, MinIO…
    S3,
}

/// A place backups are copied to. Shared by every server; each server picks which.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Destination {
    pub id: String,
    pub name: String,
    pub kind: DestinationKind,
    /// Folder: its absolute path.
    pub folder: Option<String>,
    /// S3: where (the secret key is never sent back).
    pub s3: Option<S3View>,
    /// Backups are encrypted with a password before they leave this computer.
    pub encrypted: bool,
    /// Servers that copy their backups here.
    pub servers: Vec<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct S3View {
    /// "https://s3.us-east-1.amazonaws.com", "https://<account>.r2.cloudflarestorage.com"…
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    /// A folder inside the bucket ("raptr"); backups go under it.
    pub prefix: String,
    pub access_key_id: String,
    /// Path-style URLs (MinIO and some others need them).
    pub path_style: bool,
}

/// A destination to make, change or test.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DestinationInput {
    /// Leave out to make a new one.
    #[serde(default)]
    pub id: Option<String>,
    /// What to call it ("External drive", "Backblaze").
    pub name: String,
    /// folder or s3.
    pub kind: DestinationKind,
    /// Folder: an absolute path.
    #[serde(default)]
    pub folder: Option<String>,
    /// S3: where, and the keys to get in.
    #[serde(default)]
    pub s3: Option<S3Input>,
    /// A password to encrypt backups with (new destinations only; it can't change
    /// later). Without it, nobody can restore them: keep it safe.
    #[serde(default)]
    pub password: Option<String>,
    /// Must be true when an AI tool calls this. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct S3Input {
    /// The service's URL: "https://s3.us-east-1.amazonaws.com",
    /// "https://s3.us-west-004.backblazeb2.com", "https://<account>.r2.cloudflarestorage.com".
    pub endpoint: String,
    /// The region ("us-east-1"; "auto" for Cloudflare R2). Worked out from the endpoint
    /// when left out.
    #[serde(default)]
    pub region: Option<String>,
    /// The bucket's name.
    pub bucket: String,
    /// A folder inside the bucket for Raptr's backups ("raptr" by default).
    #[serde(default)]
    pub prefix: Option<String>,
    /// The access key's id (AWS: access key ID; B2: keyID; R2: Access Key ID).
    pub access_key_id: String,
    /// Leave out when changing a destination to keep the saved one.
    #[serde(default)]
    pub secret_access_key: Option<String>,
    /// Path-style URLs (MinIO and some others need them).
    #[serde(default)]
    pub path_style: Option<bool>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct DestinationTest {
    /// Whether Raptr could write, read and delete a test file there.
    pub ok: bool,
    /// What happened, in a sentence (how to fix it, when it didn't work).
    pub message: String,
    /// Backups from this or another Raptr already there, by server id (to restore on a
    /// new computer).
    #[serde(default)]
    pub found: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DestinationDelete {
    /// The destination's id.
    pub id: String,
    /// Also delete every backup stored there.
    #[serde(default)]
    pub delete_backups: bool,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

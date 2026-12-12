//! The parameters and results of the blueprint methods: linking a server to a
//! blueprint in Git, previewing and running a sync, and its secrets.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlueprintRepo {
    /// A Git address (https://github.com/owner/repo, owner/repo, git@…) or a folder on
    /// this computer.
    pub repo: String,
    /// The branch, tag or commit; empty: the repo's default branch.
    #[serde(default)]
    pub r#ref: Option<String>,
    /// Where raptr-blueprint.toml is in the repo, when it isn't at the top, in server/ or
    /// in deploy/.
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct BlueprintServers {
    /// The blueprint's servers, by name.
    pub servers: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlueprintLinkParams {
    /// The server's id, from list_servers.
    pub id: String,
    /// A Git address (https://github.com/owner/repo, owner/repo, git@…) or a folder on
    /// this computer.
    pub repo: String,
    /// The branch, tag or commit; empty: the repo's default branch.
    #[serde(default)]
    pub r#ref: Option<String>,
    /// Where raptr-blueprint.toml is in the repo, when it isn't found by itself.
    #[serde(default)]
    pub path: Option<String>,
    /// Which of the blueprint's servers this server is (from blueprint_servers).
    pub server: String,
    /// Sync before every start.
    #[serde(default)]
    pub sync_before_start: bool,
    /// Must be true when an AI tool calls this. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

/// A server's link to its blueprint.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct BlueprintStatus {
    /// Not linked: everything else is empty.
    pub linked: bool,
    pub repo: Option<String>,
    pub r#ref: Option<String>,
    pub path: Option<String>,
    pub server: Option<String>,
    pub sync_before_start: bool,
    /// A sync asked for while it ran, done at its next start.
    pub sync_at_next_start: bool,
    /// The last sync's commit, its first line and when.
    pub synced: Option<BlueprintSynced>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct BlueprintSynced {
    pub commit: String,
    pub subject: String,
    /// RFC 3339.
    pub at: String,
}

/// One line of a sync's preview.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct BlueprintChange {
    /// The file, relative to the server's folder.
    pub path: String,
    /// "add", "update", "remove", or "changed_on_server" (kept unless taken).
    pub change: String,
    /// "copy", "merge", "seed", "template", "plugin" or "remove".
    pub from: String,
    /// For plugins: its name in the blueprint and its version.
    pub plugin: Option<String>,
    pub version: Option<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct BlueprintSecret {
    pub name: String,
    /// The question to ask for it.
    pub ask: Option<String>,
    pub optional: bool,
    /// Raptr makes it.
    pub generate: bool,
    /// It has a value.
    pub set: bool,
}

/// What a sync would do now.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct BlueprintPreview {
    /// The commit a sync would use (a folder on this computer: its commit, "+ changes"
    /// when it has uncommitted ones).
    pub commit: String,
    pub subject: String,
    /// The last synced commit.
    pub synced: Option<String>,
    pub changes: Vec<BlueprintChange>,
    pub notes: Vec<String>,
    pub secrets: Vec<BlueprintSecret>,
    /// The server's settings the blueprint changes, in words.
    pub settings: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlueprintSync {
    /// The server's id, from list_servers.
    pub id: String,
    /// Files changed on the server since the last sync to replace anyway.
    #[serde(default)]
    pub take: Vec<String>,
    /// While it runs: stop it, sync, start it and check it started (put back as it was
    /// if not). Without, a running server syncs at its next start.
    #[serde(default)]
    pub restart: bool,
    /// Must be true when an AI tool calls this. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct BlueprintSyncResult {
    pub commit: String,
    /// Files written or removed.
    pub changed: u32,
    /// It was restarted and passed its check.
    pub checked: bool,
    pub message: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlueprintSecretSet {
    /// The server's id, from list_servers.
    pub id: String,
    /// The secret's name in the blueprint (DB_PASSWORD).
    pub name: String,
    /// Empty clears it.
    pub value: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlueprintSettings {
    /// The server's id, from list_servers.
    pub id: String,
    /// Sync before every start.
    pub sync_before_start: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlueprintSave {
    /// The server's id, from list_servers.
    pub id: String,
    /// A new (or empty) folder on this computer to write the blueprint in.
    pub folder: String,
    /// Have the server follow the new blueprint, with its secrets kept in Raptr.
    #[serde(default)]
    pub link: bool,
    /// Must be true when an AI tool calls this. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct BlueprintSaved {
    /// The blueprint file written.
    pub file: String,
    /// The server's name in the blueprint.
    pub server: String,
    /// Config files kept (".tmpl" when secrets were taken out).
    pub files: Vec<String>,
    /// Plugins found on Modrinth and pinned in the lock ("viaversion 5.12.3").
    pub plugins: Vec<String>,
    /// Jars nobody publishes, copied into the blueprint's jars/ folder.
    pub jars: Vec<String>,
    /// Secrets taken out, by name and where they were.
    pub secrets: Vec<String>,
    /// The server now follows it.
    pub linked: bool,
}

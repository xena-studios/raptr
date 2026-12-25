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
    /// Its plugins, by name: jars, which are code that runs wherever its servers run.
    pub plugins: Vec<String>,
    /// Its servers whose egg comes from the repo.
    pub repo_eggs: Vec<String>,
    /// Some of its servers type console commands once (`once`).
    pub once: bool,
    /// It's a folder on this computer (likely the user's own).
    pub local: bool,
    /// A container engine answers here: a blueprint the user doesn't trust runs its
    /// servers in containers. Without one, making its servers needs trusted.
    pub containers: bool,
    /// Its profiles, by name (local, production): what differs on some machines
    /// (memory, heap, JVM flags, variables, port). Pass one as profile when linking or
    /// making its servers; empty when it has none.
    pub profiles: Vec<String>,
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
    /// Sync before every start. Only for a trusted blueprint: it skips the preview.
    #[serde(default)]
    pub sync_before_start: bool,
    /// The user trusts this blueprint (theirs, or from someone they trust): it may sync
    /// into a server that runs on this computer, where its plugins run as the user.
    /// Only ever the user's own choice; never set it for them.
    #[serde(default)]
    pub trusted: bool,
    /// One of the blueprint's profiles (from blueprint_servers), for what differs on
    /// this machine; empty: the blueprint as written.
    #[serde(default)]
    pub profile: Option<String>,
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
    /// Pinned to this commit; otherwise it follows its branch.
    pub pinned: Option<String>,
    /// What happens when its branch gets new commits.
    pub auto: BlueprintAuto,
    /// The newest commit on its branch when Raptr last looked (every 10 minutes).
    pub latest: Option<String>,
    /// Its branch has a commit it hasn't synced.
    pub behind: bool,
    /// Dev mode: plugins come from your own builds, and changes sync by themselves.
    pub dev: bool,
    /// The user trusts the blueprint: it may sync into a server on this computer, and
    /// sync new commits by itself.
    pub trusted: bool,
    /// The blueprint's profile it uses, for what differs on this machine.
    pub profile: Option<String>,
    /// Why its repo couldn't be read when Raptr last looked (a GitHub sign-in that
    /// expired, for one), and what to do about it.
    pub problem: Option<String>,
    /// The blueprint's databases this server uses, as of its last sync.
    pub databases: Vec<BlueprintDatabase>,
}

/// One of the blueprint's databases a linked server uses.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct BlueprintDatabase {
    /// Its label in the blueprint and on the server (`luckperms`).
    pub label: String,
    /// The database's id (`mariadb/anchoredsmp_luckperms`), as databases_list has it.
    pub database: String,
    /// Its name in its host.
    pub name: String,
    /// "MariaDB".
    pub engine: String,
    /// Plugins set up to use it on this server.
    pub plugins: Vec<String>,
    /// The other servers here using it.
    pub shared_with: Vec<String>,
}

/// What a linked server does when its branch gets new commits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BlueprintAuto {
    /// Nothing: it syncs only when asked.
    Off,
    /// Say there are changes.
    Notify,
    /// Sync at its next start.
    NextStart,
}

impl From<crate::model::AutoSync> for BlueprintAuto {
    fn from(a: crate::model::AutoSync) -> Self {
        match a {
            crate::model::AutoSync::Off => BlueprintAuto::Off,
            crate::model::AutoSync::Notify => BlueprintAuto::Notify,
            crate::model::AutoSync::NextStart => BlueprintAuto::NextStart,
        }
    }
}

impl From<BlueprintAuto> for crate::model::AutoSync {
    fn from(a: BlueprintAuto) -> Self {
        match a {
            BlueprintAuto::Off => crate::model::AutoSync::Off,
            BlueprintAuto::Notify => crate::model::AutoSync::Notify,
            BlueprintAuto::NextStart => crate::model::AutoSync::NextStart,
        }
    }
}

/// One sync of a linked server.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct BlueprintRelease {
    pub commit: String,
    pub subject: String,
    /// RFC 3339.
    pub at: String,
    /// Files written or removed.
    pub changed: u32,
    /// It synced (and, when restarted, started). A failed one was undone.
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlueprintPin {
    /// The server's id, from list_servers.
    pub id: String,
    /// The commit to pin it to (from blueprint_releases); empty or missing: follow its
    /// branch again.
    #[serde(default)]
    pub commit: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlueprintPromote {
    /// The server to pin.
    pub id: String,
    /// The server (following the same blueprint) whose last good sync it gets.
    pub from: String,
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
    /// The commit a sync would use (a folder on this computer: its checked-out commit,
    /// though its files are read as they are, uncommitted changes included).
    pub commit: String,
    pub subject: String,
    /// The last synced commit.
    pub synced: Option<String>,
    pub changes: Vec<BlueprintChange>,
    pub notes: Vec<String>,
    pub secrets: Vec<BlueprintSecret>,
    /// The server's settings the blueprint changes, in words.
    pub settings: Vec<String>,
    /// Databases a sync makes, links, sets plugins up for and unlinks (never deletes).
    pub databases: Vec<BlueprintDbChange>,
    /// Console commands the server runs once after this sync (new or changed since
    /// they last ran).
    pub once: Vec<String>,
    /// The user trusts the blueprint.
    pub trusted: bool,
    /// The server runs on this computer, not in a container: the blueprint's jars and
    /// plugins run as the user. Untrusted, it can't sync until it's trusted.
    pub runs_here: bool,
    /// The blueprint's profiles, by name: what blueprint_settings' profile can be.
    pub profiles: Vec<String>,
}

/// One database change of a sync.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct BlueprintDbChange {
    /// The database's label in the blueprint (`luckperms`).
    pub label: String,
    /// "make" (made once, shared by the blueprint's servers), "link", "keep" (the
    /// server's own becomes the blueprint's), "plugin" (a plugin set up to use it) or
    /// "unlink" (it left the blueprint; it stays).
    pub kind: String,
    /// In words.
    pub text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlueprintSync {
    /// The server's id, from list_servers.
    pub id: String,
    /// The commit blueprint_preview showed: exactly that one syncs, even when it waits for
    /// the next start. Without it, the newest now.
    #[serde(default)]
    pub commit: Option<String>,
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
    /// Sync before every start. Only for a trusted blueprint: it skips the preview.
    #[serde(default)]
    pub sync_before_start: Option<bool>,
    /// What happens when its branch gets new commits (next_start only when trusted).
    #[serde(default)]
    pub auto: Option<BlueprintAuto>,
    /// The blueprint's profile it uses from its next sync on (from blueprint_servers);
    /// "" for the blueprint as written. Left out: unchanged.
    #[serde(default)]
    pub profile: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlueprintTrust {
    /// The server's id, from list_servers.
    pub id: String,
    /// Trust its blueprint, or stop trusting it. Only ever the user's own choice.
    pub trusted: bool,
    /// Must be true when an AI tool calls this. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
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
    /// Keep only the settings changed from the defaults (slower: Raptr starts a
    /// throwaway copy of the same server type once to compare with).
    #[serde(default)]
    pub overlays: bool,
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
    /// Jars nobody publishes: left out, for the user to add (commit one and name it
    /// with path, or give a url with its sha512).
    pub jars: Vec<String>,
    /// Secrets taken out, by name and where they were.
    pub secrets: Vec<String>,
    /// Config files left out because Raptr couldn't read them to take secrets out (JSON
    /// or XML it couldn't parse): add them yourself, without their secrets.
    pub left_out: Vec<String>,
    /// The server now follows it.
    pub linked: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlueprintCreate {
    /// A Git address (https://github.com/owner/repo, owner/repo, git@…) or a folder on
    /// this computer.
    pub repo: String,
    /// The branch, tag or commit; empty: the repo's default branch.
    #[serde(default)]
    pub r#ref: Option<String>,
    /// Where raptr-blueprint.toml is in the repo, when it isn't found by itself.
    #[serde(default)]
    pub path: Option<String>,
    /// Which of its servers to make (from blueprint_servers); empty: all of them.
    #[serde(default)]
    pub servers: Vec<String>,
    /// The user read and accepted the servers' EULAs (Minecraft's).
    #[serde(default)]
    pub accept_eula: bool,
    /// The user trusts this blueprint: its servers run as their server types prefer
    /// (on this computer, usually). Otherwise they run in containers, and with no
    /// container engine here, nothing is made. Only ever the user's own choice.
    #[serde(default)]
    pub trusted: bool,
    /// One of the blueprint's profiles (from blueprint_servers), used by every server
    /// made, for what differs on this machine; empty: the blueprint as written.
    #[serde(default)]
    pub profile: Option<String>,
    /// Must be true when an AI tool calls this. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct BlueprintCreated {
    /// The new servers' ids, in start order.
    pub ids: Vec<String>,
}

/// One server of a network.
#[derive(Debug, Serialize, JsonSchema)]
pub struct BlueprintPeer {
    pub id: String,
    /// Its name in the blueprint.
    pub server: String,
    /// Its name in Raptr.
    pub name: String,
    pub state: super::State,
}

#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NetworkPower {
    Start,
    Stop,
    Restart,
    Sync,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlueprintNetworkPower {
    /// Any server of the network.
    pub id: String,
    /// start, stop, restart, or sync (each from the blueprint, restarting the running ones).
    pub action: NetworkPower,
    /// Must be true when an AI tool calls this. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlueprintDev {
    /// The server's id, from list_servers.
    pub id: String,
    /// Dev mode on (a blueprint in a folder on this computer only).
    pub on: bool,
}

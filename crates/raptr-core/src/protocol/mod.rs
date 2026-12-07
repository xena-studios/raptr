//! Raptr's control protocol: every method's parameters and result as Rust types, and the
//! table of methods. It's the one contract the desktop app, the `raptr` command, `raptr
//! mcp` and (later) Raptr Cloud share: the control socket checks requests against these
//! types, `raptr mcp` builds its tools from their JSON Schema (field docs become tool
//! descriptions), and the TypeScript client is generated from the same schema.
//!
//! JSON-RPC 2.0, one object per line. Bump [`VERSION`] when a change would break a
//! client that knows the old shape.

mod types;

use schemars::JsonSchema;
use schemars::generate::{Contract, SchemaSettings};
use serde_json::Value;

pub use types::*;

/// The protocol's version, in `hello`. Clients that know an older one are told to update.
pub const VERSION: u32 = 1;

/// One method: its name, what it does (the MCP tool description), and its schemas.
pub struct Method {
    pub name: &'static str,
    pub description: &'static str,
    /// Offered to AI tools by `raptr mcp`.
    pub tool: bool,
    /// Changes nothing, so calling it twice is harmless.
    pub read_only: bool,
    /// Needs `"confirm": true`: the caller must ask the user first.
    pub destructive: bool,
    params: fn() -> Value,
    result: fn() -> Value,
}

impl Method {
    /// The JSON Schema of its parameters (self-contained: no `$ref`s).
    pub fn params_schema(&self) -> Value {
        (self.params)()
    }

    /// The JSON Schema of its result.
    pub fn result_schema(&self) -> Value {
        (self.result)()
    }
}

/// A self-contained JSON Schema for `T` as it's read (parameters), with sub-schemas
/// inlined, as MCP tools want.
pub fn schema_of<T: JsonSchema>() -> Value {
    schema_with::<T>(Contract::Deserialize)
}

/// A self-contained JSON Schema for `T` as it's written (results and events): fields left
/// out when empty aren't required.
pub fn output_schema_of<T: JsonSchema>() -> Value {
    schema_with::<T>(Contract::Serialize)
}

fn schema_with<T: JsonSchema>(contract: Contract) -> Value {
    let generator = SchemaSettings::draft2020_12()
        .with(|s| {
            s.inline_subschemas = true;
            s.contract = contract;
        })
        .into_generator();
    let mut schema =
        serde_json::to_value(generator.into_root_schema_for::<T>()).expect("schemas serialize");
    if let Some(object) = schema.as_object_mut() {
        object.remove("$schema");
        object.remove("title");
    }
    schema
}

const fn method<P: JsonSchema, R: JsonSchema>(
    name: &'static str,
    description: &'static str,
) -> Method {
    Method {
        name,
        description,
        tool: true,
        read_only: false,
        destructive: false,
        params: schema_of::<P>,
        result: output_schema_of::<R>,
    }
}

impl Method {
    const fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }

    const fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    const fn not_a_tool(mut self) -> Self {
        self.tool = false;
        self
    }
}

/// Every method, in the order tools are listed.
pub static METHODS: &[Method] = &[
    method::<NoParams, Hello>(
        "hello",
        "Who's answering: Raptr's version, the protocol version, whether it has a window, and every method.",
    )
    .read_only()
    .not_a_tool(),
    method::<NoParams, Shown>("show_window", "Bring the Raptr window forward.").not_a_tool(),
    method::<NoParams, Vec<ServerSummary>>(
        "list_servers",
        "List the game servers in Raptr: id, game, version, state (running, stopped, starting, crashed, installing…), port and players.",
    )
    .read_only(),
    method::<ServerId, ServerDetails>(
        "server_status",
        "One server in detail: state, last error and (after a crash or failed install) a diagnosis in plain words with a suggested fix, players (with names), port and the address to join, memory and CPU, folder, and which add-on kinds it takes.",
    )
    .read_only(),
    method::<EggsSearch, EggsFound>(
        "eggs_search",
        "Search every kind of server Raptr can make: the egg library (games and apps, e.g. \"paper\", \"valheim\", \"redis\", \"teamspeak\", \"minecraft proxy\") and eggs the user imported. Each entry has its egg id, category, how it runs here (\"runs\": native on this computer and/or container), whether this computer's CPU can run it, its EULA and its settings (variables), plus matching presets (ready-made Minecraft setups such as \"Survival with friends\"). Pass an entry's egg to create_server, or a preset's id as \"preset\".",
    )
    .read_only(),
    method::<VersionsQuery, Vec<GameVersion>>(
        "versions",
        "Game versions an egg that runs on this computer offers (Paper, Fabric, Forge, Vanilla, …), newest first; stable only unless include_unstable.",
    )
    .read_only(),
    method::<CreateServer, Created>(
        "create_server",
        "Make a new server from an egg (or a preset) and start installing it (downloads happen in the background). Returns its id. Poll server_status until it's \"stopped\" (installed) or \"install_failed\". If it has a EULA, show it to the user and only pass accept_eula when they agree.",
    ),
    method::<ImportServer, ImportStarted>(
        "import_server",
        "Bring an existing server into Raptr: a server folder on this computer, or a .zip/.tar.gz of one (a Pterodactyl backup, a Raptr export). Raptr detects the type (Paper, Purpur, Spigot, Fabric, Forge, NeoForge, Vanilla, Velocity, Bedrock; other jars run as a custom Java server) and version, copies the files in (never moving the original) with its worlds, plugins, mods and settings, then installs. If it has a EULA, show it to the user and only pass accept_eula when they agree.",
    ),
    method::<EggImport, EggImported>(
        "egg_import",
        "Import an egg so servers can be made from it: a Pterodactyl or Pelican egg (PTDL_v1/PTDL_v2, JSON or YAML) or a Raptr egg folder, from a path on this computer or an https URL. Returns its egg id for create_server and anything that couldn't be translated.",
    ),
    method::<EggExport, EggExported>(
        "egg_export",
        "An egg as Pterodactyl egg JSON (PTDL_v2), which imports into a Pterodactyl or Pelican panel. Raptr's own features ride along in an x-raptr key unless plain.",
    )
    .read_only(),
    method::<Confirmed, Deleted>(
        "delete_server",
        "Delete a stopped server and its whole folder, worlds included. Backups are kept. Destructive: ask the user first.",
    )
    .destructive(),
    method::<ServerId, ServerSummary>(
        "start",
        "Start a server. It goes to \"starting\", then \"running\" when ready; poll server_status and read console_tail.",
    ),
    method::<ServerId, ServerSummary>(
        "stop",
        "Stop a server gracefully (saves the world). It's killed if it hasn't exited in 30 seconds.",
    ),
    method::<ServerId, ServerSummary>(
        "restart",
        "Stop a server gracefully, then start it again.",
    ),
    method::<ServerId, ServerSummary>(
        "kill",
        "End a server's process right away. Unsaved changes are lost; use stop unless it's stuck.",
    ),
    method::<SendCommand, Sent>(
        "send_command",
        "Type a command into a running server's console (e.g. \"say hi\", \"op Steve\", \"whitelist add Alex\"). Read the answer with console_tail, passing the returned cursor as since.",
    ),
    method::<ConsoleTail, ConsoleLines>(
        "console_tail",
        "Recent console output of a server. Without since: the last N lines. With since (a cursor from an earlier call): only newer lines. Returns a cursor to pass next time.",
    )
    .read_only(),
    method::<ListFiles, Vec<FileEntry>>(
        "list_files",
        "List a folder in a server's files. Paths are relative to the server's folder.",
    )
    .read_only(),
    method::<ReadFile, FileText>(
        "read_file",
        "Read a text file in a server's folder (up to 1 MB), e.g. server.properties or logs/latest.log.",
    )
    .read_only(),
    method::<WriteFile, Written>(
        "write_file",
        "Write a text file in a server's folder (replacing it). Config changes apply on the next start. Stop the server before editing world files.",
    ),
    method::<DeleteFile, Trashed>(
        "delete_file",
        "Move a file or folder in a server's folder to its trash (restorable for 7 days). Ask the user first.",
    )
    .destructive(),
    method::<AddonsSearch, Vec<AddonHit>>(
        "addons_search",
        "Search Modrinth for plugins, mods or datapacks that fit a server's game version and loader.",
    )
    .read_only(),
    method::<AddonsInstall, AddonsInstalled>(
        "addons_install",
        "Install an add-on from Modrinth (and what it requires) into a server. Loads on the next start.",
    ),
    method::<AddonsList, Vec<InstalledAddon>>(
        "addons_list",
        "The add-ons installed in a server, as Modrinth knows them, optionally with available updates.",
    )
    .read_only(),
    method::<ServerId, Vec<Backup>>("backups_list", "A server's backups, newest first.")
        .read_only(),
    method::<ServerId, Backup>(
        "backup_create",
        "Back a server up now. A running Minecraft server keeps running while it's copied.",
    ),
    method::<BackupRestore, Restored>(
        "backup_restore",
        "Replace a stopped server's files with a backup (the current files are backed up first). Destructive: ask the user first.",
    )
    .destructive(),
    method::<UpdateCheck, UpdateCheckResult>(
        "update_check",
        "Whether a newer build of the server's game version is out (Paper/Purpur/Folia/Velocity builds, Fabric loader, Forge/NeoForge, Bedrock), and whether a newer game version exists (reported only: changing version is the user's call). Cached for a few hours unless force is true.",
    )
    .read_only(),
    method::<ServerId, UpdateStarted>(
        "update_server",
        "Safely update the server to the newest build of its game version: warns players and stops it, backs up, installs, starts it and watches it for a minute, rolling back to the backup automatically if it doesn't run. Not destructive, so no confirm. Returns at once; follow with console_tail and server_status.",
    ),
    method::<NoParams, SettingsView>("settings_get", "Raptr's app settings and data folder.")
        .read_only(),
    method::<ServerId, crate::minecraft::players::PlayerLists>(
        "players_list",
        "A Minecraft server's players: who's online, whether the whitelist is on, and the whitelist, operators and bans (Bedrock: the allowlist).",
    )
    .read_only(),
    method::<PlayerAction, crate::minecraft::players::Reply>(
        "player_action",
        "Change a Minecraft player's access: kick, ban, unban, op, deop, whitelist_add, whitelist_remove, or whitelist_on/whitelist_off (no player). Uses console commands while the server runs and edits its files while it's stopped. Returns outcome (done, unchanged, failed, sent) and the server's message. Bedrock: allowlist and kick only.",
    ),
    method::<ServerId, crate::server::worlds::Worlds>(
        "worlds_list",
        "A Minecraft server's worlds (folders with level.dat): name, folders, size, last played, which one is active, and the seed set for new worlds.",
    )
    .read_only(),
    method::<WorldSwitch, WorldSwitched>(
        "world_switch",
        "Make another world the one a stopped Minecraft server plays (sets level-name). Takes effect at the next start.",
    ),
    method::<WorldReset, WorldWasReset>(
        "world_reset",
        "Back up a stopped Minecraft server, then delete a world so a new one is made at the next start. Destructive: ask the user first.",
    )
    .destructive(),
    method::<Subscribe, Subscribed>(
        "subscribe",
        "Receive the engine's events on this connection from now on (state changes, console lines, stats, players, jobs, backups, diagnoses), as JSON-RPC notifications named \"event\". Console lines and stats may be dropped when the client falls behind (a \"lagged\" event says so); nothing else is.",
    )
    .read_only()
    .not_a_tool(),
    method::<WorldSeed, SeedSet>(
        "world_seed",
        "Set the seed (level-seed) for worlds made from now on; existing worlds don't change. Empty for random.",
    ),
];

/// A method by name.
pub fn method_named(name: &str) -> Option<&'static Method> {
    METHODS.iter().find(|m| m.name == name)
}

/// The whole protocol as one JSON document: every method with its parameter and result
/// schemas, and the events subscribers receive. The TypeScript client is generated from
/// it.
pub fn document() -> Value {
    let methods: serde_json::Map<String, Value> = METHODS
        .iter()
        .map(|m| {
            (
                m.name.to_string(),
                serde_json::json!({
                    "description": m.description,
                    "readOnly": m.read_only,
                    "destructive": m.destructive,
                    "params": m.params_schema(),
                    "result": m.result_schema(),
                }),
            )
        })
        .collect();
    serde_json::json!({ "version": VERSION, "methods": methods, "event": output_schema_of::<Event>() })
}

#[cfg(test)]
mod tests;

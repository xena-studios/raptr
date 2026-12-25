//! Raptr's control protocol: every method's parameters and result as Rust types, and the
//! table of methods. It's the one contract the desktop app, the `raptr` command, `raptr
//! mcp` and (later) Raptr Cloud share: the control socket checks requests against these
//! types, `raptr mcp` builds its tools from their JSON Schema (field docs become tool
//! descriptions), and the TypeScript client is generated from the same schema.
//!
//! JSON-RPC 2.0, one object per line. Bump [`VERSION`] when a change would break a
//! client that knows the old shape.

mod app;
mod backups;
mod blueprints;
mod database_browser;
mod databases;
mod db_health;
mod github;
mod link;
mod machines;
mod manage;
mod modpacks;
mod mods;
mod network;
mod tool_groups;
mod types;

use schemars::JsonSchema;
use schemars::generate::{Contract, SchemaSettings};
use serde_json::Value;

pub use app::*;
pub use backups::*;
pub use blueprints::*;
pub use database_browser::*;
pub use databases::*;
pub use db_health::*;
pub use github::*;
pub use link::*;
pub use machines::*;
pub use manage::*;
pub use modpacks::*;
pub use mods::*;
pub use network::*;
pub use tool_groups::*;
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
    /// Can run code on this computer, open a server to the internet or send data
    /// away: AI tools must ask the user and pass `"confirm": true` (the app's own
    /// buttons needn't).
    pub ask_first: bool,
    /// Needs `"confirm": true` for some calls only (its description and its `confirm`
    /// parameter say which); everyday calls go through without it.
    pub asks_sometimes: bool,
    /// What a caller must be allowed to do to call it (decision 0005's permissions).
    /// Every method names one; a test checks.
    pub permission: Option<Permission>,
    /// Needs the computer the person is sitting at: it opens an app or a window there,
    /// or reads or writes a path on it. Apps hide these for a machine reached over the
    /// network (or use the upload methods instead of a path).
    pub local_only: bool,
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
        ask_first: false,
        asks_sometimes: false,
        permission: None,
        local_only: false,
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

    const fn ask_first(mut self) -> Self {
        self.ask_first = true;
        self
    }

    const fn asks_sometimes(mut self) -> Self {
        self.asks_sometimes = true;
        self
    }

    const fn not_a_tool(mut self) -> Self {
        self.tool = false;
        self
    }

    const fn needs(mut self, permission: Permission) -> Self {
        self.permission = Some(permission);
        self
    }

    const fn local_only(mut self) -> Self {
        self.local_only = true;
        self
    }

    /// The permission it needs ([`Permission::Admin`] if one were ever missing, which a
    /// test rules out).
    pub fn needs_permission(&self) -> Permission {
        self.permission.unwrap_or(Permission::Admin)
    }
}

/// What a caller may do: decision 0005's per-server permissions, plus `admin` for
/// what belongs to the whole app (its settings, eggs, databases, machines).
///
/// Granting these to someone else (steps 2 and 3): `files.write`, `addons` and
/// `settings` amount to running code on the machine as its user (a plugin, a changed
/// start command or JVM flag is code), so give them only to people trusted that far.
/// Anything that reads or writes a path outside a server's folder (files_import,
/// files_export), or decides what code a blueprint may bring in (blueprint_dev,
/// blueprint_trust), is `admin`.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
    JsonSchema,
)]
pub enum Permission {
    #[serde(rename = "status")]
    Status,
    #[serde(rename = "console.read")]
    ConsoleRead,
    #[serde(rename = "console.send")]
    ConsoleSend,
    #[serde(rename = "power")]
    Power,
    #[serde(rename = "kill")]
    Kill,
    #[serde(rename = "files.read")]
    FilesRead,
    #[serde(rename = "files.write")]
    FilesWrite,
    #[serde(rename = "backups")]
    Backups,
    #[serde(rename = "backups.restore")]
    BackupsRestore,
    #[serde(rename = "addons")]
    Addons,
    #[serde(rename = "settings")]
    Settings,
    #[serde(rename = "delete")]
    Delete,
    #[serde(rename = "admin")]
    Admin,
}

impl Permission {
    pub const ALL: [Permission; 13] = [
        Permission::Status,
        Permission::ConsoleRead,
        Permission::ConsoleSend,
        Permission::Power,
        Permission::Kill,
        Permission::FilesRead,
        Permission::FilesWrite,
        Permission::Backups,
        Permission::BackupsRestore,
        Permission::Addons,
        Permission::Settings,
        Permission::Delete,
        Permission::Admin,
    ];

    /// Its name on the wire, e.g. `files.read`.
    pub const fn name(self) -> &'static str {
        match self {
            Permission::Status => "status",
            Permission::ConsoleRead => "console.read",
            Permission::ConsoleSend => "console.send",
            Permission::Power => "power",
            Permission::Kill => "kill",
            Permission::FilesRead => "files.read",
            Permission::FilesWrite => "files.write",
            Permission::Backups => "backups",
            Permission::BackupsRestore => "backups.restore",
            Permission::Addons => "addons",
            Permission::Settings => "settings",
            Permission::Delete => "delete",
            Permission::Admin => "admin",
        }
    }
}

/// Every method, in the order tools are listed.
pub static METHODS: &[Method] = &[
    method::<NoParams, Hello>(
        "hello",
        "Who's answering: Raptr's version, the protocol version, whether it has a window, and every method.",
    )
    .read_only()
    .not_a_tool()
    .needs(Permission::Status),
    method::<NoParams, Shown>("show_window", "Bring the Raptr window forward.").not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<NoParams, HandedOff>(
        "handoff",
        "A guest engine (hello's guest) stops its servers, notes them to start again, and exits, so the Raptr app can own the data folder. Other engines refuse.",
    )
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<NoParams, Vec<ServerSummary>>(
        "list_servers",
        "List the game servers in Raptr: id, game, version, state (running, stopped, starting, crashed, installing…), port and players.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<ServerId, ServerDetails>(
        "server_status",
        "One server in detail: state, last error and (after a crash or failed install) a diagnosis in plain words with a suggested fix, players (with names), port and the address to join, memory and CPU, folder, and which add-on kinds it takes.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<EggsSearch, EggsFound>(
        "eggs_search",
        "Search every kind of server Raptr can make: the egg library (games and apps, e.g. \"paper\", \"valheim\", \"redis\", \"teamspeak\", \"minecraft proxy\") and eggs the user imported. Each entry has its egg id, category, how it runs here (\"runs\": native on this computer and/or container), whether this computer's CPU can run it, its EULA and its settings (variables), plus matching presets (ready-made Minecraft setups such as \"Survival with friends\"). Pass an entry's egg to create_server, or a preset's id as \"preset\".",
    )
    .read_only()
    .needs(Permission::Status),
    method::<VersionsQuery, Vec<GameVersion>>(
        "versions",
        "Game versions an egg that runs on this computer offers (Paper, Fabric, Forge, Vanilla, …), newest first; stable only unless include_unstable.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<CreateServer, Created>(
        "create_server",
        "Make a new server from an egg (or a preset) and start installing it (downloads happen in the background). Returns its id. Poll server_status until it's \"stopped\" (installed) or \"install_failed\". If it has a EULA, show it to the user and only pass accept_eula when they agree. An imported egg that runs on this computer needs confirm: the call fails saying what it runs; show the user first.",
    )
    .asks_sometimes()
    .needs(Permission::Admin),
    method::<ImportServer, ImportStarted>(
        "import_server",
        "Bring an existing server into Raptr: a server folder on this computer, or a .zip/.tar.gz of one (a Pterodactyl backup, a Raptr export). Raptr detects the type (Paper, Purpur, Spigot, Fabric, Forge, NeoForge, Vanilla, Velocity, Bedrock; other jars run as a custom Java server; Steam games by their Steam app, Terraria, tModLoader, tShock and Factorio, made from their eggs) and version, copies the files in (never moving the original) with its worlds, plugins, mods and settings, then installs. If it has a EULA, show it to the user and only pass accept_eula when they agree. Its files can run on this computer: ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Admin)
    .local_only(),
    method::<ModpacksSearch, Vec<ModpackHit>>(
        "modpacks_search",
        "Search Modrinth for Minecraft modpacks that run on Fabric, Forge or NeoForge (Quilt packs aren't supported). Then modpack_versions for a pack's versions.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<ModpackVersionsQuery, Vec<ModpackVersion>>(
        "modpack_versions",
        "A modpack's versions that Raptr can run, newest first, with the Minecraft versions and loaders each is for. Then modpack_plan or modpack_create with a version's id.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<ModpackSource, ModpackPlan>(
        "modpack_plan",
        "What making a server from a modpack version (or a .mrpack file) takes, before anything is made: its loader and version, Minecraft version, suggested memory, and how many files the server downloads. Downloads the pack into Raptr's cache.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<ModpackCreate, Created>(
        "modpack_create",
        "Make a Minecraft server from a Modrinth modpack version (or a .mrpack file): the right loader, every server-side mod and the pack's settings. Returns its id at once; it installs in the background (console_tail shows the files arriving). Poll server_status until it's \"stopped\" or \"install_failed\". Show the user the Minecraft EULA and only pass accept_eula when they agree. With path, a pack file can carry mods of its own: ask the user first and pass confirm.",
    )
    .asks_sometimes()
    .needs(Permission::Admin),
    method::<EggImport, EggImported>(
        "egg_import",
        "Import an egg so servers can be made from it: a Pterodactyl or Pelican egg (PTDL_v1/PTDL_v2, JSON or YAML) or a Raptr egg folder, from a path on this computer or an https URL. Returns its egg id for create_server and anything that couldn't be translated. An egg can run commands on this computer: ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Admin)
    .local_only(),
    method::<EggExport, EggExported>(
        "egg_export",
        "An egg as Pterodactyl egg JSON (PTDL_v2), which imports into a Pterodactyl or Pelican panel. Raptr's own features ride along in an x-raptr key unless plain.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<Confirmed, Deleted>(
        "delete_server",
        "Delete a stopped server and its whole folder, worlds included. Backups are kept. Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::Delete),
    method::<StartServer, ServerSummary>(
        "start",
        "Start a server. It goes to \"starting\", then \"running\" when ready; poll server_status and read console_tail. A server that came from a file and runs on this computer needs confirm once: ask the user first.",
    )
    .asks_sometimes()
    .needs(Permission::Power),
    method::<StartServer, ServerSummary>(
        "start_without_databases",
        "Start a server once without getting its linked databases ready, for when a database host won't start (start failed saying so). The server gets no database settings this time, so plugins that need one may not work. Needs confirm like start.",
    )
    .asks_sometimes()
    .needs(Permission::Power),
    method::<PowerParams, ServerSummary>(
        "stop",
        "Stop a server gracefully (it saves first). It's killed if it hasn't exited in time (30 seconds, longer for games that need it).",
    )
    .needs(Permission::Power),
    method::<PowerParams, ServerSummary>(
        "restart",
        "Stop a server gracefully, then start it again.",
    )
    .needs(Permission::Power),
    method::<PowerParams, ServerSummary>(
        "kill",
        "End a server's process right away. Unsaved changes are lost; use stop unless it's stuck.",
    )
    .needs(Permission::Kill),
    method::<SendCommand, Sent>(
        "send_command",
        "Type a command into a running server's console, in the game's own words (Minecraft: \"say hi\", \"op Steve\"; ARK: \"ServerChat hi\"; Source games: \"say hi\"). Some games take none (Valheim, Satisfactory): then it fails and says so. Read the answer with console_tail, passing the returned cursor as since. Commands that hand out powers (op, deop, lp/luckperms, permission commands) need confirm: ask the user first.",
    )
    .asks_sometimes()
    .needs(Permission::ConsoleSend),
    method::<ConsoleTail, ConsoleLines>(
        "console_tail",
        "Recent console output of a server. Without since: the last N lines. With since (a cursor from an earlier call): only newer lines. Returns a cursor to pass next time.",
    )
    .read_only()
    .needs(Permission::ConsoleRead),
    method::<ListFiles, Vec<FileEntry>>(
        "list_files",
        "List a folder in a server's files. Paths are relative to the server's folder.",
    )
    .read_only()
    .needs(Permission::FilesRead),
    method::<ReadFile, FileText>(
        "read_file",
        "Read a text file in a server's folder (up to 4 MB), e.g. server.properties or logs/latest.log. A binary file comes back empty with binary true; as_base64 returns its bytes instead (up to 8 MB). Its modified time can be passed to write_file to avoid overwriting someone else's change. Linked databases' passwords show as ‹password hidden›; leave those where they are and write_file puts the passwords back.",
    )
    .read_only()
    .needs(Permission::FilesRead),
    method::<WriteFile, Written>(
        "write_file",
        "Write a text file in a server's folder. An existing file is replaced whole, with no undo: read it first, and tell the user before replacing one they didn't ask you to change. Config changes apply on the next start. Stop the server before editing world files. Java argument files, scripts and programs need confirm: ask the user first.",
    )
    .asks_sometimes()
    .needs(Permission::FilesWrite),
    method::<DeleteFile, Trashed>(
        "delete_file",
        "Move a file or folder in a server's folder to its trash (restorable for 7 days). Ask the user first.",
    )
    .destructive()
    .needs(Permission::FilesWrite),
    method::<AddonsSearch, Vec<AddonHit>>(
        "addons_search",
        "Search Modrinth for plugins, mods or datapacks that fit a server's game version and loader, by words and categories, 30 a page.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<AddonProjectQuery, AddonProject>(
        "addon_project",
        "An add-on's full Modrinth page for a server: long description, gallery, authors, license, links, the versions that fit the server with changelogs, what it requires and whether it's installed.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<AddonCategoriesQuery, Vec<AddonCategory>>(
        "addon_categories",
        "The Modrinth categories a server's add-ons can be searched by.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<AddonsInstall, AddonsInstalled>(
        "addons_install",
        "Install an add-on from Modrinth (and what it requires) into a server: its newest fitting version, or one picked from addon_project. Loads on the next start.",
    )
    .needs(Permission::Addons),
    method::<AddonsList, Vec<InstalledAddon>>(
        "addons_list",
        "The add-ons installed in a server, as Modrinth knows them, optionally with available updates.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<GameModsSearch, Vec<GameModHit>>(
        "game_mods_search",
        "Search a non-Minecraft game's mod site for mods that fit it: Thunderstore (Valheim's BepInEx mods) or uMod (Rust's Oxide and Carbon plugins), 30 at a time, most downloaded first. server_status's mods says which, and whether its mod loader is on.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<ServerId, Vec<InstalledGameMod>>(
        "game_mods_list",
        "The mods in a non-Minecraft game's mod folder (Thunderstore packages, uMod plugins).",
    )
    .read_only()
    .needs(Permission::Status),
    method::<GameModRef, GameModsInstalled>(
        "game_mods_install",
        "Install a mod from game_mods_search into a non-Minecraft game, with the mods it needs (Thunderstore). Loads at the next start.",
    )
    .needs(Permission::Addons),
    method::<GameModRemove, Done>(
        "game_mods_remove",
        "Remove a mod (to the server's trash, restorable for 7 days). Ask the user first.",
    )
    .destructive()
    .needs(Permission::Addons),
    method::<ServerId, GameWorldsList>(
        "game_worlds_list",
        "A non-Minecraft game's worlds (Valheim, Terraria, tModLoader, tShock, Factorio): each world's files, size and last save, and which one the server plays.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<GameWorldSwitch, Done>(
        "game_world_switch",
        "Make a non-Minecraft game play another world from its next start; a new name makes a new world.",
    )
    .needs(Permission::Settings),
    method::<GameWorldDelete, Done>(
        "game_world_delete",
        "Move one of a stopped non-Minecraft game's worlds to its trash (restorable for 7 days). Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::FilesWrite),
    method::<ServerId, WorkshopList>(
        "workshop_list",
        "A game's Steam Workshop items (ARK, CS2, Garry's Mod, Conan, Squad), with their names and pictures from Steam.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<WorkshopSet, WorkshopSaved>(
        "workshop_set",
        "Set a game's Steam Workshop items (ids or links, the whole list). Used at its next restart, or reinstall for some games (workshop_list's apply says).",
    )
    .needs(Permission::Addons),
    method::<NoParams, Vec<DbHostView>>(
        "db_hosts_list",
        "The database hosts Raptr runs (MariaDB, MySQL, PostgreSQL, Valkey or MongoDB, each in a container), with their engine, state, port on this computer, memory and how many databases each holds.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DbHostCreate, Option<DbHostView>>(
        "db_host_create",
        "Make a database host (MariaDB, MySQL, PostgreSQL, Valkey or MongoDB in a container, reachable only from this computer and the servers linked to it). database_create makes one by itself when there's none, so this is rarely needed.",
    )
    .needs(Permission::Admin),
    method::<DbHostPower, Done>(
        "db_host_power",
        "Start, stop or restart a database host. Hosts also start with the servers linked to their databases.",
    )
    .needs(Permission::Admin),
    method::<DbHostSettings, Done>(
        "db_host_settings",
        "A database host's memory (used from its next start) and whether it keeps running when no linked server runs.",
    )
    .needs(Permission::Admin),
    method::<DbHostDelete, Done>(
        "db_host_delete",
        "Delete a database host and every database in it (a final backup is kept for 30 days). Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::Admin),
    method::<DbHostLogs, Vec<String>>(
        "db_host_logs",
        "A database host's recent log lines, newest last.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DbHostId, Done>(
        "db_host_keep_data",
        "For a database host whose data is gone: use the data the container engine has for it now (it's back after switching engines back), and start it.",
    )
    .needs(Permission::Admin),
    method::<DbHostId, DbHostReach>(
        "db_host_reach",
        "Who can connect to a database host from other computers (off by default: only this computer and its linked servers), the allowed addresses, the port, whether Raptr is listening, refused connections, and how a client elsewhere connects with TLS.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DbHostReachSet, DbHostReachSaved>(
        "db_host_reach_set",
        "Open a database host to other computers on the local network or the internet, change who may connect (addresses and networks), or close it (off). Only listed addresses get in, and TLS is required (always over the internet). Letting more in needs confirm: ask the user first, and never allow every address (0.0.0.0/0) without warning them that anyone could then try passwords. Closing never needs asking.",
    )
    .ask_first()
    .needs(Permission::Admin),
    method::<DbHostCaQuery, DbHostCa>(
        "db_host_ca",
        "A database host's CA certificate (PEM), for clients on other computers to verify its TLS certificate against, optionally saved to a new file. Made the first time it's asked for. It's public: no key is in it.",
    )
    .needs(Permission::Admin),
    method::<DbHostId, Vec<Backup>>(
        "db_host_backups",
        "A database host's backups (dumps of its databases), newest first.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DbHostId, Backup>(
        "db_host_backup",
        "Back up a database host's databases now.",
    )
    .needs(Permission::Admin),
    method::<DbHostRestore, Done>(
        "db_host_restore",
        "Put a database host's databases back as they were in one of its backups (what's there now is backed up first). Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::Admin),
    method::<DbHostId, DbHostUpdates>(
        "db_host_updates",
        "What a database host can update to: a newer patch release of its version (an update in place) and newer versions (major moves), plus how its latest update went (steps, and whether it rolled back) and, after a major move, the version it can go back to.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DbHostUpdate, DbHostUpdateStarted>(
        "db_host_update",
        "Update a database host; every server linked to it must be stopped first. Without to: its newer patch release, in place (backed up first, checked after, rolled back to the old release and the backup if it doesn't check clean). With to (a newer version from db_host_updates, e.g. \"11.8\"): a major move into a new volume, the old one kept 7 days for db_host_go_back. Returns at once; follow it with db_host_updates. Ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Admin),
    method::<DbHostGoBack, Done>(
        "db_host_go_back",
        "Within 7 days of a major move, put a database host back on the version and data it had before. What was written since the move is backed up, then left behind. Linked servers must be stopped. Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::Admin),
    method::<DatabasesList, Vec<DatabaseView>>(
        "databases_list",
        "Databases, or one server's linked databases: their host, name, user, size and the servers they're linked to. Never their passwords.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DatabaseCreate, Option<DatabaseView>>(
        "database_create",
        "Make a database with its own user and link it to a server: the server gets its address and password as environment variables (LABEL_DB_* for MariaDB, MySQL, PostgreSQL and MongoDB, with LABEL_MONGODB_URI for MongoDB; LABEL_REDIS_* for Valkey) and {{db.<label>.*}} in templates from its next start. engine picks mariadb (the default), mysql, postgres, valkey or mongodb; its host is made the first time, and each Valkey database gets a small host of its own. database_use_plugin puts it in a plugin's settings.",
    )
    .needs(Permission::Admin),
    method::<DatabaseDelete, Done>(
        "database_delete",
        "Delete a database and everything in it (its host is backed up first). Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::Admin),
    method::<DatabaseLink, Done>(
        "database_link",
        "Link a database to another server (a network sharing one LuckPerms database). Used from the server's next start.",
    )
    .needs(Permission::Admin),
    method::<DatabaseUnlink, Done>(
        "database_unlink",
        "Stop a server using a database; the database stays.",
    )
    .needs(Permission::Admin),
    method::<DatabaseConnectionQuery, DatabaseConnection>(
        "database_connection",
        "How to reach a database, for a server (its address depends on how the server runs) or from this computer, and the variables the server gets. Without its password.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DatabasePasswordQuery, DatabasePassword>(
        "database_password",
        "A database's password. Ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Admin),
    method::<DatabaseId, Done>(
        "database_password_rotate",
        "Give a database a new password; linked servers get it from their next start and plugin settings Raptr wrote are updated.",
    )
    .needs(Permission::Admin),
    method::<DatabasePluginsQuery, Vec<DatabasePlugin>>(
        "database_plugins",
        "The plugins on a server whose database settings Raptr can write (LuckPerms…), whether each has data of its own, and the database it uses.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DatabaseUsePlugin, Done>(
        "database_use_plugin",
        "Switch a plugin on a server to one of its linked databases, moving the plugin's existing data across where Raptr can (it may restart the server). Data is moved only into a database no other server uses and with no tables yet, and its host is backed up first. Ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Admin),
    method::<DatabaseId, Vec<DatabaseBackup>>(
        "database_backups",
        "The backups that hold a database: its host's own (dumps of every database in it) and its servers' backups (which include their linked databases), newest first.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DatabaseRestore, Done>(
        "database_restore",
        "Put one database back as it was in a backup from database_backups (its host's or a server's), leaving the server's files and other databases alone. Its host is backed up first; the servers using it must be stopped. Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::Admin),
    method::<DatabaseImport, DatabaseJobStarted>(
        "database_import",
        "Run a .sql or .sql.gz file on this computer into a database, as the database's own user (so it can't touch anything else), in the background. For Valkey the file is a .rdb snapshot that replaces all its data (checked by Valkey first); for MongoDB a mongodump .archive or .archive.gz, or a collection's documents as .json. Its host is backed up first, the servers using it must be stopped, and if the file fails or the job is cancelled the database is put back as it was. Returns a job: follow it with database_jobs. Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::Admin)
    .local_only(),
    method::<DatabaseExport, DatabaseJobStarted>(
        "database_export",
        "Save a database to a .sql.gz file on this computer, in the background: its tables, data, routines, triggers and events, never other databases, users or passwords. Valkey's is a .rdb snapshot of its keys, MongoDB's a mongodump .archive.gz. Returns a job: follow it with database_jobs. Its data leaves the database: ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Admin)
    .local_only(),
    method::<DatabaseJobsQuery, Vec<DatabaseJob>>(
        "database_jobs",
        "Database imports, exports and host backups, newest first: what each is doing, how far it's got and how it ended (finished ones stay listed for 10 minutes). database_job events follow them as they go.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DatabaseJobCancel, TransferCancelled>(
        "database_job_cancel",
        "Stop a running database import (the database is put back as it was) or export (the unfinished file is removed).",
    )
    .needs(Permission::Admin),
    method::<DbHostMetricsQuery, DbHostMetrics>(
        "db_host_metrics",
        "How a database host is doing: its state and uptime, CPU and memory, what its data takes on disk and the disk's free space, open connections against the most it takes, and each database's size. While the app keeps asking (at least once a minute), db_host_stats events follow every few seconds.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DbHostActivityQuery, Vec<ActivityEntry>>(
        "db_host_activity",
        "What happened to a database host, newest first: starts, stops, crashes, backups and alerts (disk nearly full, connections near the most it takes, a scheduled backup that failed) and their recoveries.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DatabaseTablesQuery, Vec<DbTable>>(
        "database_tables",
        "The tables and views in a MariaDB, MySQL or PostgreSQL database (a MongoDB database's collections and views), with the engine's estimate of their rows (documents) and their size.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DatabaseTableQuery, DbTableStructure>(
        "database_table",
        "A table's structure: its columns (type, null or not, default), primary key and indexes.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DatabaseRowsQuery, DbRows>(
        "database_rows",
        "A page of a table's rows (100 by default), sorted and filtered, read-only. NULL comes back as null; bytes as hex.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DatabaseRowSave, Done>(
        "database_row_save",
        "Change one row of a table by its primary key, or add a row (without key). Tables without a primary key can't be changed here. Ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Admin),
    method::<DatabaseRowDelete, Done>(
        "database_row_delete",
        "Delete one row of a table by its primary key. Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::Admin),
    method::<DatabaseQuery, DbQueryOutcome>(
        "database_query",
        "Run SQL in a MariaDB, MySQL or PostgreSQL database as its own user (never an admin), with a timeout and a row cap. Read-only unless write is passed: then it can change data, so ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Admin),
    method::<DatabaseQueriesQuery, Vec<DbRunningQuery>>(
        "database_queries",
        "The connections of a database's users and the queries they're running now (MariaDB, MySQL or PostgreSQL; MongoDB: their operations).",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DatabaseQueryKill, Done>(
        "database_query_kill",
        "Stop a running query from database_queries (the connection stays). Ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Admin),
    method::<DatabaseKeysQuery, DbKeys>(
        "database_keys",
        "A page of a Valkey database's keys matching a pattern, with each one's type and time to live. Pass cursor back for the next page.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DatabaseKeyQuery, DbKeyValue>(
        "database_key",
        "A Valkey key's value: a string, or a page of a hash's, list's, set's, sorted set's or stream's items.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DatabaseKeySet, Done>(
        "database_key_set",
        "Set a Valkey key to a string, optionally expiring. Ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Admin),
    method::<DatabaseKeyDelete, Done>(
        "database_key_delete",
        "Delete a Valkey key. Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::Admin),
    method::<DatabaseDocumentsQuery, DbDocuments>(
        "database_documents",
        "A page of a MongoDB collection's documents (50 by default) as extended JSON, optionally filtered and sorted, read-only. Each has its _id for database_document_save and database_document_delete.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DatabaseDocumentSave, DbDocumentSaved>(
        "database_document_save",
        "Replace one document of a MongoDB collection by its _id, or add one (without document_id). Ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Admin),
    method::<DatabaseDocumentDelete, Done>(
        "database_document_delete",
        "Delete one document of a MongoDB collection by its _id. Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::Admin),
    method::<DatabaseFind, DbFindOutcome>(
        "database_find",
        "Look for documents in a MongoDB collection: a find (filter, projection, sort, limit) or an aggregation pipeline, written as extended JSON. Always read-only: it runs as the database's read-only user, so it can't change anything.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DatabaseId, Option<DatabaseReader>>(
        "database_reader",
        "A database's read-only user (for a dashboard or a report) and how to reach the database as it from this computer, if it has one. Without its password.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DatabaseId, DatabaseReader>(
        "database_reader_add",
        "Give a database a read-only user: it can read that database and nothing else.",
    )
    .needs(Permission::Admin),
    method::<DatabaseReaderPasswordQuery, DatabasePassword>(
        "database_reader_password",
        "The password of a database's read-only user. Ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Admin),
    method::<DatabaseReaderRotate, Done>(
        "database_reader_rotate",
        "Give a database's read-only user a new password: whatever signs in with the old one stops working. Ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Admin),
    method::<DatabaseReaderRemove, Done>(
        "database_reader_remove",
        "Remove a database's read-only user; whatever signs in as it stops working. Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::Admin),
    method::<ServerId, Vec<Backup>>("backups_list", "A server's backups, newest first.")
        .read_only()
    .needs(Permission::Backups),
    method::<BackupCreate, Backup>(
        "backup_create",
        "Back a server up now, optionally with a note. A running server keeps running while it's copied (games that can, like Minecraft, save first). Its linked databases are dumped into it too unless turned off with backup_settings_set. A game's own files (Steam's, its install folders) are left out. Only what changed since the last backup is stored; afterwards it's copied to the server's destinations in the background.",
    )
    .needs(Permission::Backups),
    method::<BackupRestore, Restored>(
        "backup_restore",
        "Replace a stopped server's files with a backup (the current files are backed up first), and put back the linked databases it holds (all by default; choose with databases, [] for none; the servers using them must be stopped). A backup that's only at a destination is downloaded first. Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::BackupsRestore),
    method::<BackupFiles, Vec<BackupFile>>(
        "backup_files",
        "What's in a backup: the files and folders in one of its folders, with sizes, and whether the server's copy has changed since.",
    )
    .read_only()
    .needs(Permission::Backups),
    method::<BackupRestoreFiles, FilesRestored>(
        "backup_restore_files",
        "Put chosen files or folders back from a backup into a stopped server (what's there now goes to its trash first). Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::BackupsRestore),
    method::<ServerId, BackupsOverview>(
        "backups_overview",
        "A server's backups at a glance: space used here, which automatic backups are kept, when the next is due, and each destination it copies to with how copying is going.",
    )
    .read_only()
    .needs(Permission::Backups),
    method::<BackupSettingsSet, BackupsOverview>(
        "backup_settings_set",
        "Change which automatic backups a server keeps here and at its destinations, which destinations it copies to, and whether its backups include its linked databases.",
    )
    .needs(Permission::Backups),
    method::<BackupCopy, Done>(
        "backup_copy",
        "Copy one backup to a destination now, in the background (backups_overview shows progress).",
    )
    .needs(Permission::Backups),
    method::<BackupLabel, Done>("backup_label", "Give a backup a note, or remove it.")
    .needs(Permission::Backups),
    method::<NoParams, Vec<Destination>>(
        "backup_destinations_list",
        "Where backups can be copied: folders (external drives, NAS) and S3-compatible storage, with the servers using each.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<DestinationInput, DestinationTest>(
        "backup_destination_test",
        "Check a destination works (writes, reads and deletes a test file) before saving it, and list backups already there. It connects to the address given: ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Admin),
    method::<DestinationInput, Destination>(
        "backup_destination_save",
        "Add a destination, or change one (leave the S3 secret out to keep it). It's checked first. Backups can be copied there: ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Admin),
    method::<DestinationDelete, Done>(
        "backup_destination_delete",
        "Remove a destination, optionally deleting the backups stored there. Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::Admin),
    method::<UpdateCheck, UpdateCheckResult>(
        "update_check",
        "Whether a newer build of the server's game version is out (Paper/Purpur/Folia/Velocity builds, Fabric loader, Forge/NeoForge, Bedrock, and Steam games' builds), and whether a newer game version exists (reported only: changing version is the user's call). Cached for a few hours unless force is true.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<ServerId, UpdateStarted>(
        "update_server",
        "Safely update the server to the newest build of its game version: warns players and stops it, backs up, installs, starts it and watches it for a minute, rolling back to the backup automatically if it doesn't run. Not destructive, so no confirm. Returns at once; follow with console_tail and server_status.",
    )
    .needs(Permission::Settings),
    method::<NoParams, SettingsView>("settings_get", "Raptr's app settings and data folder.")
        .read_only()
    .needs(Permission::Admin),
    method::<NoParams, StorageView>(
        "storage_get",
        "Where servers, their backups and the trash are kept, how much they take, and a move under way.",
    )
    .read_only()
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<StorageMoveParams, StorageView>(
        "storage_move",
        "Move servers, their backups and the trash to an empty folder (an external drive), or back into the data folder: stops running servers, copies and checks everything, switches, removes the old copy and starts them again. Returns at once; follow with storage_get.",
    )
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<StorageOpen, Opened>(
        "storage_open",
        "Open the data folder, or where servers are kept, in the file manager.",
    )
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<NoParams, UninstallPlan>(
        "uninstall_plan",
        "What removing Raptr from this computer takes away: the service, opening at login, Raptr in AI tools, the raptr command, the Raptr Cloud link and sign-in, and (only if asked) the data folder, the servers folder and Raptr's containers.",
    )
    .read_only()
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<UninstallParams, UninstallReport>(
        "uninstall",
        "Remove Raptr from this computer: stops the servers, unlinks from Raptr Cloud and takes away what uninstall_plan lists. The data stays unless delete_data is true. The app quits afterwards; the person deletes the app itself.",
    )
    .destructive()
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<ServerId, crate::minecraft::players::PlayerLists>(
        "players_list",
        "A Minecraft server's players: who's online, whether the whitelist is on, and the whitelist, operators and bans (Bedrock: the allowlist).",
    )
    .read_only()
    .needs(Permission::Status),
    method::<PlayerAction, crate::minecraft::players::Reply>(
        "player_action",
        "Change a Minecraft player's access: kick, ban, unban, op, deop, whitelist_add, whitelist_remove, or whitelist_on/whitelist_off (no player). Uses console commands while the server runs and edits its files while it's stopped. Returns outcome (done, unchanged, failed, sent) and the server's message. Bedrock: allowlist and kick only. op and deop need confirm: ask the user first.",
    )
    .asks_sometimes()
    .needs(Permission::ConsoleSend),
    method::<ServerId, crate::server::worlds::Worlds>(
        "worlds_list",
        "A Minecraft server's worlds (folders with level.dat): name, folders, size, last played, which one is active, and the seed set for new worlds.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<WorldSwitch, WorldSwitched>(
        "world_switch",
        "Make another world the one a stopped Minecraft server plays (sets level-name). Takes effect at the next start.",
    )
    .needs(Permission::Settings),
    method::<WorldReset, WorldWasReset>(
        "world_reset",
        "Back up a stopped Minecraft server, then delete a world so a new one is made at the next start. Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::FilesWrite),
    method::<Subscribe, Subscribed>(
        "subscribe",
        "Receive the engine's events on this connection from now on (state changes, console lines, stats, players, jobs, backups, diagnoses), as JSON-RPC notifications named \"event\". Console lines and stats may be dropped when the client falls behind (a \"lagged\" event says so); nothing else is.",
    )
    .read_only()
    .not_a_tool()
    .needs(Permission::Status),
    method::<NoParams, Subscribed>(
        "unsubscribe",
        "Stop receiving events on this connection (subscribe again to start).",
    )
    .read_only()
    .not_a_tool()
    .needs(Permission::Status),
    method::<WorldSeed, SeedSet>(
        "world_seed",
        "Set the seed (level-seed) for worlds made from now on; existing worlds don't change. Empty for random.",
    )
    .needs(Permission::Settings),
    // Server settings
    method::<ServerId, ServerSettings>(
        "server_settings",
        "A server's settings: name, its egg's settings (memory, ports, game options) with their values, autostart, restart after a crash, UPnP, stop when empty, automatic updates and backups, Java version and MOTD (Minecraft).",
    )
    .read_only()
    .needs(Permission::Settings),
    method::<ServerSettingsSet, ServerSettings>(
        "server_settings_set",
        "Change a server's settings: pass only what changes. Egg settings (values) need the server stopped and apply on its next start; the toggles apply at once.",
    )
    .needs(Permission::Settings),
    method::<ChangeVersion, Done>(
        "change_version",
        "Move a stopped server to another game version (from versions): it's backed up first, then reinstalled. Going back to an older version can break worlds; tell the user.",
    )
    .needs(Permission::Settings),
    method::<ServerId, Done>(
        "reinstall",
        "Run a stopped server's install again (downloads its files again, and a Steam game has every file checked; worlds and settings stay).",
    )
    .needs(Permission::Settings),
    method::<ServerId, DiskUsage>(
        "disk_usage",
        "How much space a server's folder takes and how much is free on its disk, in bytes.",
    )
    .read_only()
    .needs(Permission::Status),
    // Files
    method::<FileCreate, PathResult>(
        "file_create",
        "Make an empty file, or a folder, in a server's files.",
    )
    .needs(Permission::FilesWrite),
    method::<FileRename, PathResult>("file_rename", "Rename a file or folder in a server's files.")
    .needs(Permission::FilesWrite),
    method::<FilesMove, Count>(
        "files_move",
        "Move files or folders into another folder of the same server.",
    )
    .needs(Permission::FilesWrite),
    method::<FilePath, PathResult>(
        "file_duplicate",
        "Copy a file or folder beside itself (\"name copy.ext\").",
    )
    .needs(Permission::FilesWrite),
    method::<FilesCompress, PathResult>(
        "files_compress",
        "Pack files or folders of one folder into a .zip or .tar.gz beside them.",
    )
    .needs(Permission::FilesWrite),
    method::<FilePath, Count>(
        "file_extract",
        "Unpack a .zip, .tar.gz or .tar in its folder. Returns how many entries came out.",
    )
    .needs(Permission::FilesWrite),
    method::<FilesImport, PathsResult>(
        "files_import",
        "Copy files or folders from this computer (absolute paths) into a server's folder.",
    )
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<FilesExport, PathsResult>(
        "files_export",
        "Copy files or folders out of a server's folder into a folder on this computer (absolute path), never replacing anything there. Returns the absolute paths written.",
    )
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<ServerExport, JobStarted>(
        "server_export",
        "Save a whole server, settings and all, as one .zip that import_server takes on another computer (Export server). Runs in the background: follow its job with transfers_list (done and total in bytes); once done, its path says where the .zip is. A running Minecraft server keeps running with saving paused while it's copied; any other must be stopped first. Caches Minecraft rebuilds by itself are left out.",
    )
    .needs(Permission::Admin),
    method::<ExportDownload, FileChunk>(
        "export_download",
        "Read part of a finished export kept in Raptr's staging folder (server_export without a path), up to 1 MiB as base64, to download it in pieces. Exports are kept for a day.",
    )
    .read_only()
    .not_a_tool()
    .needs(Permission::Admin),
    method::<FilesPull, JobStarted>(
        "files_pull",
        "Start downloading a file from a public http(s) address into a server's folder (up to 10 GB). Returns a job: follow it with transfers_list. A plugin or mod runs on this computer: ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::FilesWrite),
    method::<ServerId, Vec<crate::storage::files::transfers::Transfer>>(
        "transfers_list",
        "A server's downloads, SFTP imports and exports, newest first: how far each has got, and how it ended (finished ones stay listed for 10 minutes).",
    )
    .read_only()
    .needs(Permission::FilesRead),
    method::<TransferCancel, TransferCancelled>(
        "transfer_cancel",
        "Stop a running download, SFTP import or export. What it had copied of the file in progress is removed.",
    )
    .needs(Permission::FilesWrite),
    method::<SftpHostKey, HostKey>(
        "sftp_host_key",
        "Connect to an SFTP server without signing in and return its key's fingerprint, for the person to check before importing.",
    )
    .read_only()
    .not_a_tool()
    .needs(Permission::FilesWrite),
    method::<FilesSftpImport, JobStarted>(
        "files_sftp_import",
        "Start copying a file or folder from an SFTP server into a server's folder, never replacing files already there. The server's key must match the accepted fingerprint. Returns a job: follow it with transfers_list.",
    )
    .not_a_tool()
    .needs(Permission::FilesWrite),
    method::<ServerId, Vec<TrashItem>>(
        "trash_list",
        "What's in a server's trash (deleted files, kept 7 days).",
    )
    .read_only()
    .needs(Permission::FilesRead),
    method::<TrashEntryParams, PathResult>(
        "trash_restore",
        "Put something from a server's trash back where it was.",
    )
    .needs(Permission::FilesWrite),
    method::<TrashPurge, Done>(
        "trash_purge",
        "Delete something from a server's trash for good. Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::FilesWrite),
    method::<Confirmed, Done>(
        "trash_empty",
        "Delete everything in a server's trash for good. Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::FilesWrite),
    method::<OpenPath, Opened>(
        "open_path",
        "Open a server's folder or file in the preferred editor, a terminal there, or the file manager.",
    )
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    // Backups and add-ons
    method::<BackupDelete, Done>(
        "backup_delete",
        "Delete one of a server's backups: everywhere, or only from some places (this computer, destinations). Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::Backups),
    method::<AddonFile, Done>(
        "addon_update",
        "Update an installed add-on to its newest version for the server's game version.",
    )
    .needs(Permission::Addons),
    method::<AddonToggle, Done>(
        "addon_set_enabled",
        "Turn an installed add-on on or off (it stays installed). Applies at the next start.",
    )
    .needs(Permission::Addons),
    method::<AddonRemove, Done>(
        "addon_remove",
        "Remove an installed add-on. Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::Addons),
    // Schedules
    method::<ServerId, Vec<ScheduleView>>(
        "schedules_list",
        "A server's schedules: when each runs (a time, every few minutes, monthly, once, cron, or on start, crash or when empty), its steps (command, wait, warn, wait for empty, backup, restart, stop, start, update), whether it's on, when it runs next and how its last run went.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<ServerId, ScheduleTemplates>(
        "schedule_templates",
        "Ready-made schedules for a server (nightly restart with a warning, backups every few hours, updates overnight, backup when everyone leaves…) to pass to schedule_save, and whether its game can announce and count players.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<SchedulePreviewQuery, SchedulePreview>(
        "schedule_preview",
        "What a schedule's timing means in words and its next runs, before saving it.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<ScheduleSave, ScheduleView>(
        "schedule_save",
        "Add a schedule to a server, or change one (pass its id).",
    )
    .needs(Permission::Settings),
    method::<ScheduleToggle, Done>(
        "schedule_set_enabled",
        "Turn a schedule on or off.",
    )
    .needs(Permission::Settings),
    method::<ScheduleDelete, Done>(
        "schedule_delete",
        "Delete a schedule. Destructive: ask the user first.",
    )
    .destructive()
    .needs(Permission::Settings),
    method::<ScheduleRef, Done>("schedule_run", "Run a schedule's steps now.")
    .needs(Permission::Settings),
    // Activity, fixes and help
    method::<ActivityQuery, Vec<ActivityEntry>>(
        "activity_list",
        "What happened to a server, newest first: starts, stops, crashes, installs, settings, backups, file and add-on changes, schedule runs.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<ActivityExport, ActivityExported>(
        "activity_export",
        "Export activity as JSON or CSV (newest first, up to 600 KiB): one server's, or every server's, optionally only since a time. Each entry says when, which server, what happened and who did it.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<ShareLogPreview, LogPreview>(
        "share_log_preview",
        "The end of a server's log as share_log would upload it to mclo.gs (the last lines of logs/latest.log, or of the console for games without one), with passwords, tokens, IP addresses and the home folder hidden. Nothing is sent. Show the user the text before sharing it.",
    )
    .read_only()
    .needs(Permission::ConsoleRead),
    method::<ShareLog, LogShared>(
        "share_log",
        "Upload a log share_log_preview showed to mclo.gs, exactly as shown, and return its link to paste where someone's helping. Anyone with the link can read it: show the user the preview, ask first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::ConsoleRead),
    method::<ServerId, Done>(
        "apply_fix",
        "Apply the fix server_status's diagnosis suggests (more memory, another Java version, a free port, an add-on…). Start the server afterwards.",
    )
    .needs(Permission::Settings),
    method::<AskAi, Opened>(
        "ask_ai",
        "Open the preferred AI assistant (Claude Code, Codex, Gemini CLI…) in a terminal in the server's folder, asking about its last problem or a question.",
    )
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    // Network
    method::<ServerId, NetworkInfo>(
        "network_info",
        "How people reach a server: its address on this network, its ports, whether UPnP forwards them, and its playit.gg address.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<ServerId, Reachable>(
        "connection_test",
        "Test whether a running server can be reached from the internet at this network's public address.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<NoParams, RouterView>(
        "router_info",
        "The router's internet address (via UPnP), and whether the provider shares it (CGNAT), which stops port forwarding.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<ShareServer, Done>(
        "playit_share",
        "Give a server a playit.gg address anyone on the internet can join, without port forwarding. Needs a linked playit.gg account. Ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Settings),
    method::<ServerId, Done>("playit_unshare", "Stop sharing a server through playit.gg.")
    .needs(Permission::Settings),
    method::<ServerId, NetworkCheck>(
        "network_check",
        "Check step by step why people might not be able to join: the server runs, answers on this computer and on the network, the firewall, the router and its forwards, the internet and playit.gg. Each step says what it found and a fix.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<PortCheckQuery, PortCheck>(
        "port_check",
        "Whether a port is free for a server: not used by another Raptr server or another app. Suggests the nearest free one. Change a port with server_settings_set values.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<NoParams, Vec<UpnpMapping>>(
        "upnp_mappings",
        "The port forwards the router has (via UPnP): which go to this computer and which Raptr server each is for.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<ShareServer, Done>(
        "upnp_forward",
        "Forward a running server's ports on the router now (via UPnP), without restarting it. This opens it to the internet: ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Settings),
    method::<ServerId, Done>(
        "upnp_unforward",
        "Remove a server's port forwards from the router.",
    )
    .needs(Permission::Settings),
    method::<DomainCheckQuery, DomainCheck>(
        "domain_check",
        "The DNS records a domain needs to lead to a server (A or CNAME, and SRV for a port other than the default), and whether each is there. Save the domain with server_settings_set.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<ServerId, ListPing>(
        "server_list_ping",
        "How a running Minecraft Java server looks in the multiplayer list: its description, players, version, icon and latency.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<ActivitySummaryQuery, ActivitySummary>(
        "activity_summary",
        "A server's recent days: uptime, starts, crashes, backups and the most players on, with how many activity entries there are of each kind.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<NoParams, PlayitAccount>(
        "playit_account",
        "Whether a playit.gg account is linked to Raptr.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<NoParams, PlayitAccount>(
        "playit_link",
        "Start linking a playit.gg account: returns the page where the person approves this computer.",
    )
    .not_a_tool()
    .needs(Permission::Admin),
    method::<NoParams, PlayitAccount>("playit_cancel_link", "Stop waiting for a playit.gg link.")
        .not_a_tool()
    .needs(Permission::Admin),
    method::<NoParams, PlayitAccount>("playit_unlink", "Unlink the playit.gg account.").not_a_tool()
    .needs(Permission::Admin),
    // App
    method::<SettingsSet, SettingsView>(
        "settings_set",
        "Change Raptr's app settings: pass only what changes.",
    )
    .not_a_tool()
    .needs(Permission::Admin),
    method::<NoParams, Tools>(
        "tools_list",
        "The editors, terminals and AI assistants Raptr knows, and which are installed.",
    )
    .read_only()
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<NoParams, Vec<AiToolView>>(
        "ai_tools_list",
        "AI tools Raptr can connect to (Claude Code, Codex, Gemini CLI, Cursor, VS Code, Zed…), whether each is installed and set up.",
    )
    .read_only()
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<AiToolId, Done>("ai_tool_setup", "Add Raptr's MCP server to an AI tool.").not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<NoParams, Engines>(
        "container_engines",
        "The container engines on this computer that answer (Docker, Podman, OrbStack, Colima, Rancher Desktop…) and which one Raptr uses.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<NoParams, Vec<DoctorCheck>>(
        "doctor",
        "Raptr's checks: what could stop servers working on this computer (containers, Java, ports, the router, disk space), with fixes.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<NoParams, Option<CrashReport>>(
        "crash_report",
        "Raptr's newest crash report, if it has one (unseen means Raptr closed unexpectedly last time). Nothing is sent anywhere.",
    )
    .read_only()
    .not_a_tool()
    .needs(Permission::Admin),
    method::<NoParams, Done>("crash_dismiss", "Stop showing the crash notice.").not_a_tool()
    .needs(Permission::Admin),
    method::<NoParams, GitHubStatus>(
        "github_status",
        "Whether the machine is signed in to GitHub for blueprints and plugins in private repos, as whom, and when that ends. To connect it, the user does it in the app or with `raptr github login`: never ask for a token.",
    )
    .read_only()
    .needs(Permission::Admin),
    method::<GitHubConnect, GitHubStatus>(
        "github_connect",
        "Sign this machine in to GitHub with a personal access token, checked with GitHub and kept on the machine.",
    )
    .not_a_tool()
    .needs(Permission::Admin),
    method::<NoParams, GitHubStatus>("github_disconnect", "Forget this machine's GitHub sign-in.")
        .not_a_tool()
        .needs(Permission::Admin),
    method::<BlueprintRepo, BlueprintServers>(
        "blueprint_servers",
        "What a blueprint brings, before anything is made or linked: a raptr-blueprint.toml in a Git repo (or a folder on this computer) describing servers' files, plugins and settings. Its servers, plugins, eggs from the repo, its profiles (what differs on some machines), and whether its servers could run in containers here. Fetches the repo.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<BlueprintLinkParams, BlueprintPreview>(
        "blueprint_link",
        "Link a server to one of a blueprint's servers, so its files and plugins can sync from Git. Returns what a first sync would change; nothing changes until blueprint_sync. When the blueprint has profiles, ask the user which one this machine uses (or none) and pass it as profile. Blueprints bring plugins (code): ask the user first and pass confirm. A server on this computer only syncs from a blueprint the user trusts (trusted, their own choice).",
    )
    .ask_first()
    .needs(Permission::Settings),
    method::<ServerId, Done>("blueprint_unlink", "Stop syncing a server from its blueprint. Its files stay as they are.")
    .needs(Permission::Settings),
    method::<ServerId, BlueprintStatus>("blueprint_status", "Whether a server is linked to a blueprint, where, and its last sync.").read_only()
    .needs(Permission::Status),
    method::<ServerId, BlueprintPreview>(
        "blueprint_preview",
        "What syncing a linked server from its blueprint would change now: files added, updated or removed, plugin versions, files changed on the server since the last sync (kept unless taken), settings, databases it makes, links or unlinks (never deletes), and secrets still to fill in. Changes nothing.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<BlueprintSync, BlueprintSyncResult>(
        "blueprint_sync",
        "Sync a linked server from its blueprint. Stopped: now. Running: with restart, it's stopped, synced, started and checked (and put back as it was if it doesn't start); without, it syncs at its next start. Show the user blueprint_preview first, and pass its commit and confirm.",
    )
    .ask_first()
    .needs(Permission::Settings),
    method::<BlueprintSecretSet, Done>("blueprint_secret_set", "Set one of a linked server's secrets (kept out of Git and out of the server's settings file).").not_a_tool()
    .needs(Permission::Settings),
    method::<BlueprintSave, BlueprintSaved>(
        "blueprint_save",
        "Save a server as a blueprint in a new folder on this computer: what it runs, its plugins (pinned when Modrinth knows them, otherwise copied), its config files with passwords and tokens taken out as secrets, its linked databases (their details as templates, never their passwords), and the lock. Jars nobody publishes are left out and listed for the user to add. With link, the server then follows it. Writes files on this computer: ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Admin)
    .local_only(),
    method::<ServerId, Vec<BlueprintRelease>>(
        "blueprint_releases",
        "A linked server's syncs, newest first: commit, when, what changed and whether it worked (a failed one was undone).",
    )
    .read_only()
    .needs(Permission::Status),
    method::<BlueprintPin, BlueprintStatus>(
        "blueprint_pin",
        "Pin a linked server to a commit (to roll back, or hold it at a release), or with no commit, have it follow its branch again. Nothing changes until the next blueprint_sync.",
    )
    .needs(Permission::Settings),
    method::<BlueprintPromote, BlueprintStatus>(
        "blueprint_promote",
        "Pin a linked server to exactly what another server following the same blueprint last synced and started with (promote dev to production). Nothing changes until the next blueprint_sync.",
    )
    .needs(Permission::Settings),
    method::<BlueprintCreate, BlueprintCreated>(
        "blueprint_create",
        "Make a blueprint's servers here (all of them, or the ones named): each linked to it, grouped under its name, with free ports, and synced once installed. Show the user what blueprint_servers says it brings first, and when it has profiles, ask which one this machine uses (or none). Unless the user trusts the blueprint (trusted, their own choice), its servers run in containers; with no container engine, nothing is made. If they have a EULA, show it to the user and only pass accept_eula when they agree. Blueprints bring plugins (code): ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Admin),
    method::<ServerId, Vec<BlueprintPeer>>(
        "blueprint_network",
        "The servers here following the same blueprint as this one (its network), in start order, with their state.",
    )
    .read_only()
    .needs(Permission::Status),
    method::<BlueprintNetworkPower, Done>(
        "blueprint_network_power",
        "Start, stop, restart or sync every server of a blueprint's network, one at a time in start order (stop in reverse), each waiting for the one before; a restarting server's players wait on the network's fallback server. Ask the user first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Power),
    method::<BlueprintDev, BlueprintStatus>(
        "blueprint_dev",
        "Dev mode for a server linked to a blueprint in a folder on this computer: its plugins come from your own builds (their dev paths), and a change to them or the blueprint's files syncs by itself (restarting it when it runs).",
    )
    .needs(Permission::Admin)
    .local_only(),
    method::<BlueprintSettings, BlueprintStatus>("blueprint_settings", "Change how a linked server syncs: before every start, what it does when its branch gets new commits (off, notify, or sync at the next start, for a trusted blueprint only), and which of the blueprint's profiles it uses (its memory, heap, JVM flags, variables and port change at the next sync).")
    .needs(Permission::Settings),
    method::<BlueprintTrust, BlueprintStatus>(
        "blueprint_trust",
        "Trust a linked server's blueprint, or stop trusting it: a trusted blueprint can sync into a server on this computer (where its plugins run as the user) and sync new commits by itself. Only the user's own choice: ask first and pass confirm.",
    )
    .ask_first()
    .needs(Permission::Admin),
    // Chunked files (for machines elsewhere)
    method::<FileUploadBegin, UploadStarted>(
        "file_upload_begin",
        "Start uploading a file into a server's folder in chunks (for a machine that can't read a path on yours). Send it with file_upload_chunk, then finish with file_upload_end. An upload with no chunk for 10 minutes is dropped.",
    )
    .not_a_tool()
    .needs(Permission::FilesWrite),
    method::<StagingUploadBegin, UploadStarted>(
        "staging_upload_begin",
        "Start uploading a file (a server's .zip, an egg) to the engine's own staging folder, to pass its path to import_server or egg_import once it's finished. Send it like file_upload_begin's. Staged files are removed after a day.",
    )
    .not_a_tool()
    .needs(Permission::Admin),
    method::<FileUploadChunk, UploadProgress>(
        "file_upload_chunk",
        "Send the next part of an upload (at most chunk_size bytes, base64). Returns how much has arrived; to resume after a broken connection, send an empty chunk at offset 0 to learn where to carry on.",
    )
    .not_a_tool()
    .needs(Permission::FilesWrite),
    method::<FileUploadEnd, UploadDone>(
        "file_upload_end",
        "Finish an upload: checks its size and SHA-256, then puts the file in place.",
    )
    .not_a_tool()
    .needs(Permission::FilesWrite),
    method::<UploadRef, UploadAborted>(
        "file_upload_abort",
        "Stop an upload and throw away what had arrived.",
    )
    .not_a_tool()
    .needs(Permission::FilesWrite),
    method::<FileDownload, FileChunk>(
        "file_download",
        "Read part of a file in a server's folder (up to 1 MiB, base64), to download it in chunks.",
    )
    .read_only()
    .not_a_tool()
    .needs(Permission::FilesRead),
    // Machines reached over SSH
    method::<NoParams, Vec<MachineView>>(
        "machines_list",
        "This computer and the machines added to Raptr (reached over SSH), with how each is reached.",
    )
    .read_only()
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<MachineAdd, MachineAdded>(
        "machine_add",
        "Add a machine reached over SSH. Its connection is tested first: SSH must sign in without a password prompt (keys or agent). It's added when SSH works, saying whether Raptr is ready there, not installed (machine_install) or not running (machine_start).",
    )
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<MachineRename, MachineView>("machine_rename", "Rename a machine.")
        .not_a_tool()
        .needs(Permission::Admin)
        .local_only(),
    method::<MachineId, MachineRemoved>(
        "machine_remove",
        "Forget a machine. Nothing on it changes: its servers keep running there.",
    )
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<MachineInstall, MachineRun>(
        "machine_install",
        "Install Raptr on a machine over SSH (raptr.dev/install.sh with --service, so it starts with the machine), its output arriving as machine_output events. Signed in as root, it stops with `root` set: run it again with `user` to make a normal user for Raptr there and sign in as it from then on.",
    )
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<MachineId, MachineRun>(
        "machine_start",
        "Start Raptr on a machine over SSH (its service if it has one, or raptr serve in the background).",
    )
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<MachineId, MachineRun>(
        "machine_update",
        "Update Raptr on a machine over SSH (raptr update, which restarts its service), its output arriving as machine_output events.",
    )
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    // Raptr Cloud (Link)
    method::<NoParams, LinkStatus>(
        "link_status",
        "Whether this machine is linked to Raptr Cloud, the pairing code while linking, and its connection.",
    )
    .read_only()
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<LinkStart, LinkStatus>(
        "link_start",
        "Start linking this machine to Raptr Cloud: returns a code (and a page) for a signed-in person to claim in the app. Watch link_status (or the link_changed event) until it's linked.",
    )
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<LinkConfirm, LinkStatus>(
        "link_confirm",
        "Answer the Raptr Cloud account that claimed this machine's code (link_status says who): accept links to it; decline leaves the machine out of that account.",
    )
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
    method::<NoParams, LinkStatus>("link_cancel", "Stop linking (the code stops working here).")
        .not_a_tool()
        .needs(Permission::Admin)
        .local_only(),
    method::<NoParams, LinkStatus>(
        "unlink",
        "Unlink this machine from Raptr Cloud: it forgets its link (link.toml) and closes every Cloud session. Raptr Cloud is told when it's connected.",
    )
    .not_a_tool()
    .needs(Permission::Admin)
    .local_only(),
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
                    "permission": m.needs_permission().name(),
                    "localOnly": m.local_only,
                    "params": m.params_schema(),
                    "result": m.result_schema(),
                }),
            )
        })
        .collect();
    let examples: Vec<Value> = COMPAT_EXAMPLES
        .iter()
        .map(|(app, engine, compat)| serde_json::json!([app, engine, compat]))
        .collect();
    serde_json::json!({
        "version": VERSION,
        "methods": methods,
        "event": output_schema_of::<Event>(),
        "compat": { "minorSkew": MINOR_SKEW, "examples": examples },
    })
}

#[cfg(test)]
mod tests;

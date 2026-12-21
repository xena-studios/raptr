//! Modrinth modpacks: finding one, picking a version, and making a server from it (or
//! from a `.mrpack` file); and a server's log shared on mclo.gs, and its export.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How modpack search results are ordered.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ModpackSort {
    /// Best match first (most downloaded when there are no words).
    Relevance,
    /// Most downloaded first.
    Downloads,
    /// Newest first.
    Newest,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModpacksSearch {
    /// Words to search for; empty lists the most downloaded.
    #[serde(default)]
    pub query: String,
    /// The order: relevance (default), downloads or newest.
    #[serde(default)]
    pub sort: Option<ModpackSort>,
}

/// A modpack on Modrinth that runs on a loader Raptr supports.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ModpackHit {
    /// Pass it to modpack_versions.
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub downloads: u64,
    pub icon_url: Option<String>,
    /// The loaders it uses that Raptr runs: Fabric, Forge, NeoForge.
    pub loaders: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModpackVersionsQuery {
    /// The modpack's project_id, from modpacks_search.
    pub project: String,
}

/// One version of a modpack.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ModpackVersion {
    /// Pass it to modpack_plan and modpack_create.
    pub id: String,
    pub name: String,
    /// The pack's own number, like "1.4.2".
    pub version_number: String,
    /// The Minecraft versions it's for.
    pub game_versions: Vec<String>,
    /// The loaders it uses that Raptr runs: Fabric, Forge, NeoForge.
    pub loaders: Vec<String>,
    /// release, beta or alpha.
    pub version_type: String,
    /// When it was published (RFC 3339).
    pub date_published: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModpackSource {
    /// A version's id, from modpack_versions. Or pass path.
    #[serde(default)]
    pub version: Option<String>,
    /// A .mrpack file on the machine (through Raptr Cloud: one uploaded with
    /// staging_upload_begin). Or pass version.
    #[serde(default)]
    pub path: Option<String>,
}

/// What making a server from a modpack takes.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ModpackPlan {
    pub title: String,
    /// The pack's own number, like "1.4.2" (empty if it has none).
    pub version_number: String,
    /// Fabric, Forge or NeoForge.
    pub loader: String,
    pub loader_version: String,
    /// The Minecraft version it runs.
    pub minecraft: String,
    /// Memory suggested, in MB.
    pub memory: u32,
    /// Files the server downloads.
    pub server_files: u64,
    /// Files only players need, which are left out.
    pub client_only: u64,
}

/// The Modrinth modpack a server was made from (server_status), so another app can
/// install the same pack for its players: Marble's invite links carry `version_id`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ServerModpack {
    /// Its Modrinth project.
    pub project_id: String,
    /// The pack version installed, on Modrinth.
    pub version_id: String,
    pub title: String,
    /// The pack version's number, like "1.4.2".
    pub version_number: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModpackCreate {
    /// A name for the server.
    pub name: String,
    /// A version's id, from modpack_versions. Or pass path.
    #[serde(default)]
    pub version: Option<String>,
    /// A .mrpack file on the machine (through Raptr Cloud: one uploaded with
    /// staging_upload_begin). Or pass version.
    #[serde(default)]
    pub path: Option<String>,
    /// Memory in MB; the plan's suggestion if left out.
    #[serde(default)]
    pub memory: Option<u32>,
    /// The user read and accepted the Minecraft EULA (https://aka.ms/MinecraftEULA).
    #[serde(default)]
    pub accept_eula: bool,
    /// Needed with path when an AI tool calls this: a pack file can carry mods of its
    /// own, which run on the machine. Ask the user first.
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ServerExport {
    /// The server's id, from list_servers.
    pub id: String,
    /// Where to save the .zip on the machine (an AI tool: always pass it). Leave it out
    /// to keep it in Raptr's staging folder for a day and download it with
    /// export_download (the app does, for a machine elsewhere).
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportDownload {
    /// The server's id, from list_servers.
    pub id: String,
    /// The finished export's path, from transfers_list.
    pub export: String,
    /// Where to start reading, in bytes (default 0).
    #[serde(default)]
    pub offset: u64,
    /// How many bytes to read (default and most: 1 MiB).
    #[serde(default)]
    pub length: Option<u64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShareLogPreview {
    /// The server's id, from list_servers.
    pub id: String,
    /// How many of the last lines to share (default 1000, at most 5000).
    #[serde(default)]
    pub lines: Option<u64>,
}

/// A log ready to share on mclo.gs. Nothing has been sent yet.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct LogPreview {
    /// Pass it to share_log, within 30 minutes.
    pub preview: String,
    /// Exactly what would be uploaded, with passwords, tokens, IP addresses and the home
    /// folder hidden. Show it to the user.
    pub text: String,
    /// How many lines it has.
    pub lines: u64,
    /// logs/latest.log, or console for a game that writes no log file.
    pub source: String,
    /// Earlier lines were left out.
    pub cut: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShareLog {
    /// The server's id, from list_servers.
    pub id: String,
    /// The preview's id, from share_log_preview.
    pub preview: String,
    /// Must be true when an AI tool calls this: show the user the preview's text and
    /// ask first (anyone with the link can read it).
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct LogShared {
    /// The log on mclo.gs, for anyone with the link.
    pub url: String,
}

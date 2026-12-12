//! Other games' mods (Thunderstore, uMod) and Steam Workshop items.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Where a server's mods come from, for its Mods page.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ModsInfo {
    /// thunderstore or umod.
    pub source: String,
    /// The site's name: "Thunderstore", "uMod".
    pub site: String,
    /// Mods can be added now (its mod loader is on).
    pub ready: bool,
    /// Why not, when they can't.
    pub note: Option<String>,
}

/// A server's Steam Workshop setting.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct WorkshopInfo {
    /// It takes one collection's id rather than items.
    pub collection: bool,
    /// When a change is used: restart or reinstall.
    pub apply: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GameModsSearch {
    /// The server's id, from list_servers.
    pub id: String,
    /// Words to search for; empty lists the most downloaded.
    #[serde(default)]
    pub query: String,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct GameModHit {
    /// Pass it to game_mods_install.
    pub id: String,
    pub name: String,
    pub author: String,
    pub description: String,
    pub icon: Option<String>,
    pub downloads: u64,
    pub version: Option<String>,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct InstalledGameMod {
    /// Pass it to game_mods_remove.
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    /// Its file or folder in the server's folder.
    pub path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GameModRef {
    /// The server's id, from list_servers.
    pub id: String,
    /// The mod's id, from game_mods_search or game_mods_list.
    #[serde(rename = "mod")]
    pub mod_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GameModRemove {
    /// The server's id, from list_servers.
    pub id: String,
    /// The mod's id, from game_mods_list.
    #[serde(rename = "mod")]
    pub mod_id: String,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct GameModsInstalled {
    /// What was added, dependencies included.
    pub installed: Vec<String>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct WorkshopItemView {
    pub id: String,
    pub title: Option<String>,
    pub preview: Option<String>,
    /// It's from another game's Workshop, so it won't load.
    pub other_game: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct WorkshopList {
    pub items: Vec<WorkshopItemView>,
    /// It takes one collection's id rather than items.
    pub collection: bool,
    /// When a change is used: restart or reinstall.
    pub apply: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkshopSet {
    /// The server's id, from list_servers.
    pub id: String,
    /// Workshop item ids or links (steamcommunity.com/sharedfiles/filedetails/?id=…), in
    /// load order; the whole list, replacing what's there.
    pub items: Vec<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct WorkshopSaved {
    pub items: Vec<String>,
    pub note: String,
}

// Other games' worlds ----------------------------------------------------------------

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct GameWorldView {
    pub name: String,
    /// Its files, relative to the server's folder.
    pub files: Vec<String>,
    /// Bytes.
    pub size: u64,
    /// When it was last saved (RFC 3339).
    pub modified: Option<String>,
    /// The one the server plays.
    pub active: bool,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct GameWorldsList {
    pub worlds: Vec<GameWorldView>,
    /// The setting that picks the world ("World name").
    pub setting: String,
    /// The world it's set to, even before it's made.
    pub active: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GameWorldSwitch {
    /// The server's id, from list_servers.
    pub id: String,
    /// A world from game_worlds_list, or a new name (made at the next start).
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GameWorldDelete {
    /// The server's id, from list_servers.
    pub id: String,
    /// The world, from game_worlds_list.
    pub name: String,
    /// Must be true. Ask the user first.
    #[serde(default)]
    #[schemars(extend("const" = true))]
    pub confirm: bool,
}

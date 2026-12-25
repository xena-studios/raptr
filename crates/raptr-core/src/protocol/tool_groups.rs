//! The groups `raptr mcp` offers its tools in. Every tool is in one group. `core` (what
//! hosting a server takes day to day) is always on; the rest are turned on with
//! `raptr mcp --tools core,databases` (or `--tools all`), or in the app's AI tools
//! settings. Each tool's name and schema cost an AI tool part of its context, and some
//! cap how many tools they take, so the default stays small.
//!
//! A tool that isn't named here lands in [`ToolGroup::Advanced`], so a new method never
//! grows the default set by accident.

use super::Method;

/// A group of MCP tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ToolGroup {
    /// Servers, power, the console, files, players, add-ons, backups, schedules,
    /// settings, updates and crash help. Always on.
    Core,
    /// Minecraft worlds, and other games' worlds, mods and Steam Workshop items.
    Games,
    /// Database hosts and databases.
    Databases,
    /// Servers described in Git (blueprints).
    Blueprints,
    /// Addresses, reachability checks, UPnP and playit.gg sharing.
    Network,
    /// Everything else: more file and backup tools, backup destinations, imports,
    /// exports, modpacks, eggs, versions, activity and container engines.
    Advanced,
}

impl ToolGroup {
    pub const ALL: [ToolGroup; 6] = [
        ToolGroup::Core,
        ToolGroup::Games,
        ToolGroup::Databases,
        ToolGroup::Blueprints,
        ToolGroup::Network,
        ToolGroup::Advanced,
    ];

    /// Its name for `--tools` and the settings.
    pub const fn name(self) -> &'static str {
        match self {
            ToolGroup::Core => "core",
            ToolGroup::Games => "games",
            ToolGroup::Databases => "databases",
            ToolGroup::Blueprints => "blueprints",
            ToolGroup::Network => "network",
            ToolGroup::Advanced => "advanced",
        }
    }

    /// What's in it, in a few words.
    pub const fn about(self) -> &'static str {
        match self {
            ToolGroup::Core => {
                "servers, start and stop, console, files, players, add-ons, backups, \
                 schedules, settings, updates and crash help (always on)"
            }
            ToolGroup::Games => {
                "Minecraft worlds, and other games' worlds, mods and Steam Workshop items"
            }
            ToolGroup::Databases => "database hosts and databases",
            ToolGroup::Blueprints => "servers described in Git",
            ToolGroup::Network => "addresses, reachability checks, UPnP and playit.gg sharing",
            ToolGroup::Advanced => {
                "more file and backup tools, backup destinations, imports and exports, \
                 modpacks, eggs, game versions, activity and container engines"
            }
        }
    }

    pub fn from_name(name: &str) -> Option<ToolGroup> {
        ToolGroup::ALL.into_iter().find(|g| g.name() == name)
    }
}

/// The core tools: what hosting a server takes day to day.
const CORE: &[&str] = &[
    "list_servers",
    "server_status",
    "eggs_search",
    "versions",
    "create_server",
    "delete_server",
    "start",
    "stop",
    "restart",
    "kill",
    "send_command",
    "console_tail",
    "list_files",
    "read_file",
    "write_file",
    "delete_file",
    "addons_search",
    "addons_install",
    "addons_list",
    "addon_remove",
    "players_list",
    "player_action",
    "backups_list",
    "backup_create",
    "backup_restore",
    "schedules_list",
    "schedule_templates",
    "schedule_save",
    "server_settings",
    "server_settings_set",
    "update_check",
    "update_server",
    "apply_fix",
    "share_log_preview",
    "share_log",
    "doctor",
];

const GAMES: &[&str] = &[
    "worlds_list",
    "world_switch",
    "world_reset",
    "world_seed",
    "game_mods_search",
    "game_mods_list",
    "game_mods_install",
    "game_mods_remove",
    "game_worlds_list",
    "game_world_switch",
    "game_world_delete",
    "workshop_list",
    "workshop_set",
];

const NETWORK: &[&str] = &[
    "network_info",
    "connection_test",
    "router_info",
    "network_check",
    "port_check",
    "upnp_mappings",
    "upnp_forward",
    "upnp_unforward",
    "domain_check",
    "server_list_ping",
    "playit_account",
    "playit_share",
    "playit_unshare",
];

/// The group the method called `name` is in.
pub fn tool_group(name: &str) -> ToolGroup {
    if CORE.contains(&name) {
        ToolGroup::Core
    } else if GAMES.contains(&name) {
        ToolGroup::Games
    } else if name.starts_with("db_host") || name.starts_with("database") {
        ToolGroup::Databases
    } else if name.starts_with("blueprint_") || name == "github_status" {
        ToolGroup::Blueprints
    } else if NETWORK.contains(&name) || name.starts_with("playit_") {
        ToolGroup::Network
    } else {
        ToolGroup::Advanced
    }
}

impl Method {
    /// The group `raptr mcp` offers it in.
    pub fn tool_group(&self) -> ToolGroup {
        tool_group(self.name)
    }
}

/// Reads a list of groups like `core,databases` (or `all`), with core always in.
/// Blank parts are skipped; an unknown name is an error that lists the names.
pub fn parse_tool_groups<'a>(
    names: impl IntoIterator<Item = &'a str>,
) -> Result<Vec<ToolGroup>, String> {
    let mut groups = vec![ToolGroup::Core];
    for name in names {
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }
        if name == "all" {
            return Ok(ToolGroup::ALL.to_vec());
        }
        let group = ToolGroup::from_name(&name).ok_or_else(|| {
            format!(
                "no tool group {name:?}: use all, or some of {}",
                ToolGroup::ALL.map(ToolGroup::name).join(", ")
            )
        })?;
        if !groups.contains(&group) {
            groups.push(group);
        }
    }
    groups.sort();
    Ok(groups)
}

/// The `raptr mcp` arguments that offer `groups`: `["mcp"]` for core alone, else with
/// `--tools core,…` (or `--tools all`).
pub fn mcp_args(groups: &[ToolGroup]) -> Vec<String> {
    let mut groups = groups.to_vec();
    if !groups.contains(&ToolGroup::Core) {
        groups.push(ToolGroup::Core);
    }
    groups.sort();
    groups.dedup();
    let mut args = vec!["mcp".to_string()];
    if groups.len() == ToolGroup::ALL.len() {
        args.extend(["--tools".into(), "all".into()]);
    } else if groups.len() > 1 {
        let list: Vec<&str> = groups.iter().map(|g| g.name()).collect();
        args.extend(["--tools".into(), list.join(",")]);
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::METHODS;

    fn tools_in(group: ToolGroup) -> Vec<&'static str> {
        METHODS
            .iter()
            .filter(|m| m.tool && m.tool_group() == group)
            .map(|m| m.name)
            .collect()
    }

    /// The default stays small, every group has tools, and every name listed above is
    /// a real tool (a renamed method can't silently drop out of core).
    #[test]
    fn the_groups_split_the_tools() {
        let core = tools_in(ToolGroup::Core);
        assert!((25..=40).contains(&core.len()), "{} core tools", core.len());
        for group in ToolGroup::ALL {
            assert!(!tools_in(group).is_empty(), "{group:?} is empty");
        }
        for name in CORE.iter().chain(GAMES).chain(NETWORK) {
            let method = crate::protocol::method_named(name)
                .unwrap_or_else(|| panic!("{name} isn't a method"));
            assert!(method.tool, "{name} isn't a tool");
        }
        let all: usize = ToolGroup::ALL.iter().map(|g| tools_in(*g).len()).sum();
        assert_eq!(all, METHODS.iter().filter(|m| m.tool).count());
        assert_eq!(tool_group("database_query"), ToolGroup::Databases);
        assert_eq!(tool_group("db_host_create"), ToolGroup::Databases);
        assert_eq!(tool_group("start_without_databases"), ToolGroup::Advanced);
        assert_eq!(tool_group("playit_share"), ToolGroup::Network);
        assert_eq!(tool_group("something_new"), ToolGroup::Advanced);
    }

    #[test]
    fn group_lists_parse() {
        assert_eq!(parse_tool_groups([]).unwrap(), vec![ToolGroup::Core]);
        assert_eq!(
            parse_tool_groups("databases, core,,Network".split(',')).unwrap(),
            vec![ToolGroup::Core, ToolGroup::Databases, ToolGroup::Network]
        );
        assert_eq!(
            parse_tool_groups(["core", "all"]).unwrap(),
            ToolGroup::ALL.to_vec()
        );
        let err = parse_tool_groups(["dbs"]).unwrap_err();
        assert!(err.contains("databases"), "{err}");
    }

    #[test]
    fn args_name_only_what_core_lacks() {
        assert_eq!(mcp_args(&[]), ["mcp"]);
        assert_eq!(mcp_args(&[ToolGroup::Core]), ["mcp"]);
        assert_eq!(
            mcp_args(&[ToolGroup::Databases]),
            ["mcp", "--tools", "core,databases"]
        );
        assert_eq!(mcp_args(&ToolGroup::ALL), ["mcp", "--tools", "all"]);
    }
}

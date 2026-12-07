//! The MCP tools: one per control method, with their input schemas and the short text
//! summaries the model reads.

use serde_json::{Value, json};

// Tools --------------------------------------------------------------------------

pub(super) struct Tool {
    pub(super) name: &'static str,
    description: &'static str,
    /// Properties: (name, JSON type, description, required).
    params: &'static [(&'static str, &'static str, &'static str, bool)],
}

const ID: (&str, &str, &str, bool) = ("id", "string", "The server's id, from list_servers.", true);
const CONFIRM: (&str, &str, &str, bool) = (
    "confirm",
    "boolean",
    "Must be true. Ask the user first.",
    true,
);
const KIND: (&str, &str, &str, bool) = (
    "kind",
    "string",
    "plugin, mod or datapack. Optional when the server takes only one kind.",
    false,
);

pub(super) const TOOLS: &[Tool] = &[
    Tool {
        name: "list_servers",
        description: "List the game servers in Raptr: id, game, version, state (running, stopped, starting, crashed, installing…), port and players.",
        params: &[],
    },
    Tool {
        name: "server_status",
        description: "One server in detail: state, last error and (after a crash or failed install) a diagnosis in plain words with a suggested fix, players (with names), port and the address to join, memory and CPU, folder, and which add-on kinds it takes.",
        params: &[ID],
    },
    Tool {
        name: "eggs_search",
        description: "Search every kind of server Raptr can make: the egg library (games and apps, e.g. \"paper\", \"valheim\", \"redis\", \"teamspeak\", \"minecraft proxy\") and eggs the user imported. Each entry has its egg id, category, how it runs here (\"runs\": native on this computer and/or container), whether this computer's CPU can run it, its EULA and its settings (variables), plus matching presets (ready-made Minecraft setups such as \"Survival with friends\"). Pass an entry's egg to create_server, or a preset's id as \"preset\".",
        params: &[
            (
                "query",
                "string",
                "Words to look for in names and descriptions; empty lists everything.",
                false,
            ),
            (
                "category",
                "string",
                "minecraft, games, voice, apps or other.",
                false,
            ),
            ("limit", "integer", "At most this many (default 20).", false),
        ],
    },
    Tool {
        name: "versions",
        description: "Game versions an egg that runs on this computer offers (Paper, Fabric, Forge, Vanilla, …), newest first; stable only unless include_unstable.",
        params: &[
            (
                "egg",
                "string",
                "The egg, from eggs_search (e.g. minecraft/paper).",
                true,
            ),
            (
                "include_unstable",
                "boolean",
                "Include snapshots and pre-releases.",
                false,
            ),
            ("limit", "integer", "At most this many (default 50).", false),
        ],
    },
    Tool {
        name: "create_server",
        description: "Make a new server from an egg (or a preset) and start installing it (downloads happen in the background). Returns its id. Poll server_status until it's \"stopped\" (installed) or \"install_failed\". If it has a EULA, show it to the user and only pass accept_eula when they agree.",
        params: &[
            ("name", "string", "A name for the server.", true),
            (
                "egg",
                "string",
                "The egg, from eggs_search (e.g. minecraft/paper, steam/valheim, software/redis).",
                false,
            ),
            (
                "version",
                "string",
                "The game version, for eggs that run on this computer; defaults to the newest stable one.",
                false,
            ),
            (
                "values",
                "object",
                "Settings by key, from eggs_search's variables (e.g. {\"MEMORY\": \"4096\", \"PORT\": \"25565\"}); missing ones get defaults.",
                false,
            ),
            (
                "accept_eula",
                "boolean",
                "The user read and accepted the EULA.",
                false,
            ),
            (
                "backend",
                "string",
                "native (on this computer) or container. Leave it out to let Raptr pick: native when the egg runs that way here.",
                false,
            ),
            (
                "preset",
                "string",
                "A preset id, from eggs_search's presets (e.g. survival-with-friends): its egg, settings, add-ons and backups.",
                false,
            ),
        ],
    },
    Tool {
        name: "egg_import",
        description: "Import an egg so servers can be made from it: a Pterodactyl or Pelican egg (PTDL_v1/PTDL_v2, JSON or YAML) or a Raptr egg folder, from a path on this computer or an https URL. Returns its egg id for create_server and anything that couldn't be translated.",
        params: &[
            (
                "path",
                "string",
                "A file or egg folder on this computer.",
                false,
            ),
            ("url", "string", "An https address of an egg file.", false),
        ],
    },
    Tool {
        name: "egg_export",
        description: "An egg as Pterodactyl egg JSON (PTDL_v2), which imports into a Pterodactyl or Pelican panel. Raptr's own features ride along in an x-raptr key unless plain.",
        params: &[
            ("egg", "string", "The egg, from eggs_search.", true),
            ("plain", "boolean", "Leave Raptr's x-raptr key out.", false),
        ],
    },
    Tool {
        name: "import_server",
        description: "Bring an existing server into Raptr: a server folder on this computer, or a .zip/.tar.gz of one (a Pterodactyl backup, a Raptr export). Raptr detects the type (Paper, Purpur, Spigot, Fabric, Forge, NeoForge, Vanilla, Velocity, Bedrock; other jars run as a custom Java server) and version, copies the files in (never moving the original) with its worlds, plugins, mods and settings, then installs. If it has a EULA, show it to the user and only pass accept_eula when they agree.",
        params: &[
            (
                "path",
                "string",
                "The server folder or archive, as a full path.",
                true,
            ),
            ("name", "string", "A name; defaults to the folder's.", false),
            (
                "version",
                "string",
                "The game version, when Raptr can't tell it from the files.",
                false,
            ),
            (
                "accept_eula",
                "boolean",
                "The user read and accepted the game's EULA.",
                false,
            ),
        ],
    },
    Tool {
        name: "delete_server",
        description: "Delete a stopped server and its whole folder, worlds included. Backups are kept. Destructive: ask the user first.",
        params: &[ID, CONFIRM],
    },
    Tool {
        name: "start",
        description: "Start a server. It goes to \"starting\", then \"running\" when ready; poll server_status and read console_tail.",
        params: &[ID],
    },
    Tool {
        name: "stop",
        description: "Stop a server gracefully (saves the world). It's killed if it hasn't exited in 30 seconds.",
        params: &[ID],
    },
    Tool {
        name: "restart",
        description: "Stop a server gracefully, then start it again.",
        params: &[ID],
    },
    Tool {
        name: "kill",
        description: "End a server's process right away. Unsaved changes are lost; use stop unless it's stuck.",
        params: &[ID],
    },
    Tool {
        name: "send_command",
        description: "Type a command into a running server's console (e.g. \"say hi\", \"op Steve\", \"whitelist add Alex\"). Read the answer with console_tail, passing the returned cursor as since.",
        params: &[
            ID,
            (
                "command",
                "string",
                "One console command, without a leading slash.",
                true,
            ),
        ],
    },
    Tool {
        name: "console_tail",
        description: "Recent console output of a server. Without since: the last N lines. With since (a cursor from an earlier call): only newer lines. Returns a cursor to pass next time.",
        params: &[
            ID,
            (
                "lines",
                "integer",
                "How many lines (default 100, max 2000).",
                false,
            ),
            ("since", "integer", "Only lines after this cursor.", false),
        ],
    },
    Tool {
        name: "list_files",
        description: "List a folder in a server's files. Paths are relative to the server's folder.",
        params: &[
            ID,
            (
                "path",
                "string",
                "The folder (\"\" or omitted for the top).",
                false,
            ),
        ],
    },
    Tool {
        name: "read_file",
        description: "Read a text file in a server's folder (up to 1 MB), e.g. server.properties or logs/latest.log.",
        params: &[
            ID,
            (
                "path",
                "string",
                "The file, relative to the server's folder.",
                true,
            ),
        ],
    },
    Tool {
        name: "write_file",
        description: "Write a text file in a server's folder (replacing it). Config changes apply on the next start. Stop the server before editing world files.",
        params: &[
            ID,
            (
                "path",
                "string",
                "The file, relative to the server's folder.",
                true,
            ),
            ("content", "string", "The whole new text.", true),
        ],
    },
    Tool {
        name: "delete_file",
        description: "Move a file or folder in a server's folder to its trash (restorable for 7 days). Ask the user first.",
        params: &[ID, ("path", "string", "The file or folder.", true), CONFIRM],
    },
    Tool {
        name: "addons_search",
        description: "Search Modrinth for plugins, mods or datapacks that fit a server's game version and loader.",
        params: &[
            ID,
            KIND,
            ("query", "string", "Search words.", false),
            (
                "sort",
                "string",
                "relevance (default), downloads or updated.",
                false,
            ),
        ],
    },
    Tool {
        name: "addons_install",
        description: "Install an add-on from Modrinth (and what it requires) into a server. Loads on the next start.",
        params: &[
            ID,
            KIND,
            (
                "project",
                "string",
                "The Modrinth project id or slug, from addons_search.",
                true,
            ),
        ],
    },
    Tool {
        name: "addons_list",
        description: "The add-ons installed in a server, as Modrinth knows them, optionally with available updates.",
        params: &[
            ID,
            KIND,
            (
                "check_updates",
                "boolean",
                "Also ask Modrinth for updates (slower).",
                false,
            ),
        ],
    },
    Tool {
        name: "backups_list",
        description: "A server's backups, newest first.",
        params: &[ID],
    },
    Tool {
        name: "backup_create",
        description: "Back a server up now. A running Minecraft server keeps running while it's copied.",
        params: &[ID],
    },
    Tool {
        name: "backup_restore",
        description: "Replace a stopped server's files with a backup (the current files are backed up first). Destructive: ask the user first.",
        params: &[
            ID,
            (
                "name",
                "string",
                "The backup's name, from backups_list.",
                true,
            ),
            CONFIRM,
        ],
    },
    Tool {
        name: "update_check",
        description: "Whether a newer build of the server's game version is out (Paper/Purpur/Folia/Velocity builds, Fabric loader, Forge/NeoForge, Bedrock), and whether a newer game version exists (reported only: changing version is the user's call). Cached for a few hours unless force is true.",
        params: &[
            ID,
            (
                "force",
                "boolean",
                "Ask the provider now instead of using the last answer.",
                false,
            ),
        ],
    },
    Tool {
        name: "update_server",
        description: "Safely update the server to the newest build of its game version: warns players and stops it, backs up, installs, starts it and watches it for a minute, rolling back to the backup automatically if it doesn't run. Not destructive, so no confirm. Returns at once; follow with console_tail and server_status.",
        params: &[ID],
    },
    Tool {
        name: "settings_get",
        description: "Raptr's app settings and data folder.",
        params: &[],
    },
    // Minecraft players and worlds.
    Tool {
        name: "players_list",
        description: "A Minecraft server's players: who's online, whether the whitelist is on, and the whitelist, operators and bans (Bedrock: the allowlist).",
        params: &[ID],
    },
    Tool {
        name: "player_action",
        description: "Change a Minecraft player's access: kick, ban, unban, op, deop, whitelist_add, whitelist_remove, or whitelist_on/whitelist_off (no player). Uses console commands while the server runs and edits its files while it's stopped. Returns outcome (done, unchanged, failed, sent) and the server's message. Bedrock: allowlist and kick only.",
        params: &[
            ID,
            (
                "action",
                "string",
                "kick, ban, unban, op, deop, whitelist_add, whitelist_remove, whitelist_on or whitelist_off.",
                true,
            ),
            (
                "player",
                "string",
                "The player's name (not needed for whitelist_on/off).",
                false,
            ),
            ("reason", "string", "For kick and ban.", false),
        ],
    },
    Tool {
        name: "worlds_list",
        description: "A Minecraft server's worlds (folders with level.dat): name, folders, size, last played, which one is active, and the seed set for new worlds.",
        params: &[ID],
    },
    Tool {
        name: "world_switch",
        description: "Make another world the one a stopped Minecraft server plays (sets level-name). Takes effect at the next start.",
        params: &[
            ID,
            (
                "world",
                "string",
                "The world's name, from worlds_list.",
                true,
            ),
        ],
    },
    Tool {
        name: "world_reset",
        description: "Back up a stopped Minecraft server, then delete a world so a new one is made at the next start. Destructive: ask the user first.",
        params: &[
            ID,
            (
                "world",
                "string",
                "The world's name; defaults to the active one.",
                false,
            ),
            (
                "seed",
                "string",
                "A seed for the new world (empty for random).",
                false,
            ),
            CONFIRM,
        ],
    },
    Tool {
        name: "world_seed",
        description: "Set the seed (level-seed) for worlds made from now on; existing worlds don't change. Empty for random.",
        params: &[ID, ("seed", "string", "The seed.", true)],
    },
];

/// Tools that change nothing, so calling one twice is harmless.
pub(super) fn read_only(name: &str) -> bool {
    matches!(
        name,
        "list_servers"
            | "server_status"
            | "eggs_search"
            | "versions"
            | "egg_export"
            | "console_tail"
            | "list_files"
            | "read_file"
            | "addons_search"
            | "addons_list"
            | "backups_list"
            | "update_check"
            | "settings_get"
            | "players_list"
            | "worlds_list"
    )
}

pub(super) fn tools() -> Vec<Value> {
    TOOLS
        .iter()
        .map(|t| {
            let mut properties = serde_json::Map::new();
            let mut required = Vec::new();
            for (name, kind, description, needed) in t.params {
                let mut schema = json!({ "type": kind, "description": description });
                if *name == "confirm" {
                    schema["const"] = json!(true);
                }
                if *kind == "object" {
                    schema["additionalProperties"] = json!({ "type": "string" });
                }
                properties.insert(name.to_string(), schema);
                if *needed {
                    required.push(*name);
                }
            }
            let destructive = t.params.iter().any(|p| p.0 == "confirm");
            let read_only = read_only(t.name);
            json!({
                "name": t.name,
                "description": t.description,
                "inputSchema": {
                    "type": "object",
                    "properties": properties,
                    "required": required,
                    "additionalProperties": false,
                },
                "annotations": {
                    "readOnlyHint": read_only,
                    "destructiveHint": destructive,
                },
            })
        })
        .collect()
}

/// Short text for the model; the full JSON goes in `structuredContent`.
pub(super) fn summarize(tool: &str, v: &Value) -> String {
    let s = |v: &Value| match v {
        Value::String(s) => s.clone(),
        Value::Null => "-".into(),
        other => other.to_string(),
    };
    match tool {
        "list_servers" => {
            let servers = v.as_array().map(Vec::as_slice).unwrap_or_default();
            if servers.is_empty() {
                return "No servers yet. Use eggs_search and create_server to make one.".into();
            }
            servers
                .iter()
                .map(|x| {
                    let players = x["players"]
                        .as_object()
                        .map(|p| format!(", {}/{} players", s(&p["online"]), s(&p["max"])))
                        .unwrap_or_default();
                    format!(
                        "{} ({} {} {}): {}, port {}{players}",
                        s(&x["id"]),
                        s(&x["game"]),
                        s(&x["recipe"]),
                        s(&x["version"]),
                        s(&x["state"]),
                        s(&x["port"])
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        "server_status" | "start" | "stop" | "restart" | "kill" => {
            let mut out = format!("{} is {}", s(&v["id"]), s(&v["state"]));
            if let Some(address) = v["address"].as_str() {
                out.push_str(&format!(" at {address}"));
            }
            if let Some(p) = v["players"].as_object() {
                out.push_str(&format!(", {}/{} players", s(&p["online"]), s(&p["max"])));
            }
            if v["memory_mb"].is_number() {
                out.push_str(&format!(
                    ", {} MB memory, {}% CPU",
                    s(&v["memory_mb"]),
                    v["cpu_percent"]
                        .as_f64()
                        .map_or_else(|| "?".to_string(), |c| format!("{c:.1}"))
                ));
            }
            if let Some(e) = v["last_error"].as_str() {
                out.push_str(&format!(". Last error: {e}"));
            }
            if let Some(d) = v["diagnosis"].as_object() {
                out.push_str(&format!(
                    ". Diagnosis: {}. {}",
                    s(&d["title"]),
                    s(&d["explanation"])
                ));
                if let Some(fix) = d["fix_label"].as_str() {
                    out.push_str(&format!(" Suggested fix: {fix} ({})", d["fix"]));
                }
            }
            out
        }
        "console_tail" => {
            let lines: Vec<String> = v["lines"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .map(|l| s(&l["text"]))
                .collect();
            let mut out = if lines.is_empty() {
                "(no new console lines)".to_string()
            } else {
                lines.join("\n")
            };
            out.push_str(&format!("\n[cursor {}]", s(&v["cursor"])));
            out
        }
        "read_file" => s(&v["content"]),
        "list_files" => v
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|e| {
                if e["is_dir"] == true {
                    format!("{}/", s(&e["path"]))
                } else {
                    format!("{} ({} bytes)", s(&e["path"]), s(&e["size"]))
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => v.to_string(),
    }
}

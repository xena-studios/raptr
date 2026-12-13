//! `native:` in an egg: how to run it on this computer, without a container. It holds
//! the same fields a built-in server type always had: where versions and downloads come
//! from (`provider`), the Java it needs, the start command (per OS when it differs), its
//! settings, the config files Raptr edits, add-ons and backup commands.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::Egg;
use crate::catalog::recipe::{
    Addons, BackupCommands, ConfigFile, ConsolePlayers, Eula, Feature, GameWorlds, ProviderKind,
    Recipe, RuntimeKind, Startup, SteamApp, Variable,
};

/// The shape of `native:`, for the JSON Schema. The engine reads it as a [`Recipe`].
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
pub struct Native {
    /// What players see it as: `Minecraft: Java Edition`, `Terraria`, …
    pub game: String,
    /// The built-in code that lists versions and finds downloads: `papermc`, `mojang`,
    /// `fabric`, `forge`, `neoforge`, `purpur`, `velocity`, `bedrock`, `steamcmd`,
    /// `terraria`, or `none`.
    #[serde(default)]
    pub provider: ProviderKind,
    /// `java` downloads the Java the version needs; `none` runs the server as it is.
    #[serde(default)]
    pub runtime: RuntimeKind,
    /// A licence the user accepts before the server is made.
    #[serde(default)]
    pub eula: Option<Eula>,
    /// `windows`, `macos`, `linux`.
    #[serde(default)]
    pub platforms: Vec<String>,
    /// `command` (`{{java}}`, `{{jvm_flags}}`, `{{server_dir}}` and the variables are
    /// filled in), `done` (every part in one line means it's up) and `stop`.
    pub startup: Startup,
    #[serde(default)]
    pub variables: Vec<Variable>,
    #[serde(default)]
    pub config_files: Vec<ConfigFile>,
    #[serde(default)]
    pub backup: Option<BackupCommands>,
    #[serde(default)]
    pub addons: Vec<Addons>,
    /// For `provider: steamcmd`.
    #[serde(default)]
    pub steam: Option<SteamApp>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Files made executable after an install.
    #[serde(default)]
    pub executables: Vec<String>,
    /// Files a reinstall or update must not overwrite.
    #[serde(default)]
    pub keep_files: Vec<String>,
    /// Folders made on install.
    #[serde(default)]
    pub folders: Vec<String>,
    /// CPU types it runs on; empty means any.
    #[serde(default)]
    pub arch: Vec<String>,
    /// `false` when the game's console takes no commands (it has none, or it reads
    /// none from its input): Raptr says so instead of typing into nothing.
    #[serde(default)]
    pub commands: Option<bool>,
    /// What backups leave out, relative to the server's folder (`*` within a name):
    /// the game's own files, which a reinstall puts back. A restore leaves them as they
    /// are. Steam games also leave out `steamcmd` and `steamapps`.
    #[serde(default)]
    pub backup_skip: Vec<String>,
    /// Players counted from console lines, for games with no query to ask.
    #[serde(default)]
    pub console_players: Option<ConsolePlayers>,
    /// Where its worlds are and the setting that picks one, for games other than
    /// Minecraft.
    #[serde(default)]
    pub worlds: Option<GameWorlds>,
    /// The command that tells every player something, with `{text}` for the message:
    /// `say {text}`, `ServerChat {text}`. Minecraft has `say` without it.
    #[serde(default)]
    pub announce: Option<String>,
}

/// The id of the server type an egg's `native:` makes: its library id with a dash
/// (`minecraft/paper` → `minecraft-paper`).
pub fn native_id(library_id: &str) -> String {
    library_id.replace('/', "-")
}

/// The name people see: the egg's, without the `Minecraft: ` prefix.
pub fn short_name(egg: &Egg) -> String {
    egg.name
        .strip_prefix("Minecraft: ")
        .unwrap_or(&egg.name)
        .to_string()
}

/// The first sentence of the egg's description.
pub fn first_sentence(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default().trim();
    match line.find(". ") {
        Some(i) => line[..=i].to_string(),
        None => line.to_string(),
    }
}

/// Turns an egg's `native:` into the server type that runs on this computer, with the
/// id `id`. `None` when the egg has no `native:`.
pub fn compile(egg: &Egg, id: &str) -> Option<Result<Recipe, String>> {
    let Value::Object(mut fields) = egg.native.clone()? else {
        return Some(Err("native: must be a mapping".into()));
    };
    fields.insert("id".into(), id.into());
    fields.insert("name".into(), short_name(egg).into());
    fields.insert(
        "description".into(),
        first_sentence(egg.description.as_deref().unwrap_or_default()).into(),
    );
    fields.insert("backends".into(), json!(["native"]));
    fields
        .entry("platforms")
        .or_insert_with(|| json!(["windows", "macos", "linux"]));
    Some(
        serde_json::from_value::<Recipe>(Value::Object(fields))
            .map_err(|e| format!("native: {e}"))
            .and_then(|mut recipe| {
                // `raptr.console` holds for both ways of running, unless `native:` says.
                if let Some(hooks) = &egg.raptr.backup {
                    recipe.backup_skip.extend(hooks.skip.iter().cloned());
                }
                if recipe.provider == crate::catalog::recipe::ProviderKind::Steamcmd {
                    recipe.skip_steam_files();
                }
                super::compile::mark_admin_ports(&mut recipe.variables, &egg.raptr.admin_ports);
                if recipe.worlds.is_none() {
                    recipe.worlds = egg.raptr.worlds.clone();
                }
                if recipe.console_players.is_none() {
                    recipe.console_players = egg
                        .raptr
                        .players
                        .as_ref()
                        .and_then(super::compile::console_players);
                }
                if let Some(console) = &egg.raptr.console {
                    recipe.commands = recipe.commands.or(console.commands);
                    recipe.announce = recipe.announce.take().or(console.announce.clone());
                }
                if recipe.startup.stop_timeout.is_none() {
                    recipe.startup.stop_timeout = egg
                        .raptr
                        .stop_timeout
                        .as_ref()
                        .and_then(super::compile::duration_secs);
                }
                recipe.validate()?;
                recipe.features = Feature::listed(&egg.features);
                Ok(recipe)
            }),
    )
}

/// Puts `native:`'s keys in one readable order (unknown keys last, as they were), so
/// every egg is written the same way.
pub fn canonical(value: &mut Value) {
    const TOP: &[&str] = &[
        "game",
        "provider",
        "runtime",
        "eula",
        "platforms",
        "arch",
        "steam",
        "startup",
        "variables",
        "config_files",
        "addons",
        "backup",
        "env",
        "executables",
        "keep_files",
        "folders",
        "commands",
        "backup_skip",
        "console_players",
        "worlds",
        "announce",
    ];
    const STARTUP: &[&str] = &["command", "done", "done_any", "stop"];
    const VARIABLE: &[&str] = &[
        "key", "label", "help", "type", "default", "options", "min", "max", "min_len", "max_len",
        "pattern", "required", "protocol", "advanced", "hidden",
    ];
    const CONFIG_FILE: &[&str] = &["path", "format", "set"];
    const ADDONS: &[&str] = &["kind", "loaders", "folder"];
    const BACKUP: &[&str] = &["pause", "wait_for", "resume"];

    order(value, TOP);
    let Some(fields) = value.as_object_mut() else {
        return;
    };
    if let Some(v) = fields.get_mut("startup") {
        order(v, STARTUP);
    }
    if let Some(v) = fields.get_mut("backup") {
        order(v, BACKUP);
    }
    for (key, keys) in [
        ("variables", VARIABLE),
        ("config_files", CONFIG_FILE),
        ("addons", ADDONS),
    ] {
        if let Some(Value::Array(list)) = fields.get_mut(key) {
            for item in list {
                order(item, keys);
            }
        }
    }
}

fn order(value: &mut Value, keys: &[&str]) {
    let Value::Object(fields) = value else {
        return;
    };
    let mut sorted = serde_json::Map::new();
    for key in keys {
        if let Some(v) = fields.remove(*key) {
            sorted.insert((*key).to_string(), v);
        }
    }
    sorted.append(fields);
    *fields = sorted;
}

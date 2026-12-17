//! Eggs: what a kind of server is and how to install and start it.
//!
//! Raptr's eggs (`RPTR_v2`) are Pterodactyl's `PTDL_v2` eggs written as YAML, field for
//! field, with three differences: the `config` sections are YAML rather than JSON inside
//! strings, the install script lives next to the egg as `install.sh`, and a `raptr:`
//! block holds Raptr's own features (CPU types, player counts, add-ons, backup hooks, …).
//! One egg is a folder:
//!
//! ```text
//! eggs/<category>/<name>/
//!   egg.yaml     this model
//!   install.sh   the install script (optional)
//!   icon.png     96 px (optional)
//! ```
//!
//! [`ptdl`] reads Pterodactyl and Pelican eggs into this model and writes it back out as
//! `PTDL_v2` JSON; [`compile`] turns an egg into the [`Recipe`](crate::Recipe) the engine
//! runs.

pub mod compile;
pub mod lint;
pub mod native;
pub mod ptdl;

use indexmap::IndexMap;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use compile::{LibraryHints, compile, convert, library_stub};

/// The format this model reads and writes, in `meta.version`.
pub const FORMAT: &str = "RPTR_v2";
/// The egg file in an egg's folder.
pub const EGG_FILE: &str = "egg.yaml";
/// The install script in an egg's folder.
pub const INSTALL_FILE: &str = "install.sh";
/// The icon in an egg's folder.
pub const ICON_FILE: &str = "icon.png";
/// Where the published JSON Schema lives, for eggs outside this repository.
pub const SCHEMA_URL: &str =
    "https://raw.githubusercontent.com/xena-studios/raptr/main/eggs/egg.schema.json";

/// A Raptr egg (`egg.yaml`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Egg {
    pub meta: Meta,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Pterodactyl's features (`eula`, `java_version`, `pid_limit`, `steam_disk_space`,
    /// …) and Raptr's, which give a server its pages: `players` and `worlds` (Minecraft
    /// Java and Bedrock), `properties` (server.properties, setting by setting) and
    /// `tuning` (the optimizer, Minecraft Java). Pterodactyl ignores Raptr's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<String>,
    /// The images a server can run in, by label; the first is the default.
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub docker_images: IndexMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub file_denylist: Vec<String>,
    /// The start command in a container; `{{VARIABLE}}` placeholders are filled in.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub startup: String,
    #[serde(default, skip_serializing_if = "Config::is_empty")]
    pub config: Config,
    #[serde(default, skip_serializing_if = "Scripts::is_empty")]
    pub scripts: Scripts,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<Variable>,
    /// Raptr's features for this egg.
    #[serde(default, skip_serializing_if = "Settings::is_empty")]
    pub raptr: Settings,
    /// How to run it on this computer, without a container ([`native::Native`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<native::Native>")]
    pub native: Option<Value>,
    /// Anything else the egg had, kept so import and export lose nothing.
    #[serde(flatten)]
    #[schemars(skip)]
    pub extra: IndexMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Meta {
    /// `RPTR_v2`.
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_url: Option<String>,
}

/// Pterodactyl's `config`, as YAML instead of JSON strings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Config {
    /// Config files to edit before a start: `path: {parser, find: {key: value}}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Value>,
    /// `done`: the console line (or lines) that mean the server is up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logs: Option<Value>,
    /// The console command that stops the server (`^C` for a signal); `stop` unless
    /// said otherwise.
    #[serde(default = "stop", skip_serializing_if = "is_stop")]
    pub stop: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            files: None,
            startup: None,
            logs: None,
            stop: stop(),
        }
    }
}

impl Config {
    fn is_empty(&self) -> bool {
        *self == Config::default()
    }
}

fn stop() -> String {
    "stop".into()
}

fn is_stop(value: &str) -> bool {
    value == "stop"
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Scripts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installation: Option<Installation>,
}

impl Scripts {
    fn is_empty(&self) -> bool {
        self.installation.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Installation {
    /// The script's file next to the egg (`install.sh`).
    pub script: String,
    /// The image the script runs in.
    pub container: String,
    /// The shell that runs it (`bash`, `ash`).
    pub entrypoint: String,
}

/// One setting a server of this kind takes, passed to it as an environment variable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Variable {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub env_variable: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub default_value: String,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub user_viewable: bool,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub user_editable: bool,
    /// Laravel validation rules: `required|integer|between:1,255`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rules: String,
    /// How the panel shows it; `text` unless said otherwise.
    #[serde(default = "text", skip_serializing_if = "is_text")]
    pub field_type: String,
    #[serde(flatten)]
    #[schemars(skip)]
    pub extra: IndexMap<String, Value>,
}

fn yes() -> bool {
    true
}

fn text() -> String {
    "text".into()
}

fn is_text(value: &str) -> bool {
    value == "text"
}

fn is_true(value: &bool) -> bool {
    *value
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Raptr's features for an egg (`raptr:` in `egg.yaml`, `x-raptr` in exported JSON).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Settings {
    /// CPU types the server runs on: `amd64`, `arm64`. Empty means any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arch: Vec<String>,
    /// The port players join on, when it isn't the library's guess for its kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<GamePort>,
    /// Port variables that only admin tools use (a web admin panel, a remote API, a
    /// query console): they're never forwarded on the router or opened beyond this
    /// computer. RCON, telnet, web admin, txAdmin, SSH/HTTP query, management and
    /// remote API ports are found by their names without it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub admin_ports: Vec<String>,
    /// How long a stop may take before the server is killed: `90s`, `3m` (30 seconds
    /// when left out). Games that save a big world on the way out need longer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_timeout: Option<Value>,
    /// What the game's console takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub console: Option<ConsoleSettings>,
    /// How to count players.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub players: Option<PlayerQuery>,
    /// `plugins`, `mods`, `datapacks` from Modrinth, and where they go.
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub addons: IndexMap<String, AddonSettings>,
    /// Console commands around a backup of a running server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup: Option<BackupHooks>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install: Option<InstallSettings>,
    /// Steam Workshop items: the setting holding them, and when a change is used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workshop: Option<Value>,
    /// Where the game keeps its worlds and the setting that picks one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worlds: Option<crate::catalog::recipe::GameWorlds>,
    /// Where the game's mods come from (Thunderstore, uMod) and where they go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mods: Option<crate::catalog::recipe::GameMods>,
    /// Where the egg is maintained.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub credits: Vec<String>,
    /// Tested for real (see `test`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub certified: bool,
    /// Not listed in the server library: only made another way (an imported server).
    #[serde(default, skip_serializing_if = "is_false")]
    pub unlisted: bool,
    /// How to test it: memory, variables, files, the command to send and what to expect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<Value>,
    #[serde(flatten)]
    #[schemars(skip)]
    pub extra: IndexMap<String, Value>,
}

impl Settings {
    pub fn is_empty(&self) -> bool {
        *self == Settings::default()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConsoleSettings {
    /// `false` when the game takes no console commands (Valheim, Satisfactory).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<bool>,
    /// The command that tells every player something, with `{text}`: `say {text}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub announce: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GamePort {
    /// The port a new server suggests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<u16>,
    /// `tcp`, `udp` or `both` (when left out: `both`, or the library's guess).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<crate::catalog::recipe::Protocol>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PlayerQuery {
    /// `minecraft` (the server-list ping), `source` (Steam's A2S query) or `console`
    /// (counted from `join` and `leave` lines).
    pub query: String,
    /// `console`: the pattern of a line that means someone joined; its `name` group (or
    /// first group) is the player.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<String>,
    /// `console`: the same, for leaving.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leave: Option<String>,
    /// `console`: the variable holding the most players it takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<String>,
    /// The variable holding the port that answers, or `+1` / `-1` for the one next to
    /// the game's port; the game's port otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct AddonSettings {
    /// Modrinth loaders that fit: `paper`, `fabric`, `datapack`, …
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loaders: Vec<String>,
    /// The folder they go in, relative to the server's folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    /// The variable holding the game version add-ons must fit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BackupHooks {
    /// Sent before the backup (`save-off`, `save-all flush`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pre: Vec<String>,
    /// Sent after it, even if it failed (`save-on`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub post: Vec<String>,
    /// The console line that means `pre` is done; `regex:` for a pattern.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_for: Option<String>,
    /// How long to wait for it: `90s`, `5m`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<Value>,
    /// What backups leave out: the game's own files (`ShooterGame/Binaries`), which a
    /// reinstall puts back. `*` matches within a name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skip: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct InstallSettings {
    /// How long the install script may run: `90s`, `30m`, `2h`, or seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Source {
    /// `owner/repository` on GitHub.
    pub repo: String,
    /// The egg's folder or file in it.
    pub path: String,
}

impl Egg {
    /// Reads `egg.yaml`.
    pub fn from_yaml(text: &str) -> Result<Self, String> {
        let mut egg: Egg = serde_norway::from_str(text).map_err(|e| format!("egg.yaml: {e}"))?;
        if egg.meta.version != FORMAT {
            return Err(format!(
                "egg.yaml: meta.version is {}, not {FORMAT}; import it instead",
                egg.meta.version
            ));
        }
        egg.normalize();
        egg.check()?;
        Ok(egg)
    }

    /// Writes `egg.yaml`, starting with a line that points editors at the schema
    /// (`schema` is a path or URL).
    pub fn to_yaml(&self, schema: &str) -> String {
        let body = quote_yaml11_booleans(&serde_norway::to_string(self).expect("eggs serialize"));
        format!("# yaml-language-server: $schema={schema}\n{body}")
    }

    /// One way to write each thing: empty texts and sections are left out.
    pub fn normalize(&mut self) {
        for text in [&mut self.author, &mut self.description] {
            if text.as_deref() == Some("") {
                *text = None;
            }
        }
        for section in [
            &mut self.config.files,
            &mut self.config.startup,
            &mut self.config.logs,
        ] {
            if section
                .as_ref()
                .is_some_and(|v| v.is_null() || v.as_object().is_some_and(|o| o.is_empty()))
            {
                *section = None;
            }
        }
        if self
            .scripts
            .installation
            .as_ref()
            .is_some_and(|i| i.script.is_empty())
        {
            self.scripts.installation = None;
        }
        if let Some(native) = &mut self.native {
            native::canonical(native);
        }
    }

    /// What the format requires beyond its shape.
    pub fn check(&self) -> Result<(), String> {
        match &self.scripts.installation {
            Some(i) if i.script != INSTALL_FILE => Err(format!(
                "egg.yaml: scripts.installation.script must be {INSTALL_FILE}, not {}",
                i.script
            )),
            _ => Ok(()),
        }
    }

    /// The install script's file name, when it has one.
    pub fn install_file(&self) -> Option<&str> {
        self.scripts
            .installation
            .as_ref()
            .map(|i| i.script.as_str())
            .filter(|s| !s.is_empty())
    }
}

/// Reads an egg's folder: its `egg.yaml` and install script.
pub fn read_folder(dir: &std::path::Path) -> Result<(Egg, Option<String>), String> {
    let path = dir.join(EGG_FILE);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let egg = Egg::from_yaml(&text)?;
    let install = match egg.install_file() {
        Some(file) => {
            let path = dir.join(file);
            Some(std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?)
        }
        None => None,
    };
    Ok((egg, install))
}

/// Reads an egg from anywhere: an egg's folder, its `egg.yaml`, or a Pterodactyl or
/// Pelican egg file (JSON or YAML).
pub fn read_any(path: &std::path::Path) -> Result<ptdl::Imported, String> {
    let folder = if path.is_dir() {
        Some(path.to_path_buf())
    } else if path.file_name().is_some_and(|n| n == EGG_FILE) {
        path.parent().map(std::path::Path::to_path_buf)
    } else {
        None
    };
    if let Some(dir) = folder {
        let (egg, install) = read_folder(&dir)?;
        return Ok(ptdl::Imported {
            egg,
            install,
            notes: Vec::new(),
        });
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    ptdl::import(&text)
}

/// Writes an egg's folder (`egg.yaml`, and `install.sh` when it has a script), pointing
/// editors at `schema`.
pub fn write_folder(
    dir: &std::path::Path,
    egg: &Egg,
    install: Option<&str>,
    schema: &str,
) -> crate::Result<()> {
    std::fs::create_dir_all(dir).map_err(crate::Error::io("create folder", dir))?;
    crate::storage::store::write_atomic(&dir.join(EGG_FILE), egg.to_yaml(schema).as_bytes())?;
    if let (Some(file), Some(text)) = (egg.install_file(), install) {
        crate::storage::store::write_atomic(&dir.join(file), text.as_bytes())?;
    }
    Ok(())
}

/// The JSON Schema for `egg.yaml`, as published in `eggs/egg.schema.json`.
pub fn schema() -> String {
    let schema = schemars::schema_for!(Egg);
    let mut text = serde_json::to_string_pretty(&schema).expect("schemas serialize");
    text.push('\n');
    text
}

/// Quotes plain values that YAML 1.1 reads as booleans (`yes`, `no`, `on`, `off`, …).
/// Raptr reads YAML 1.2, where they're text, but other tools that read eggs (PyYAML,
/// older editors) would turn `default_value: off` into `false`. Lines inside block
/// scalars (`|`, `>`) are left alone.
fn quote_yaml11_booleans(yaml: &str) -> String {
    const WORDS: [&str; 16] = [
        "y", "Y", "yes", "Yes", "YES", "n", "N", "no", "No", "NO", "on", "On", "ON", "off", "Off",
        "OFF",
    ];
    let mut out = String::with_capacity(yaml.len() + 16);
    // The indent of the line that opened the block scalar being skipped.
    let mut block: Option<usize> = None;
    for line in yaml.split_inclusive('\n') {
        let text = line.trim_end_matches('\n');
        let indent = text.len() - text.trim_start().len();
        if let Some(open) = block {
            if text.trim().is_empty() || indent > open {
                out.push_str(line);
                continue;
            }
            block = None;
        }
        let end = text.trim_end();
        if [": |", ": >", "- |", "- >"]
            .iter()
            .any(|h| end.trim_end_matches(['-', '+']).ends_with(h))
        {
            block = Some(indent);
            out.push_str(line);
            continue;
        }
        let word = WORDS
            .iter()
            .find(|w| end.ends_with(&format!(": {w}")) || end.trim_start() == format!("- {w}"));
        match word {
            Some(w) => {
                out.push_str(&end[..end.len() - w.len()]);
                out.push_str(&format!("'{w}'"));
                out.push_str(&line[end.len()..]);
            }
            None => out.push_str(line),
        }
    }
    out
}

#[cfg(test)]
mod tests;

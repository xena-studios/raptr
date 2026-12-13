//! Recipes: what the engine runs, compiled from an egg. An egg's container side
//! (`catalog::egg::compile`) and its `native:` block (`catalog::egg::native`) each make
//! one; the types here are also the shape of `native:`.

use std::collections::BTreeMap;
use std::path::Path;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::model::BackendKind;
use crate::{Error, Result};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    pub id: String,
    pub name: String,
    pub game: String,
    #[serde(default)]
    pub description: String,
    /// Built-in code that lists versions and finds downloads.
    #[serde(default)]
    pub provider: ProviderKind,
    #[serde(default)]
    pub runtime: RuntimeKind,
    /// A licence the user has to accept before the server can be created.
    #[serde(default)]
    pub eula: Option<Eula>,
    #[serde(default = "all_platforms")]
    pub platforms: Vec<String>,
    /// Ways it can run, preferred first.
    #[serde(default = "native_only")]
    pub backends: Vec<BackendKind>,
    /// The image for the Docker backend.
    #[serde(default)]
    pub docker: Option<DockerSpec>,
    pub startup: Startup,
    #[serde(default)]
    pub variables: Vec<Variable>,
    #[serde(default)]
    pub config_files: Vec<ConfigFile>,
    /// How to back up while running. Without it, a running server is copied as is.
    #[serde(default)]
    pub backup: Option<BackupCommands>,
    /// Plugins or mods from Modrinth.
    #[serde(default)]
    pub addons: Vec<Addons>,
    /// For `provider = "steamcmd"`.
    #[serde(default)]
    pub steam: Option<SteamApp>,
    /// Extra environment variables; values are templates.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Files made executable after an install (archives from Windows lose the flag).
    #[serde(default)]
    pub executables: Vec<String>,
    /// Files a reinstall or update must not overwrite (the server's own settings).
    #[serde(default)]
    pub keep_files: Vec<String>,
    /// Folders made in the server folder on install.
    #[serde(default)]
    pub folders: Vec<String>,
    /// CPU types the server runs on (`amd64`, `arm64`); empty means any.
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
    /// Set for recipes imported from Pterodactyl eggs.
    #[serde(skip)]
    pub egg: Option<EggParts>,
    /// The Raptr features the egg lists in `features:`; empty when it lists none (an
    /// egg from Pterodactyl), and then they're worked out from the game.
    #[serde(skip)]
    pub features: Vec<Feature>,
}

/// Something Raptr can do for a server beyond running it, its files, backups and
/// schedules. An egg lists the ones it has in `features:`, next to Pterodactyl's own
/// (`eula`, `java_version`), which Pterodactyl ignores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    /// Who's on, the whitelist, ops and bans (Minecraft Java and Bedrock).
    Players,
    /// Its worlds: the one it plays, switching, resetting, the seed (Minecraft Java and
    /// Bedrock).
    Worlds,
    /// `server.properties`, setting by setting.
    Properties,
    /// The optimizer, which tunes view distance, entities and Paper's settings
    /// (Minecraft Java).
    Tuning,
}

impl Feature {
    pub const ALL: [Feature; 4] = [
        Feature::Players,
        Feature::Worlds,
        Feature::Properties,
        Feature::Tuning,
    ];

    /// Its name in an egg's `features:`.
    pub fn name(self) -> &'static str {
        match self {
            Feature::Players => "players",
            Feature::Worlds => "worlds",
            Feature::Properties => "properties",
            Feature::Tuning => "tuning",
        }
    }

    /// The Raptr features in an egg's `features:` list, in Raptr's order; other
    /// names (Pterodactyl's) are skipped.
    pub fn listed(names: &[String]) -> Vec<Feature> {
        Feature::ALL
            .into_iter()
            .filter(|f| names.iter().any(|n| n == f.name()))
            .collect()
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Addons {
    pub kind: AddonKind,
    /// Modrinth loader names that work, e.g. `["paper", "spigot", "bukkit"]`.
    pub loaders: Vec<String>,
    /// Where they go, relative to the server folder. Datapacks always go in the
    /// world's `datapacks` folder.
    #[serde(default)]
    pub folder: Option<String>,
}

#[derive(
    Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord, Hash, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum AddonKind {
    Plugin,
    Mod,
    Datapack,
}

impl AddonKind {
    pub fn project_type(self) -> &'static str {
        match self {
            AddonKind::Plugin => "plugin",
            AddonKind::Mod => "mod",
            AddonKind::Datapack => "datapack",
        }
    }

    pub fn default_folder(self) -> &'static str {
        match self {
            AddonKind::Plugin => "plugins",
            AddonKind::Mod => "mods",
            AddonKind::Datapack => "world/datapacks",
        }
    }

    /// "Plugins", "Mods", "Datapacks".
    pub fn plural(self) -> &'static str {
        match self {
            AddonKind::Plugin => "Plugins",
            AddonKind::Mod => "Mods",
            AddonKind::Datapack => "Datapacks",
        }
    }

    /// "plugin", "mod", "datapack": for sentences.
    pub fn singular(self) -> &'static str {
        self.project_type()
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DockerSpec {
    /// Can use `{{java_major}}`, e.g. `ghcr.io/pterodactyl/yolks:java_{{java_major}}`.
    pub image: String,
    /// Images to choose from (an egg's `docker_images`), by label. The variable
    /// [`IMAGE_VARIABLE`] holds the chosen label; without it, `image` is used.
    #[serde(default)]
    pub choices: Vec<ImageChoice>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageChoice {
    pub label: String,
    pub image: String,
}

/// The variable that picks one of [`DockerSpec::choices`].
pub const IMAGE_VARIABLE: &str = "RAPTR_IMAGE";

/// What an imported egg needs beyond a normal recipe. Its image's entrypoint runs the
/// startup command from `STARTUP`, filling in `{{VARIABLES}}` itself, as on Pterodactyl.
#[derive(Debug, Clone)]
pub struct EggParts {
    pub install: Option<InstallScript>,
    /// Config file rules the importer couldn't translate, to tell the user about.
    pub skipped: Vec<String>,
    /// The library entry it came from (`minecraft/quilt`).
    pub library: Option<String>,
    /// The variable holding the game version add-ons must fit (`MINECRAFT_VERSION`).
    pub version_variable: Option<String>,
    /// The variable holding the port that answers Steam's player query (A2S), for
    /// eggs whose `raptr:` block has `players: {query: source}`; or `+1` / `-1`, next
    /// to the game's port.
    pub source_query: Option<String>,
    /// Where its mods come from (Thunderstore, uMod), from `raptr.mods`.
    pub mods: Option<GameMods>,
    /// Its Steam Workshop items, from `raptr.workshop`.
    pub workshop: Option<Workshop>,
}

/// Where a game's mods come from and where they go.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GameMods {
    /// `thunderstore` (BepInEx mods, with their dependencies) or `umod` (Oxide plugins).
    pub source: ModSource,
    /// Thunderstore's community (`valheim`) or uMod's game (`rust`).
    pub community: String,
    /// The setting that picks the mod loader (`MOD_LOADER`, `FRAMEWORK`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variable: Option<String>,
    /// Where mods go, by that setting's value (`bepinex: BepInEx/plugins`); `*` for
    /// any value. A value with none means mods are off.
    pub dirs: BTreeMap<String, String>,
    /// Packages the egg installs itself, never installed as a dependency
    /// (`denikson-BepInExPack_Valheim`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skip: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ModSource {
    Thunderstore,
    Umod,
}

impl GameMods {
    /// The folder mods go in for these settings, or `None` while the mod loader is off.
    pub fn dir(&self, recipe: &Recipe, values: &BTreeMap<String, String>) -> Option<String> {
        let value = self.variable.as_ref().map(|key| {
            let default = recipe
                .variables
                .iter()
                .find(|v| &v.key == key)
                .map(|v| v.default.clone())
                .unwrap_or_default();
            values.get(key).cloned().unwrap_or(default)
        });
        let dir = match value {
            Some(v) => self.dirs.get(v.trim()).or_else(|| self.dirs.get("*")),
            None => self.dirs.get("*"),
        }?;
        (!dir.contains("..") && !dir.starts_with('/')).then(|| dir.clone())
    }
}

/// A game's Steam Workshop items: kept in one setting the egg reads at start or
/// install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Workshop {
    /// The game's Steam app (whose Workshop the items are from).
    pub app_id: u32,
    /// The setting holding the item ids.
    pub variable: String,
    /// It holds one collection's id rather than a list of items.
    #[serde(default)]
    pub collection: bool,
    /// When a change is used: `restart` (default) or `reinstall`.
    #[serde(default = "restart")]
    pub apply: String,
}

fn restart() -> String {
    "restart".into()
}

#[derive(Debug, Clone)]
pub struct InstallScript {
    pub container: String,
    pub entrypoint: String,
    pub script: String,
    /// How long the script may run (the egg's `install.timeout`); `None` is Docker's
    /// default ([`crate::runtime::docker::DEFAULT_INSTALL_TIMEOUT`]).
    pub timeout_secs: Option<u64>,
}

fn native_only() -> Vec<BackendKind> {
    vec![BackendKind::Native]
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BackupCommands {
    /// Typed before copying, e.g. `save-off` and `save-all flush`.
    #[serde(default)]
    pub pause: Vec<String>,
    /// A line that means the save finished; waited for up to 30 seconds.
    #[serde(default)]
    pub wait_for: Option<String>,
    /// Typed after copying, e.g. `save-on`.
    #[serde(default)]
    pub resume: Vec<String>,
}

fn all_platforms() -> Vec<String> {
    vec!["windows".into(), "macos".into(), "linux".into()]
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderKind {
    /// No downloads: the command runs whatever is already in the server's folder.
    #[default]
    None,
    Mojang,
    Papermc,
    /// Paper's multithreaded fork.
    Folia,
    /// PaperMC's proxy.
    Velocity,
    Purpur,
    Fabric,
    Forge,
    Neoforge,
    /// A Steam dedicated server, installed with SteamCMD (see `[steam]`).
    Steamcmd,
    Bedrock,
    Terraria,
}

impl ProviderKind {
    /// Whether there are versions to pick from. SteamCMD always installs the newest.
    pub fn has_versions(self) -> bool {
        !matches!(self, ProviderKind::None | ProviderKind::Steamcmd)
    }
}

/// One command, or one per OS (`windows`, `macos`, `linux`).
#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
pub(crate) enum OsCommand {
    One(String),
    PerOs(BTreeMap<String, String>),
}

fn command_for_this_os<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match OsCommand::deserialize(d)? {
        OsCommand::One(command) => command,
        // Missing for this OS: the recipe's `platforms` leaves this OS out anyway.
        OsCommand::PerOs(mut by_os) => by_os.remove(std::env::consts::OS).unwrap_or_default(),
    })
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SteamApp {
    pub app_id: u32,
    /// A beta branch, if the server needs one.
    #[serde(default)]
    pub beta: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RuntimeKind {
    #[default]
    None,
    Java,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Eula {
    Minecraft,
}

impl Eula {
    pub fn title(self) -> &'static str {
        match self {
            Eula::Minecraft => "Minecraft End User License Agreement",
        }
    }

    pub fn url(self) -> &'static str {
        match self {
            Eula::Minecraft => "https://aka.ms/MinecraftEULA",
        }
    }
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Startup {
    /// The command line. `{{KEY}}` is replaced by a variable's value; `{{java}}` by the
    /// Java executable; `{{jvm_flags}}` by the provider's recommended flags;
    /// `{{server_dir}}` by the server's folder. Either one string, or a table by OS
    /// (`windows`, `macos`, `linux`); this OS's entry is picked when the recipe loads.
    #[serde(deserialize_with = "command_for_this_os")]
    #[schemars(with = "OsCommand")]
    pub command: String,
    /// Text that means the server finished starting; every part must be in one line.
    /// Empty means "running as soon as it starts".
    #[serde(default)]
    pub done: Vec<String>,
    /// Like `done`, but any one of these is enough (Pterodactyl eggs work this way).
    #[serde(default)]
    pub done_any: Vec<String>,
    /// Patterns that also mean "finished starting" (eggs' `regex:…` done lines).
    #[serde(skip)]
    #[schemars(skip)]
    pub done_regex: Vec<regex::Regex>,
    /// Typed into the console to stop the server. `^C` sends Ctrl-C instead, and
    /// `^SIGTERM` (or another `^SIG…`) that signal.
    #[serde(default = "default_stop")]
    pub stop: String,
    /// How long a stop may take before the server is killed, in seconds (30 when left
    /// out). Games that save a big world on the way out need longer.
    #[serde(default)]
    pub stop_timeout: Option<u64>,
}

/// A game whose players are counted from its console: the lines that mean someone
/// joined or left, as patterns whose `name` group (or first group) is the player.
#[derive(Debug, Clone, PartialEq, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConsolePlayers {
    pub join: String,
    pub leave: String,
    /// The variable holding the most players it takes (`MAX_PLAYERS`).
    #[serde(default)]
    pub max: Option<String>,
}

impl ConsolePlayers {
    /// The join and leave patterns, compiled; `None` when one doesn't compile.
    pub fn patterns(&self) -> Option<(regex::Regex, regex::Regex)> {
        Some((
            regex::Regex::new(&self.join).ok()?,
            regex::Regex::new(&self.leave).ok()?,
        ))
    }

    /// `Some((true, name))` for a join, `Some((false, name))` for a leave.
    pub fn read(patterns: &(regex::Regex, regex::Regex), line: &str) -> Option<(bool, String)> {
        let name = |c: regex::Captures| {
            c.name("name")
                .or_else(|| c.get(1))
                .map(|m| m.as_str().trim().to_string())
                .filter(|n| !n.is_empty())
        };
        if let Some(c) = patterns.0.captures(line) {
            return name(c).map(|n| (true, n));
        }
        patterns.1.captures(line).and_then(name).map(|n| (false, n))
    }
}

/// Where a game keeps its worlds, and the setting that picks the one it plays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GameWorlds {
    /// Folders its worlds may be in, relative to the server's folder (`""` is the
    /// folder itself).
    pub dirs: Vec<String>,
    /// A world's main file: `*.wld`, `*.db`. The world is its name without the `.ext`;
    /// other files with the same name before a dot are part of it.
    pub files: String,
    /// The settings that hold the world's name; the first the server has is used.
    pub variables: Vec<String>,
}

impl GameWorlds {
    /// The extension of a world's main file (`.wld`).
    pub fn extension(&self) -> &str {
        self.files.trim_start_matches('*')
    }

    /// The setting holding the world's name, of those the recipe has.
    pub fn variable<'a>(&self, recipe: &'a Recipe) -> Option<&'a Variable> {
        self.variables
            .iter()
            .find_map(|key| recipe.variables.iter().find(|v| &v.key == key))
    }
}

/// How long a stop may take when the recipe doesn't say.
pub const DEFAULT_STOP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// "30 seconds", "3 minutes".
pub fn duration_text(d: std::time::Duration) -> String {
    let secs = d.as_secs();
    if secs < 120 || !secs.is_multiple_of(60) {
        format!("{secs} seconds")
    } else {
        format!("{} minutes", secs / 60)
    }
}

/// A stop that is a signal rather than a console line (`^C`, `^SIGTERM`, …), the way
/// Pterodactyl's Wings reads an egg's stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopSignal {
    Interrupt,
    Terminate,
    Quit,
    Hangup,
    Kill,
}

impl StopSignal {
    /// `None` for a console command.
    pub fn of(stop: &str) -> Option<Self> {
        let s = stop.trim().strip_prefix('^')?.to_ascii_uppercase();
        let s = s.strip_prefix("SIG").unwrap_or(&s);
        Some(match s {
            "C" | "INT" => StopSignal::Interrupt,
            "TERM" => StopSignal::Terminate,
            "QUIT" => StopSignal::Quit,
            "HUP" => StopSignal::Hangup,
            "KILL" => StopSignal::Kill,
            _ => return None,
        })
    }

    /// Its name, as Docker takes it.
    pub fn name(self) -> &'static str {
        match self {
            StopSignal::Interrupt => "SIGINT",
            StopSignal::Terminate => "SIGTERM",
            StopSignal::Quit => "SIGQUIT",
            StopSignal::Hangup => "SIGHUP",
            StopSignal::Kill => "SIGKILL",
        }
    }

    #[cfg(unix)]
    pub fn number(self) -> i32 {
        match self {
            StopSignal::Interrupt => libc::SIGINT,
            StopSignal::Terminate => libc::SIGTERM,
            StopSignal::Quit => libc::SIGQUIT,
            StopSignal::Hangup => libc::SIGHUP,
            StopSignal::Kill => libc::SIGKILL,
        }
    }
}

/// Ports that only admin tools use, by name: RCON, telnet, web admin panels (txAdmin,
/// WebAdmin), server queries over SSH or HTTP (TeamSpeak), management consoles and
/// remote APIs. Their password is often the admin password, or there is none, so
/// they're never forwarded or opened beyond this computer. An egg names others in
/// `raptr.admin_ports`.
pub fn is_admin_port(key: &str) -> bool {
    const ADMIN: &[&str] = &[
        "RCON",
        "TELNET",
        "WEB_ADMIN",
        "WEBADMIN",
        "TXA",
        "QUERY_SSH",
        "QUERY_HTTP",
        "MANAGEMENT",
        "REMOTEAPI",
    ];
    let key = key.to_ascii_uppercase();
    ADMIN.iter().any(|word| key.contains(word))
}

fn default_stop() -> String {
    "stop".into()
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Variable {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub help: Option<String>,
    #[serde(rename = "type", default)]
    pub kind: VariableKind,
    #[serde(default)]
    pub default: String,
    /// Not shown in forms (eggs mark some variables as not for users).
    #[serde(default)]
    pub hidden: bool,
    /// Shown under "Advanced" in forms: most people never need to change it.
    #[serde(default)]
    pub advanced: bool,
    /// For ports: what players' traffic uses. Decides what UPnP forwards.
    #[serde(default)]
    pub protocol: Protocol,
    #[serde(default)]
    pub min: Option<i64>,
    #[serde(default)]
    pub max: Option<i64>,
    /// The only values allowed, shown as a dropdown.
    #[serde(default)]
    pub options: Vec<String>,
    /// Can't be left empty.
    #[serde(default)]
    pub required: bool,
    /// A regular expression a non-empty value must match.
    #[serde(default)]
    pub pattern: Option<String>,
    /// Length limits for text, in characters.
    #[serde(default)]
    pub min_len: Option<usize>,
    #[serde(default)]
    pub max_len: Option<usize>,
    /// For ports: only admin tools use it, so it's never forwarded or opened beyond
    /// this computer. Set from the egg's `raptr.admin_ports`; names [`is_admin_port`]
    /// knows count without it.
    #[serde(skip)]
    #[schemars(skip)]
    pub admin: bool,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Protocol {
    #[default]
    Tcp,
    Udp,
    Both,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum VariableKind {
    #[default]
    String,
    Int,
    /// A network port players connect to.
    Port,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConfigFile {
    pub path: String,
    pub format: ConfigFormat,
    /// Keys to set before every start; values are templates.
    #[serde(default)]
    pub set: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ConfigFormat {
    Properties,
    /// Each key is the start of a line; the whole line is replaced by the value.
    File,
    /// `section.key`; brackets around either part are dropped.
    Ini,
    /// Dotted paths (`a.b[0].c`, `servers.*.port`).
    Json,
    #[serde(alias = "yml")]
    Yaml,
    /// Element paths from the root (`Settings.Port`).
    Xml,
}

impl ConfigFormat {
    pub fn name(self) -> &'static str {
        match self {
            ConfigFormat::Properties => "properties",
            ConfigFormat::File => "file",
            ConfigFormat::Ini => "ini",
            ConfigFormat::Json => "json",
            ConfigFormat::Yaml => "yaml",
            ConfigFormat::Xml => "xml",
        }
    }
}

impl Recipe {
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.id.is_empty()
            || !self
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            return Err(format!(
                "recipe id {:?} must be letters, digits and dashes",
                self.id
            ));
        }
        if self.startup.command.trim().is_empty() && self.supports_this_os() {
            return Err(format!(
                "startup.command has nothing for {}",
                std::env::consts::OS
            ));
        }
        if let Some(players) = &self.console_players
            && players.patterns().is_none()
        {
            return Err("console_players: join and leave must be valid patterns".into());
        }
        if self.provider == ProviderKind::Steamcmd && self.steam.is_none() {
            return Err("provider = \"steamcmd\" needs [steam] app_id".into());
        }
        if let Some(folder) = self.addons.iter().find_map(|a| a.folder.as_ref())
            && (folder.contains("..") || Path::new(folder).is_absolute())
        {
            return Err("addons.folder must be inside the server folder".into());
        }
        if self.backends.is_empty() {
            return Err("backends is empty".into());
        }
        if self.supports(BackendKind::Docker) && self.docker.is_none() {
            return Err("a recipe that runs in Docker needs [docker] image".into());
        }
        for v in &self.variables {
            if !v.key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err(format!(
                    "variable key {:?} must be letters, digits and _",
                    v.key
                ));
            }
            // An empty default is how a recipe asks for a value (a password, a token).
            if !v.default.is_empty() {
                v.check(&v.default)
                    .map_err(|e| format!("default for {}: {e}", v.key))?;
            }
        }
        Ok(())
    }

    /// Whether its install runs SteamCMD (an egg whose installer uses it).
    pub fn uses_steamcmd(&self) -> bool {
        self.egg
            .as_ref()
            .and_then(|e| e.install.as_ref())
            .is_some_and(|i| crate::catalog::library::uses_steamcmd(&i.container, &i.script))
    }

    /// Whether it runs on this computer (its CPU types, and SteamCMD on ARM Macs).
    pub fn arch_fit(&self) -> crate::catalog::library::ArchFit {
        crate::catalog::library::fit(&self.arch, self.uses_steamcmd())
    }

    pub fn supports_this_os(&self) -> bool {
        self.platforms.iter().any(|p| p == std::env::consts::OS)
    }

    /// The defaults, for a new server.
    pub fn default_values(&self) -> BTreeMap<String, String> {
        self.variables
            .iter()
            .map(|v| (v.key.clone(), v.default.clone()))
            .collect()
    }

    /// Every port the server listens on and its protocol: each port variable's value,
    /// and a player-query port that sits next to the game's (`+1`).
    pub fn ports(&self, values: &BTreeMap<String, String>) -> Vec<(u16, Protocol)> {
        let mut ports: Vec<(u16, Protocol)> = self
            .variables
            .iter()
            .filter(|v| v.kind == VariableKind::Port)
            .filter_map(|v| {
                let value = values.get(&v.key).unwrap_or(&v.default);
                Some((value.parse().ok()?, v.protocol))
            })
            .collect();
        if self.query_offset().is_some()
            && let Some(port) = self.source_query_port(values)
            && !ports.iter().any(|(p, _)| *p == port)
        {
            ports.push((port, Protocol::Udp));
        }
        ports
    }

    /// [`Self::ports`] without the admin ones ([`Self::admin_ports`]): what may be
    /// forwarded on the router.
    pub fn public_ports(&self, values: &BTreeMap<String, String>) -> Vec<(u16, Protocol)> {
        let admin = self.admin_ports(values);
        self.ports(values)
            .into_iter()
            .filter(|(p, _)| !admin.contains(p))
            .collect()
    }

    /// The admin ports' values ([`Variable::admin`] and [`is_admin_port`]).
    pub fn admin_ports(&self, values: &BTreeMap<String, String>) -> Vec<u16> {
        self.variables
            .iter()
            .filter(|v| v.kind == VariableKind::Port && (v.admin || is_admin_port(&v.key)))
            .filter_map(|v| values.get(&v.key).unwrap_or(&v.default).parse().ok())
            .collect()
    }

    /// `+1` / `-1` when the player-query port sits next to the game's port.
    fn query_offset(&self) -> Option<i32> {
        let key = self.egg.as_ref()?.source_query.as_deref()?;
        if !key.starts_with(['+', '-']) {
            return None;
        }
        key.parse().ok()
    }

    /// The port that answers Steam's player query (A2S), for eggs that have one.
    pub fn source_query_port(&self, values: &BTreeMap<String, String>) -> Option<u16> {
        let key = self.egg.as_ref()?.source_query.as_deref()?;
        if let Some(offset) = self.query_offset() {
            let port = i32::from(self.main_port(values)?) + offset;
            return u16::try_from(port).ok().filter(|p| *p > 0);
        }
        let default = self.variables.iter().find(|v| v.key == key)?;
        values
            .get(key)
            .unwrap_or(&default.default)
            .trim()
            .parse()
            .ok()
    }

    /// The Steam app it installs and the branch, when SteamCMD installs it: the
    /// recipe's own `[steam]`, or an egg's `SRCDS_APPID` (and `SRCDS_BETAID`).
    pub fn steam_app(&self, values: &BTreeMap<String, String>) -> Option<SteamApp> {
        if let Some(app) = &self.steam {
            return Some(app.clone());
        }
        if !self.uses_steamcmd() {
            return None;
        }
        let value = |key: &str| {
            let v = self.variables.iter().find(|v| v.key == key)?;
            let value = values.get(key).unwrap_or(&v.default).trim().to_string();
            (!value.is_empty()).then_some(value)
        };
        Some(SteamApp {
            app_id: value("SRCDS_APPID")?.parse().ok()?,
            beta: value("SRCDS_BETAID"),
        })
    }

    /// Leaves SteamCMD and its downloads out of backups (a reinstall fetches them).
    pub fn skip_steam_files(&mut self) {
        for name in ["steamcmd", "steamapps"] {
            if !self.backup_skip.iter().any(|s| s == name) {
                self.backup_skip.push(name.into());
            }
        }
    }

    /// Whether the game's console takes commands.
    pub fn takes_commands(&self) -> bool {
        self.commands.unwrap_or(true)
    }

    /// The console line that tells every player `text`, when the game has one:
    /// the recipe's `announce`, or `say` on Minecraft.
    pub fn announce_line(&self, text: &str) -> Option<String> {
        if !self.takes_commands() {
            return None;
        }
        let template = match &self.announce {
            Some(t) => t.clone(),
            None if self.game.starts_with("Minecraft") && !self.is_proxy() => {
                "say {text}".to_string()
            }
            None => return None,
        };
        Some(template.replace("{text}", text))
    }

    /// A Minecraft proxy (Velocity, BungeeCord, …): it has no `say`.
    fn is_proxy(&self) -> bool {
        let id = self.id.to_lowercase();
        [
            "velocity",
            "bungeecord",
            "waterfall",
            "travertine",
            "gate",
            "viaproxy",
            "viaaas",
            "waterdog",
        ]
        .iter()
        .any(|p| id.contains(p))
    }

    /// How long a stop may take before the server is killed.
    pub fn stop_timeout(&self) -> std::time::Duration {
        self.startup
            .stop_timeout
            .map_or(DEFAULT_STOP_TIMEOUT, std::time::Duration::from_secs)
    }

    /// The first port variable's value: the address players use.
    pub fn main_port(&self, values: &BTreeMap<String, String>) -> Option<u16> {
        self.variables
            .iter()
            .find(|v| v.kind == VariableKind::Port)
            .and_then(|v| values.get(&v.key).or(Some(&v.default)))
            .and_then(|p| p.parse().ok())
    }

    /// Checks every value, filling in defaults for missing ones.
    pub fn check_values(
        &self,
        values: &BTreeMap<String, String>,
    ) -> Result<BTreeMap<String, String>> {
        let mut out = BTreeMap::new();
        for v in &self.variables {
            let value = values
                .get(&v.key)
                .cloned()
                .unwrap_or_else(|| v.default.clone());
            let value = value.trim().to_string();
            v.check(&value)
                .map_err(|e| Error::InvalidState(format!("{}: {e}", v.label)))?;
            out.insert(v.key.clone(), value);
        }
        Ok(out)
    }

    /// Whether the recipe says which line means "ready". Without it, the server counts
    /// as running as soon as it starts.
    pub fn has_ready_text(&self) -> bool {
        !self.startup.done.is_empty()
            || !self.startup.done_any.is_empty()
            || !self.startup.done_regex.is_empty()
    }

    pub fn is_done_line(&self, line: &str) -> bool {
        self.has_ready_text()
            && self
                .startup
                .done
                .iter()
                .all(|part| line.contains(part.as_str()))
            && ((self.startup.done_any.is_empty() && self.startup.done_regex.is_empty())
                || self
                    .startup
                    .done_any
                    .iter()
                    .any(|part| line.contains(part.as_str()))
                || self.startup.done_regex.iter().any(|re| re.is_match(line)))
    }

    pub fn supports(&self, backend: BackendKind) -> bool {
        self.backends.contains(&backend)
    }

    /// When a server without a "ready" line counts as running: at once for recipes,
    /// after a few seconds for eggs (whose servers may print nothing useful). `None`
    /// when it has a ready line.
    pub fn ready_fallback(&self) -> Option<std::time::Duration> {
        if self.has_ready_text() {
            None
        } else if self.egg.is_some() {
            Some(std::time::Duration::from_secs(5))
        } else {
            Some(std::time::Duration::ZERO)
        }
    }

    /// The Docker image for a server: the chosen one of [`DockerSpec::choices`], or
    /// the recipe's image with `{{java_major}}` filled in.
    pub fn docker_image(
        &self,
        values: &BTreeMap<String, String>,
        java_major: Option<u32>,
    ) -> Result<String> {
        let spec = self
            .docker
            .as_ref()
            .ok_or_else(|| Error::Other(format!("{} can't run in Docker", self.name)))?;
        if let Some(choice) = values
            .get(IMAGE_VARIABLE)
            .and_then(|label| spec.choices.iter().find(|c| c.label == *label))
        {
            return Ok(choice.image.clone());
        }
        let none = BTreeMap::new();
        let ctx = TemplateContext {
            values: &none,
            java: None,
            java_major: Some(java_major.unwrap_or(21)),
            jvm_flags: &[],
            args_file: None,
            server_dir: None,
            db: None,
        };
        ctx.render(&spec.image)
    }
}

impl Variable {
    /// Whether `value` fits this variable, with a sentence saying why not.
    pub fn check(&self, value: &str) -> Result<(), String> {
        if value.is_empty() && self.required {
            return Err("can't be empty".into());
        }
        if !self.options.is_empty() && !value.is_empty() && !self.options.iter().any(|o| o == value)
        {
            let mut list: Vec<&str> = self.options.iter().take(8).map(String::as_str).collect();
            if self.options.len() > 8 {
                list.push("…");
            }
            return Err(format!("must be one of: {}", list.join(", ")));
        }
        match self.kind {
            VariableKind::String => {
                if value.contains(['\n', '\r']) {
                    return Err("must be one line".into());
                }
                // As in Pterodactyl, an empty value skips the other rules.
                if value.is_empty() {
                    return Ok(());
                }
                let len = value.chars().count();
                if let Some(min) = self.min_len.filter(|min| len < *min) {
                    return Err(format!("must be at least {min} characters"));
                }
                if let Some(max) = self.max_len.filter(|max| len > *max) {
                    return Err(format!("must be at most {max} characters"));
                }
                if let Some(pattern) = &self.pattern
                    && regex::Regex::new(pattern).is_ok_and(|re| !re.is_match(value))
                {
                    return Err("isn't in the expected format".into());
                }
            }
            VariableKind::Int => {
                let n: i64 = value
                    .parse()
                    .map_err(|_| "must be a whole number".to_string())?;
                if let Some(min) = self.min.filter(|min| n < *min) {
                    return Err(format!("must be at least {min}"));
                }
                if let Some(max) = self.max.filter(|max| n > *max) {
                    return Err(format!("must be at most {max}"));
                }
            }
            VariableKind::Port => {
                let n: u16 = value
                    .parse()
                    .map_err(|_| "must be a port number from 1024 to 65535".to_string())?;
                if n < 1024 {
                    return Err("must be a port number from 1024 to 65535".into());
                }
            }
        }
        Ok(())
    }
}

/// The server types that ship inside the app and run on this computer: the eggs'
/// `native:` blocks (see [`crate::catalog::library::natives`]), in their order.
pub fn built_in() -> Vec<Recipe> {
    crate::catalog::library::natives().to_vec()
}

pub fn is_built_in(id: &str) -> bool {
    crate::catalog::library::natives()
        .iter()
        .any(|r| r.id == id)
}

/// Every server type: built in (the eggs' `native:` blocks), then what's in the data
/// folder's `eggs/`: library entries servers were made from (`<id>.json` stubs naming
/// one) and imported eggs (a folder each, named by its id: in a container as `<id>`, and
/// on this computer as `<id>-native` when it has `native:`). Ids must be unique; later
/// duplicates are skipped.
pub fn load_all(eggs_dir: &Path) -> Vec<Recipe> {
    let mut recipes = built_in();
    let mut add = |path: &Path, parsed: Result<Recipe, String>| match parsed {
        Ok(recipe) if recipes.iter().any(|r| r.id == recipe.id) => {
            tracing::warn!("{}: id {} is already used", path.display(), recipe.id)
        }
        Ok(recipe) => recipes.push(recipe),
        Err(e) => tracing::warn!("skipping {}: {e}", path.display()),
    };
    let mut paths: Vec<_> = std::fs::read_dir(eggs_dir)
        .map(|entries| entries.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    paths.sort();
    for path in paths {
        if path.extension().is_some_and(|e| e == "json") {
            let parsed = std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| crate::catalog::egg::convert(&t));
            add(&path, parsed);
        } else if path.join(crate::catalog::egg::EGG_FILE).is_file() {
            let (egg, install) = match crate::catalog::egg::read_folder(&path) {
                Ok(found) => found,
                Err(e) => {
                    add(&path, Err(e));
                    continue;
                }
            };
            let folder = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if let Some(native) =
                crate::catalog::egg::native::compile(&egg, &imported_native_id(&folder))
            {
                add(&path, native);
            }
            if !egg.docker_images.is_empty() {
                let mut container = crate::catalog::egg::compile(&egg, install.as_deref(), None);
                if let Ok(recipe) = &mut container {
                    recipe.id = folder.clone();
                }
                add(&path, container);
            }
        }
    }
    recipes
}

/// The server type an imported egg (`<data>/eggs/<id>/`) makes on this computer.
pub fn imported_native_id(id: &str) -> String {
    format!("{id}-native")
}

/// What templates can refer to besides variables.
pub struct TemplateContext<'a> {
    pub values: &'a BTreeMap<String, String>,
    pub java: Option<&'a str>,
    pub java_major: Option<u32>,
    pub jvm_flags: &'a [String],
    /// Forge/NeoForge's arguments file, relative to the server folder.
    pub args_file: Option<String>,
    /// The server's folder as the server sees it (`/home/container` in Docker).
    pub server_dir: Option<String>,
    /// Its databases' values (`db.luckperms.host`); `None` when this start skips them.
    pub db: Option<&'a BTreeMap<String, String>>,
}

impl TemplateContext<'_> {
    fn lookup(&self, key: &str) -> Option<String> {
        match key {
            "java" => self.java.map(str::to_string),
            "jvm_flags" => Some(self.jvm_flags.join(" ")),
            "java_major" => self.java_major.map(|v| v.to_string()),
            "args_file" => self.args_file.clone(),
            "server_dir" => self.server_dir.clone(),
            _ => self.values.get(key).cloned(),
        }
    }

    /// `{{db.<label>.<key>}}`: a database's value, or why there's none.
    fn lookup_db(&self, key: &str, rest: &str) -> Result<String> {
        let label = rest.split('.').next().unwrap_or_default();
        let Some(db) = self.db else {
            return Err(Error::InvalidState(format!(
                "This start skips databases, but {{{{{key}}}}} needs the {label} database."
            )));
        };
        if let Some(value) = db.get(key) {
            return Ok(value.clone());
        }
        let linked = db.keys().any(|k| k.starts_with(&format!("db.{label}.")));
        Err(if linked {
            Error::Other(format!("the recipe uses an unknown value {{{{{key}}}}}"))
        } else {
            Error::InvalidState(format!("Link a database called {label} first."))
        })
    }

    /// Fills in only `{{db.…}}`, leaving every other `{{KEY}}` as it is: an egg's
    /// `STARTUP`, which its image fills in from the environment.
    pub fn render_db(&self, template: &str) -> Result<String> {
        let mut out = String::with_capacity(template.len());
        let mut rest = template;
        while let Some(start) = rest.find("{{") {
            out.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            let Some(end) = after.find("}}") else {
                out.push_str(&rest[start..]);
                return Ok(out);
            };
            let key = after[..end].trim();
            match key.strip_prefix("db.") {
                Some(db) => out.push_str(&self.lookup_db(key, db)?),
                None => out.push_str(&rest[start..start + 2 + end + 2]),
            }
            rest = &after[end + 2..];
        }
        out.push_str(rest);
        Ok(out)
    }

    /// Replaces `{{KEY}}` in `template`. Unknown keys are an error, so a typo in a
    /// recipe fails loudly instead of starting a broken server.
    pub fn render(&self, template: &str) -> Result<String> {
        let mut out = String::with_capacity(template.len());
        let mut rest = template;
        while let Some(start) = rest.find("{{") {
            out.push_str(&rest[..start]);
            let after = &rest[start + 2..];
            let end = after
                .find("}}")
                .ok_or_else(|| Error::Other(format!("unclosed {{{{ in {template:?}")))?;
            let key = after[..end].trim();
            let value = match key.strip_prefix("db.") {
                Some(rest) => self.lookup_db(key, rest)?,
                None => self.lookup(key).ok_or_else(|| {
                    Error::Other(format!("the recipe uses an unknown value {{{{{key}}}}}"))
                })?,
            };
            out.push_str(&value);
            rest = &after[end + 2..];
        }
        out.push_str(rest);
        Ok(out)
    }

    /// Builds the argument list. The template is split into words *first* (double
    /// quotes group words), and values are substituted inside each word, so a value
    /// with spaces or shell characters can never become extra arguments. The one
    /// exception is a word that is exactly `{{jvm_flags}}`, which becomes one argument
    /// per flag.
    pub fn argv(&self, template: &str) -> Result<Vec<String>> {
        let mut argv = Vec::new();
        for word in split_words(template)? {
            if word.trim() == "{{jvm_flags}}" {
                argv.extend(self.jvm_flags.iter().cloned());
            } else {
                argv.push(self.render(&word)?);
            }
        }
        Ok(argv)
    }
}

fn split_words(template: &str) -> Result<Vec<String>> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut has_word = false;
    for c in template.chars() {
        match c {
            '"' => {
                in_quotes = !in_quotes;
                has_word = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if has_word {
                    words.push(std::mem::take(&mut current));
                    has_word = false;
                }
            }
            c => {
                current.push(c);
                has_word = true;
            }
        }
    }
    if in_quotes {
        return Err(Error::Other(format!("unclosed quote in {template:?}")));
    }
    if has_word {
        words.push(current);
    }
    Ok(words)
}

#[cfg(test)]
mod tests;

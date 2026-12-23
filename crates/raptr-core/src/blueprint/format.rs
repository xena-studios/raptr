//! `raptr-blueprint.toml`: the shape of the file, and the checks that catch mistakes
//! before anything is downloaded or written ([`Blueprint::check`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

use indexmap::IndexMap;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The format this version of Raptr reads.
pub const FORMAT: u32 = 1;

/// A blueprint: one or more servers described in Git ([decision 0009]).
///
/// [decision 0009]: https://github.com/xena-studios/raptr/blob/main/docs/decisions/0009-server-blueprints.md
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Blueprint {
    /// The file's format: `1`.
    pub format: u32,
    /// What it's called in Raptr; its servers are grouped under it.
    #[serde(default)]
    pub name: Option<String>,
    /// How the servers work together, when they're a network.
    #[serde(default)]
    pub network: Option<Network>,
    /// The servers, by name (`survival`, `proxy`), in this order.
    pub servers: IndexMap<String, Server>,
    /// Groups of files servers share, by name.
    #[serde(default)]
    pub layers: BTreeMap<String, Files>,
    /// Plugins (and other jars), by name, defined once and used by servers.
    #[serde(default)]
    pub plugins: BTreeMap<String, Plugin>,
    /// Values that never go in Git, by name.
    #[serde(default)]
    pub secrets: BTreeMap<String, Secret>,
    /// Databases the servers share, by label (`luckperms`). Raptr makes each one once
    /// for the blueprint and links it to the servers that list it.
    #[serde(default)]
    pub databases: BTreeMap<String, Database>,
    /// What differs on some machines, by name (`local`, `production`): a server linked
    /// with a profile gets its values over the blueprint's own.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub profiles: BTreeMap<String, Profile>,
}

/// What differs where a blueprint runs with this profile: a laptop with less memory,
/// a test machine without production's JVM flags. A link names at most one profile.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    /// The servers it changes, by name (from `[servers]`).
    #[serde(default)]
    pub servers: BTreeMap<String, ProfileServer>,
}

/// One server's values in a profile. What it leaves out stays as the blueprint has it.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileServer {
    /// Memory in MiB.
    #[serde(default)]
    pub memory: Option<u64>,
    /// The heap and JVM flags, each replacing the server's when given. `flags = ""`
    /// takes the server's flags away.
    #[serde(default)]
    pub java: Option<Java>,
    /// The egg's variables, set over the server's.
    #[serde(default)]
    pub variables: BTreeMap<String, String>,
    /// The port it wants.
    #[serde(default)]
    pub port: Option<u16>,
}

/// A database the blueprint's servers use. Its password never goes in Git: servers
/// get it as variables (`LUCKPERMS_DB_PASSWORD`) and templates
/// (`{{db.luckperms.password}}`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Database {
    /// The engine: `mariadb` (the default), `mysql`, `postgres`, `valkey` or `mongodb`, as
    /// far as this Raptr runs them.
    #[serde(default)]
    #[schemars(extend("enum" = ["mariadb", "mysql", "postgres", "valkey", "mongodb"]))]
    pub engine: Option<String>,
    /// Plugins Raptr sets up to use it on the servers that list it (`luckperms`), as
    /// "Use for LuckPerms" does.
    #[serde(default)]
    pub plugins: Vec<String>,
}

impl Database {
    /// Its engine, when this Raptr runs it.
    pub fn engine(&self) -> Option<crate::databases::DbEngine> {
        let name = self.engine.as_deref().unwrap_or("mariadb");
        serde_json::from_value(serde_json::Value::String(name.to_string())).ok()
    }
}

/// A network's proxy, and where its players wait while a server restarts.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Network {
    /// The server players join through (Velocity, BungeeCord).
    #[serde(default)]
    pub proxy: Option<String>,
    /// Where the proxy sends a server's players while it restarts (a lobby or limbo).
    #[serde(default)]
    pub fallback: Option<String>,
}

/// One server.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Server {
    /// The server type: a library id (`minecraft/paper`) or `{ path = "…" }`, an egg in
    /// the repo.
    pub egg: EggRef,
    /// The game version, as the egg's provider names it (`26.3`). Empty: the newest.
    #[serde(default)]
    pub version: Option<String>,
    /// Memory in MiB.
    #[serde(default)]
    pub memory: Option<u64>,
    /// For Java servers: the heap and extra JVM flags.
    #[serde(default)]
    pub java: Option<Java>,
    /// Layers, applied in order.
    #[serde(default)]
    pub layers: Vec<String>,
    /// Files for this server only, applied after its layers.
    #[serde(default)]
    pub files: Option<Files>,
    /// Plugins by name (from `[plugins]`).
    #[serde(default)]
    pub plugins: Vec<String>,
    /// The egg's variables that aren't secret.
    #[serde(default)]
    pub variables: BTreeMap<String, String>,
    /// Secrets by name (from `[secrets]`).
    #[serde(default)]
    pub secrets: Vec<String>,
    /// Log lines that mean "it started fine". Empty: the egg's own.
    #[serde(default)]
    pub check: Vec<String>,
    /// A file of console commands, run once in the server's life.
    #[serde(default)]
    pub once: Option<String>,
    /// Servers to start before this one (and stop after it).
    #[serde(default)]
    pub after: Vec<String>,
    /// The port it wants.
    #[serde(default)]
    pub port: Option<u16>,
    /// Databases it uses, by label (from `[databases]`).
    #[serde(default)]
    pub databases: Vec<String>,
}

/// Where a server's egg comes from.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum EggRef {
    /// A library egg: `minecraft/paper`.
    Library(String),
    /// An egg in the repo: a Pterodactyl JSON file or a Raptr egg's folder.
    Repo { path: String },
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Java {
    /// The heap: a share of the memory (`80%`) or MiB (`4096`).
    #[serde(default)]
    pub heap: Option<String>,
    /// Extra JVM flags.
    #[serde(default)]
    pub flags: Option<String>,
}

/// Files to put in a server: whole files, keys merged into its files, and files only
/// written when missing.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Files {
    /// Whole files or folders, copied over the server's. `"server/files"` copies that
    /// folder into the server's.
    #[serde(default)]
    pub copy: Entries,
    /// Overlays: only their keys are set in the server's file; the rest stays.
    #[serde(default)]
    pub merge: Vec<Merge>,
    /// Written only when missing, then left alone.
    #[serde(default)]
    pub seed: Entries,
    /// Files removed from the server once (things put there by hand before).
    #[serde(default)]
    pub remove: Vec<String>,
}

/// One entry or several; a string is a folder copied into the server's.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum Entries {
    #[default]
    None,
    Folder(String),
    List(Vec<Entry>),
}

impl Entries {
    pub fn list(&self) -> Vec<Entry> {
        match self {
            Entries::None => Vec::new(),
            Entries::Folder(file) => vec![Entry {
                file: file.clone(),
                into: String::new(),
            }],
            Entries::List(list) => list.clone(),
        }
    }
}

/// A file or folder from the repo, and where it goes in the server.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// In the repo.
    pub file: String,
    /// In the server; empty: the top. A folder lands inside it under its own files.
    #[serde(default)]
    pub into: String,
}

/// An overlay merged into one of the server's files.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Merge {
    /// The overlay, in the repo.
    pub file: String,
    /// The server's file it's merged into.
    pub into: String,
    /// `properties`, `yaml`, `json`, `toml`, `ini` or `cfg` (`key value` lines, like a
    /// Source or Rust `server.cfg`); from the name when not given.
    #[serde(default)]
    pub format: Option<Format>,
    /// Make the file when it's missing (otherwise it waits until the server makes it).
    #[serde(default)]
    pub create: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Properties,
    Yaml,
    Json,
    Toml,
    Ini,
    /// One setting per line, the key first: `hostname "My server"`, `maxplayers 32`,
    /// `key=value`. A line with the same key is replaced.
    Cfg,
}

impl Format {
    /// From a file's name: `server.properties`, `paper-global.yml`, `eula.txt`.
    pub fn of(name: &str) -> Option<Format> {
        let lower = name.to_ascii_lowercase();
        let ext = lower.rsplit('.').next().unwrap_or_default();
        Some(match ext {
            "properties" | "txt" => Format::Properties,
            "yml" | "yaml" => Format::Yaml,
            "json" => Format::Json,
            "toml" => Format::Toml,
            "ini" => Format::Ini,
            "cfg" => Format::Cfg,
            _ => return None,
        })
    }
}

/// A plugin, or any jar, and where it comes from: exactly one source.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plugin {
    /// A Modrinth project (slug or id).
    #[serde(default)]
    pub modrinth: Option<String>,
    /// A Hangar project (`ViaVersion`).
    #[serde(default)]
    pub hangar: Option<String>,
    /// A GeyserMC project (`geyser`, `floodgate`).
    #[serde(default)]
    pub geysermc: Option<String>,
    /// A GitHub repository (`owner/name`), with `release` and `asset`, or `artifact`.
    #[serde(default)]
    pub github: Option<String>,
    /// A download address; needs `sha512`.
    #[serde(default)]
    pub url: Option<String>,
    /// A jar in the repo.
    #[serde(default)]
    pub path: Option<String>,

    /// The version to pin; empty: the newest that fits the server.
    #[serde(default)]
    pub version: Option<String>,
    /// For `url`: the file's SHA-512.
    #[serde(default)]
    pub sha512: Option<String>,
    /// For `github`: the release's tag (`server`).
    #[serde(default)]
    pub release: Option<String>,
    /// For `github` releases: the asset's name.
    #[serde(default)]
    pub asset: Option<String>,
    /// For `github`: an Actions artifact's name, from the synced commit's run.
    #[serde(default)]
    pub artifact: Option<String>,
    /// The jar inside an archive (an artifact, or a `.zip`/`.tar.gz` asset).
    #[serde(default)]
    pub inside: Option<String>,
    /// Its name on the server; otherwise its own.
    #[serde(default)]
    pub file: Option<String>,
    /// The folder it goes in; otherwise the egg's plugin folder (`.` is the top).
    #[serde(default)]
    pub dir: Option<String>,
    /// Older names it replaces (`AnchoredSMP-*.jar`), removed when it's installed.
    #[serde(default)]
    pub replaces: Vec<String>,
    /// Where your own build writes it, for dev mode.
    #[serde(default)]
    pub dev: Option<String>,
    /// The loader to look for when it isn't the server's (`velocity`).
    #[serde(default)]
    pub loader: Option<String>,
}

/// Where a plugin comes from, read from [`Plugin`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source<'a> {
    Modrinth(&'a str),
    Hangar(&'a str),
    GeyserMc(&'a str),
    GitHub(&'a str),
    Url(&'a str),
    Path(&'a str),
}

impl Plugin {
    /// Its source, when it names exactly one.
    pub fn source(&self) -> Result<Source<'_>, String> {
        let mut found = Vec::new();
        if let Some(s) = &self.modrinth {
            found.push(Source::Modrinth(s));
        }
        if let Some(s) = &self.hangar {
            found.push(Source::Hangar(s));
        }
        if let Some(s) = &self.geysermc {
            found.push(Source::GeyserMc(s));
        }
        if let Some(s) = &self.github {
            found.push(Source::GitHub(s));
        }
        if let Some(s) = &self.url {
            found.push(Source::Url(s));
        }
        if let Some(s) = &self.path {
            found.push(Source::Path(s));
        }
        match found.len() {
            1 => Ok(found.remove(0)),
            0 => Err(
                "says where it comes from with one of modrinth, hangar, geysermc, github, url or path"
                    .into(),
            ),
            _ => Err("has more than one of modrinth, hangar, geysermc, github, url and path".into()),
        }
    }
}

/// A value kept out of Git.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Secret {
    /// Asked for once, with this question.
    #[serde(default)]
    pub ask: Option<String>,
    /// Made by Raptr once: a random value, the same on every server that names it.
    #[serde(default)]
    pub generate: bool,
    /// May be left empty.
    #[serde(default)]
    pub optional: bool,
}

/// A TOML error as "line 3, column 7: <what's wrong>", without the line itself: the file
/// may not be a blueprint at all, and its lines aren't for showing.
pub fn toml_error(text: &str, e: &toml::de::Error) -> String {
    let message = e.message().trim();
    let Some(span) = e.span() else {
        return message.to_string();
    };
    let before = &text.as_bytes()[..span.start.min(text.len())];
    let line = before.iter().filter(|b| **b == b'\n').count() + 1;
    let start = before
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |i| i + 1);
    let column = String::from_utf8_lossy(&before[start..]).chars().count() + 1;
    format!("line {line}, column {column}: {message}")
}

/// Something wrong in a blueprint, at a place in it (`servers.survival.plugins`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub at: String,
    pub message: String,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.at.is_empty() {
            f.write_str(&self.message)
        } else {
            write!(f, "{}: {}", self.at, self.message)
        }
    }
}

impl Blueprint {
    /// The blueprint as a link with this profile sees it: each server's memory, heap,
    /// flags, variables and port taken from the profile where it gives them. `None`
    /// is the blueprint as written.
    pub fn with_profile(mut self, profile: Option<&str>) -> Result<Blueprint, String> {
        let Some(name) = profile.filter(|p| !p.is_empty()) else {
            return Ok(self);
        };
        let Some(chosen) = self.profiles.get(name).cloned() else {
            let has: Vec<&str> = self.profiles.keys().map(String::as_str).collect();
            return Err(if has.is_empty() {
                format!("The blueprint has no profile {name:?} (it has none).")
            } else {
                format!(
                    "The blueprint has no profile {name:?}; it has {}.",
                    has.join(", ")
                )
            });
        };
        for (server, over) in chosen.servers {
            let Some(s) = self.servers.get_mut(&server) else {
                continue;
            };
            if over.memory.is_some() {
                s.memory = over.memory;
            }
            if over.port.is_some() {
                s.port = over.port;
            }
            if let Some(java) = over.java {
                let base = s.java.get_or_insert(Java {
                    heap: None,
                    flags: None,
                });
                if java.heap.is_some() {
                    base.heap = java.heap;
                }
                if java.flags.is_some() {
                    base.flags = java.flags;
                }
            }
            s.variables.extend(over.variables);
        }
        Ok(self)
    }

    /// Reads a blueprint's text. A syntax error or an unknown key says where (line and
    /// column).
    pub fn parse(text: &str) -> Result<Blueprint, Problem> {
        toml::from_str(text).map_err(|e| Problem {
            at: String::new(),
            message: toml_error(text, &e),
        })
    }

    /// Everything wrong with it, given the repo folder it's in (`root`) and whether a
    /// library egg id exists. Empty: it's fine.
    pub fn check(&self, root: &Path, egg_exists: impl Fn(&str) -> bool) -> Vec<Problem> {
        let mut out = Vec::new();
        let mut problem = |at: String, message: String| out.push(Problem { at, message });

        if self.format != FORMAT {
            problem(
                "format".into(),
                format!(
                    "is {}, and this Raptr reads format {FORMAT}. Update Raptr, or check the number.",
                    self.format
                ),
            );
        }
        if self.servers.is_empty() {
            problem("servers".into(), "has no servers".into());
        }
        let names =
            |kind: &str, keys: &mut dyn Iterator<Item = &String>| -> Vec<(String, String)> {
                keys.filter(|k| !is_name(k))
                    .map(|k| {
                        (
                            format!("{kind}.{k}"),
                            "names use lowercase letters, digits, - and _".to_string(),
                        )
                    })
                    .collect()
            };
        for (at, message) in names("servers", &mut self.servers.keys())
            .into_iter()
            .chain(names("layers", &mut self.layers.keys()))
            .chain(names("plugins", &mut self.plugins.keys()))
        {
            problem(at, message);
        }
        for name in self.secrets.keys() {
            if !is_env_name(name) {
                problem(
                    format!("secrets.{name}"),
                    "secret names are like DB_PASSWORD: letters, digits and _".into(),
                );
            }
        }

        for (name, files) in &self.layers {
            check_files(&format!("layers.{name}"), files, root, &mut problem);
        }
        for (name, plugin) in &self.plugins {
            check_plugin(&format!("plugins.{name}"), plugin, root, &mut problem);
        }
        for (label, database) in &self.databases {
            let at = format!("databases.{label}");
            if !is_label(label) {
                problem(
                    at.clone(),
                    "database names are like luckperms: lowercase letters, digits and _, starting with a letter (at most 32)".into(),
                );
            }
            if database.engine().is_none() {
                problem(
                    format!("{at}.engine"),
                    format!(
                        "{:?} isn't an engine this Raptr runs (mariadb, mysql, postgres, valkey or mongodb)",
                        database.engine.as_deref().unwrap_or_default()
                    ),
                );
            }
            if let Some(engine) = database.engine() {
                for plugin in &database.plugins {
                    if crate::databases::plugins::known(plugin)
                        && !crate::databases::plugins::supports(plugin, engine)
                    {
                        problem(
                            format!("{at}.plugins"),
                            format!(
                                "{} works with {} databases, not {}",
                                crate::databases::plugins::name_of(plugin),
                                crate::databases::plugins::engines_in_words(plugin),
                                engine.name()
                            ),
                        );
                    }
                }
            }
            let mut seen = BTreeSet::new();
            for plugin in &database.plugins {
                if !crate::databases::plugins::known(plugin) {
                    problem(
                        format!("{at}.plugins"),
                        format!(
                            "Raptr can't set up {plugin:?} for a database (it knows {})",
                            crate::databases::plugins::known_ids().join(", ")
                        ),
                    );
                }
                if !seen.insert(plugin) {
                    problem(
                        format!("{at}.plugins"),
                        format!("{plugin:?} is listed twice"),
                    );
                }
            }
        }
        for (name, secret) in &self.secrets {
            if secret.generate && secret.ask.is_some() {
                problem(
                    format!("secrets.{name}"),
                    "is either asked for or generated, not both".into(),
                );
            }
        }

        for (name, server) in &self.servers {
            let at = format!("servers.{name}");
            match &server.egg {
                EggRef::Library(id) if !egg_exists(id) => problem(
                    format!("{at}.egg"),
                    format!(
                        "{id:?} isn't an egg in Raptr's library (for one in the repo: {{ path = \"…\" }})"
                    ),
                ),
                EggRef::Repo { path } => {
                    check_repo_path(&format!("{at}.egg"), path, root, true, &mut problem)
                }
                _ => {}
            }
            if server.memory == Some(0) {
                problem(format!("{at}.memory"), "can't be 0".into());
            }
            if let Some(heap) = server.java.as_ref().and_then(|j| j.heap.as_deref())
                && parse_heap(heap).is_none()
            {
                problem(
                    format!("{at}.java.heap"),
                    format!("{heap:?} isn't a share (\"80%\") or MiB (\"4096\")"),
                );
            }
            for layer in &server.layers {
                if !self.layers.contains_key(layer) {
                    problem(
                        format!("{at}.layers"),
                        format!("{layer:?} isn't one of the [layers]"),
                    );
                }
            }
            if let Some(files) = &server.files {
                check_files(&format!("{at}.files"), files, root, &mut problem);
            }
            let mut seen = BTreeSet::new();
            for plugin in &server.plugins {
                if !self.plugins.contains_key(plugin) {
                    problem(
                        format!("{at}.plugins"),
                        format!("{plugin:?} isn't one of the [plugins]"),
                    );
                }
                if !seen.insert(plugin) {
                    problem(
                        format!("{at}.plugins"),
                        format!("{plugin:?} is listed twice"),
                    );
                }
            }
            let mut seen = BTreeSet::new();
            for database in &server.databases {
                if !self.databases.contains_key(database) {
                    problem(
                        format!("{at}.databases"),
                        format!("{database:?} isn't one of the [databases]"),
                    );
                }
                if !seen.insert(database) {
                    problem(
                        format!("{at}.databases"),
                        format!("{database:?} is listed twice"),
                    );
                }
            }
            if server.databases.len() > MAX_DATABASES {
                problem(
                    format!("{at}.databases"),
                    format!("a server can use at most {MAX_DATABASES} databases"),
                );
            }
            for secret in &server.secrets {
                if !self.secrets.contains_key(secret) {
                    problem(
                        format!("{at}.secrets"),
                        format!("{secret:?} isn't one of the [secrets]"),
                    );
                }
            }
            for key in server.variables.keys() {
                if !is_env_name(key) {
                    problem(
                        format!("{at}.variables.{key}"),
                        "variable names are letters, digits and _".into(),
                    );
                }
                if self.secrets.contains_key(key) {
                    problem(
                        format!("{at}.variables.{key}"),
                        "is a secret: list it in secrets, not variables".into(),
                    );
                }
            }
            if let Some(once) = &server.once {
                check_repo_path(&format!("{at}.once"), once, root, false, &mut problem);
            }
            for other in &server.after {
                if other == name {
                    problem(format!("{at}.after"), "can't be after itself".into());
                } else if !self.servers.contains_key(other) {
                    problem(
                        format!("{at}.after"),
                        format!("{other:?} isn't one of the servers"),
                    );
                }
            }
        }
        for (profile, def) in &self.profiles {
            if !is_name(profile) {
                problem(
                    format!("profiles.{profile}"),
                    "names use lowercase letters, digits, - and _".into(),
                );
            }
            for (name, over) in &def.servers {
                let at = format!("profiles.{profile}.servers.{name}");
                if !self.servers.contains_key(name) {
                    problem(at.clone(), format!("{name:?} isn't one of the servers"));
                }
                if over.memory == Some(0) {
                    problem(format!("{at}.memory"), "can't be 0".into());
                }
                if let Some(heap) = over.java.as_ref().and_then(|j| j.heap.as_deref())
                    && parse_heap(heap).is_none()
                {
                    problem(
                        format!("{at}.java.heap"),
                        format!("{heap:?} isn't a share (\"80%\") or MiB (\"4096\")"),
                    );
                }
                for key in over.variables.keys() {
                    if !is_env_name(key) {
                        problem(
                            format!("{at}.variables.{key}"),
                            "variable names are letters, digits and _".into(),
                        );
                    }
                    if self.secrets.contains_key(key) {
                        problem(
                            format!("{at}.variables.{key}"),
                            "is a secret: list it in secrets, not variables".into(),
                        );
                    }
                }
            }
        }
        if let Some(network) = &self.network {
            for (key, name) in [("proxy", &network.proxy), ("fallback", &network.fallback)] {
                if let Some(name) = name
                    && !self.servers.contains_key(name)
                {
                    problem(
                        format!("network.{key}"),
                        format!("{name:?} isn't one of the servers"),
                    );
                }
            }
        }
        if let Some(cycle) = after_cycle(self) {
            problem(
                "servers".into(),
                format!("start before each other in a circle: {}", cycle.join(" → ")),
            );
        }
        out
    }
}

/// The most databases one server uses (decision 0010).
pub const MAX_DATABASES: usize = 10;

/// A database's label: `luckperms`, `coreprotect_2`. It names the server's variables
/// (`LUCKPERMS_DB_HOST`) and templates (`{{db.luckperms.host}}`).
pub fn is_label(name: &str) -> bool {
    name.len() <= 32
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// `survival`, `anchored-survival`, `viaversion`.
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// `DB_PASSWORD`, `MC_VERSION`.
pub fn is_env_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `"80%"` → a share; `"4096"` → MiB.
pub fn parse_heap(heap: &str) -> Option<Heap> {
    let heap = heap.trim();
    if let Some(share) = heap.strip_suffix('%') {
        let share: u8 = share.trim().parse().ok()?;
        (1..=100).contains(&share).then_some(Heap::Share(share))
    } else {
        let mib: u64 = heap.parse().ok()?;
        (mib > 0).then_some(Heap::Mib(mib))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heap {
    Share(u8),
    Mib(u64),
}

/// A relative path that stays where it's put: no `..`, not absolute.
pub fn plain_relative(path: &str) -> bool {
    let p = Path::new(path);
    !path.trim().is_empty()
        && !path.contains('\\')
        && p.components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

/// A path in the server; empty is its top. Never Raptr's own settings.
fn check_server_path(at: &str, path: &str, problem: &mut impl FnMut(String, String)) {
    if path.is_empty() {
        return;
    }
    if !plain_relative(path) {
        problem(
            at.into(),
            format!("{path:?} must be a path inside the server (no .. and not absolute)"),
        );
    } else if is_settings(path) {
        problem(
            at.into(),
            "raptr.toml is Raptr's own settings; a blueprint can't write it".into(),
        );
    }
}

/// `raptr.toml` at the top of the server, in any case.
pub fn is_settings(path: &str) -> bool {
    let path = path.trim_start_matches("./");
    path.eq_ignore_ascii_case(crate::storage::store::CONFIG_FILE)
}

fn check_repo_path(
    at: &str,
    path: &str,
    root: &Path,
    folder_ok: bool,
    problem: &mut impl FnMut(String, String),
) {
    if !plain_relative(path) {
        problem(
            at.into(),
            format!("{path:?} must be a path inside the repo (no .. and not absolute)"),
        );
        return;
    }
    let full = root.join(path);
    match std::fs::symlink_metadata(&full) {
        Err(_) => problem(at.into(), format!("{path:?} isn't in the repo")),
        Ok(m) if m.file_type().is_symlink() => problem(
            at.into(),
            format!("{path:?} is a symlink; use the file itself"),
        ),
        Ok(m) if m.is_dir() && !folder_ok => problem(at.into(), format!("{path:?} is a folder")),
        // A symlinked folder partway down can still lead out of the repo.
        Ok(_) => {
            let inside = match (root.canonicalize(), full.canonicalize()) {
                (Ok(root), Ok(full)) => full.starts_with(root),
                _ => false,
            };
            if !inside {
                problem(
                    at.into(),
                    format!("{path:?} leads outside the repo (through a symlinked folder)"),
                );
            }
        }
    }
}

fn check_files(at: &str, files: &Files, root: &Path, problem: &mut impl FnMut(String, String)) {
    for (kind, entries) in [("copy", &files.copy), ("seed", &files.seed)] {
        for entry in entries.list() {
            check_repo_path(&format!("{at}.{kind}"), &entry.file, root, true, problem);
            check_server_path(&format!("{at}.{kind}"), &entry.into, problem);
        }
    }
    for merge in &files.merge {
        let at = format!("{at}.merge");
        check_repo_path(&at, &merge.file, root, false, problem);
        if merge.into.is_empty() {
            problem(
                at.clone(),
                format!("{:?} needs `into`: the server's file", merge.file),
            );
        } else {
            check_server_path(&at, &merge.into, problem);
        }
        if merge.format.is_none() && Format::of(&merge.into).is_none() {
            problem(
                at,
                format!(
                    "can't tell {:?}'s format from its name; add format = \"properties\", \"yaml\", \"json\", \"toml\", \"ini\" or \"cfg\"",
                    merge.into
                ),
            );
        }
    }
    for path in &files.remove {
        if path.is_empty() {
            problem(
                format!("{at}.remove"),
                "can't remove the whole server".into(),
            );
        } else {
            check_server_path(&format!("{at}.remove"), path, problem);
        }
    }
}

fn check_plugin(at: &str, plugin: &Plugin, root: &Path, problem: &mut impl FnMut(String, String)) {
    let source = match plugin.source() {
        Ok(s) => s,
        Err(message) => return problem(at.into(), message),
    };
    let only_github = [
        ("release", plugin.release.is_some()),
        ("asset", plugin.asset.is_some()),
        ("artifact", plugin.artifact.is_some()),
    ];
    match source {
        Source::GitHub(repo) => {
            if repo.split('/').count() != 2 || repo.split('/').any(str::is_empty) {
                problem(
                    at.into(),
                    format!("github = {repo:?} should be \"owner/name\""),
                );
            }
            match (&plugin.release, &plugin.asset, &plugin.artifact) {
                (Some(_), Some(_), None) | (None, None, Some(_)) => {}
                (Some(_), None, None) => problem(
                    at.into(),
                    "a release needs `asset`: the file's name in it".into(),
                ),
                _ => problem(
                    at.into(),
                    "takes `release` and `asset`, or `artifact`".into(),
                ),
            }
            if plugin.artifact.is_some() && plugin.inside.is_none() {
                problem(
                    at.into(),
                    "an artifact is a zip: name the jar in it with `inside`".into(),
                );
            }
        }
        _ => {
            for (key, set) in only_github {
                if set {
                    problem(at.into(), format!("`{key}` is only for github"));
                }
            }
        }
    }
    if let Source::Url(url) = source {
        if !url.starts_with("https://") {
            problem(at.into(), "url must start with https://".into());
        }
        match plugin.sha512.as_deref() {
            None => problem(
                at.into(),
                "a url needs sha512, so Raptr can tell it got the right file".into(),
            ),
            Some(h) if h.len() != 128 || !h.chars().all(|c| c.is_ascii_hexdigit()) => {
                problem(at.into(), "sha512 should be 128 hex characters".into())
            }
            _ => {}
        }
    } else if plugin.sha512.is_some() {
        problem(at.into(), "`sha512` is only for url".into());
    }
    if let Source::Path(path) = source {
        check_repo_path(&format!("{at}.path"), path, root, false, problem);
    }
    if plugin.version.is_some()
        && matches!(source, Source::Url(_) | Source::Path(_) | Source::GitHub(_))
    {
        problem(
            at.into(),
            "`version` is for modrinth, hangar and geysermc".into(),
        );
    }
    if let Some(file) = &plugin.file
        && (file.contains('/') || file.contains('\\') || file.is_empty())
    {
        problem(
            at.into(),
            "`file` is a name, not a path (use `dir` for the folder)".into(),
        );
    }
    if let Some(dir) = &plugin.dir
        && dir != "."
    {
        check_server_path(&format!("{at}.dir"), dir, problem);
    }
    if let Some(dev) = &plugin.dev
        && !plain_relative(dev)
    {
        problem(format!("{at}.dev"), "must be a path inside the repo".into());
    }
    for pattern in &plugin.replaces {
        if pattern.contains('/') || pattern.is_empty() {
            problem(
                format!("{at}.replaces"),
                format!("{pattern:?} should be a file name, with * for any part"),
            );
        }
    }
}

/// A circle in `after`, if there is one: `a → b → a`.
fn after_cycle(blueprint: &Blueprint) -> Option<Vec<String>> {
    fn visit<'a>(
        b: &'a Blueprint,
        name: &'a str,
        path: &mut Vec<&'a str>,
        done: &mut BTreeSet<&'a str>,
    ) -> Option<Vec<String>> {
        if let Some(at) = path.iter().position(|n| *n == name) {
            let mut cycle: Vec<String> = path[at..].iter().map(|s| s.to_string()).collect();
            cycle.push(name.to_string());
            return Some(cycle);
        }
        if !done.insert(name) {
            return None;
        }
        path.push(name);
        for next in b
            .servers
            .get(name)
            .map(|s| s.after.as_slice())
            .unwrap_or_default()
        {
            if b.servers.contains_key(next.as_str())
                && let Some(c) = visit(b, next, path, done)
            {
                return Some(c);
            }
        }
        path.pop();
        None
    }
    let mut done = BTreeSet::new();
    for name in blueprint.servers.keys() {
        if let Some(c) = visit(blueprint, name, &mut Vec::new(), &mut done) {
            return Some(c);
        }
    }
    None
}

impl Blueprint {
    /// The servers in the order to start them: each after the ones in its `after`
    /// (stop in the reverse order). The blueprint's own order otherwise.
    pub fn start_order(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        fn visit(b: &Blueprint, name: &str, out: &mut Vec<String>, seen: &mut BTreeSet<String>) {
            if !seen.insert(name.to_string()) {
                return;
            }
            if let Some(s) = b.servers.get(name) {
                for before in &s.after {
                    visit(b, before, out, seen);
                }
            }
            out.push(name.to_string());
        }
        let mut seen = BTreeSet::new();
        for name in self.servers.keys() {
            visit(self, name, &mut out, &mut seen);
        }
        out
    }
}

/// `*` matches any part of a name: `AnchoredSMP-*.jar`.
pub fn glob_match(pattern: &str, name: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == name;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if !name.starts_with(first) || !name.ends_with(last) || name.len() < first.len() + last.len() {
        return false;
    }
    let mut rest = &name[first.len()..name.len() - last.len()];
    for part in &parts[1..parts.len() - 1] {
        match rest.find(part) {
            Some(i) => rest = &rest[i + part.len()..],
            None => return false,
        }
    }
    true
}

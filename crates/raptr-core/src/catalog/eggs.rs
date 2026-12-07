//! Importing eggs (Pterodactyl's PTDL_v1 and PTDL_v2, Pelican's, and RPTR_v1, which is
//! PTDL_v2 with Raptr's settings at the top level) as recipes. Imported eggs run on the
//! Docker backend, using the egg's own images and install script, the way Pterodactyl's
//! Wings runs them.
//!
//! Raptr's settings for an egg (CPU types, backup hooks, player counts, add-ons) come
//! from the library's `raptr.yaml`, top-level fields in an RPTR_v1 egg, or `x-raptr` in
//! any other.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use crate::catalog::recipe::{
    AddonKind, Addons, BackupCommands, ConfigFile, ConfigFormat, DockerSpec, EggParts,
    IMAGE_VARIABLE, ImageChoice, InstallScript, Protocol, ProviderKind, Recipe, RuntimeKind,
    Startup, Variable, VariableKind,
};
use crate::model::BackendKind;

#[derive(Deserialize)]
struct Egg {
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    features: Option<Vec<String>>,
    /// PTDL_v2: label → image, first is the default.
    #[serde(default)]
    docker_images: Option<serde_json::Map<String, Value>>,
    /// PTDL_v1 (RPTR_v1 puts its icon here, as a `data:` URL).
    #[serde(default)]
    image: Option<String>,
    #[serde(default)]
    images: Option<Vec<String>>,
    startup: String,
    #[serde(default)]
    config: EggConfig,
    #[serde(default)]
    scripts: Option<Scripts>,
    #[serde(default)]
    variables: Vec<EggVariable>,
    /// RPTR_v1: Raptr's settings at the top level.
    #[serde(flatten)]
    raptr: RaptrSettings,
    #[serde(rename = "x-raptr", default)]
    x_raptr: Option<RaptrSettings>,
}

/// Raptr's settings for an egg (`raptr.yaml`, or `x-raptr` in the egg).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RaptrSettings {
    /// CPU types the game runs on: `amd64`, `arm64`.
    #[serde(default)]
    pub arch: Vec<String>,
    #[serde(default)]
    pub players: Option<PlayerQuery>,
    /// `plugins`, `mods`, `datapacks`.
    #[serde(default)]
    pub addons: BTreeMap<String, AddonSettings>,
    #[serde(default)]
    pub backup: Option<BackupHooks>,
    #[serde(default)]
    pub install: Option<InstallSettings>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InstallSettings {
    /// How long the install script may run: `90s`, `30m`, `2h`, or seconds.
    #[serde(default)]
    pub timeout: Option<Value>,
}

/// `90s`, `30m`, `2h`, `1h30m` or a number of seconds.
fn duration_secs(value: &Value) -> Option<u64> {
    if let Some(n) = value.as_u64() {
        return Some(n);
    }
    let text = value.as_str()?.trim();
    if let Ok(n) = text.parse() {
        return Some(n);
    }
    let (mut total, mut number) = (0u64, String::new());
    for c in text.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let unit = match c {
            's' => 1,
            'm' => 60,
            'h' => 3600,
            _ => return None,
        };
        total += number.parse::<u64>().ok()? * unit;
        number.clear();
    }
    (number.is_empty() && total > 0).then_some(total)
}

#[derive(Debug, Clone, Deserialize)]
pub struct PlayerQuery {
    /// `minecraft` or `source`.
    pub query: String,
    /// The variable holding the port that answers (`QUERY_PORT`); the game's port
    /// otherwise.
    #[serde(default)]
    pub port: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AddonSettings {
    #[serde(default)]
    pub loaders: Vec<String>,
    #[serde(default)]
    pub dir: Option<String>,
    /// The variable holding the game version add-ons must fit.
    #[serde(default)]
    pub version: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BackupHooks {
    #[serde(default)]
    pub pre: Vec<String>,
    #[serde(default)]
    pub post: Vec<String>,
    #[serde(default)]
    pub wait_for: Option<String>,
}

impl RaptrSettings {
    /// Reads a library entry's `raptr.yaml`.
    pub fn from_yaml(text: &str) -> Result<Self, String> {
        serde_norway::from_str(text).map_err(|e| format!("raptr.yaml: {e}"))
    }

    fn is_empty(&self) -> bool {
        self.arch.is_empty()
            && self.players.is_none()
            && self.addons.is_empty()
            && self.backup.is_none()
            && self.install.is_none()
    }
}

#[derive(Deserialize, Default)]
struct EggConfig {
    /// These are JSON documents stored as strings (or, in some exports, objects).
    #[serde(default)]
    files: Option<Value>,
    #[serde(default)]
    startup: Option<Value>,
    #[serde(default)]
    stop: Option<String>,
}

#[derive(Deserialize)]
struct Scripts {
    installation: Option<Installation>,
}

#[derive(Deserialize)]
struct Installation {
    script: Option<String>,
    container: Option<String>,
    entrypoint: Option<String>,
    /// Raptr's eggs may say how long their install takes.
    #[serde(default)]
    timeout: Option<Value>,
}

#[derive(Deserialize)]
struct EggVariable {
    name: String,
    #[serde(default)]
    description: Option<String>,
    env_variable: String,
    #[serde(default)]
    default_value: Option<Value>,
    #[serde(default = "yes")]
    user_viewable: bool,
    /// `a|b|c` (Pterodactyl) or a list (Pelican).
    #[serde(default)]
    rules: Option<Value>,
}

fn yes() -> bool {
    true
}

/// What the library knows about an egg beyond the egg itself.
pub struct LibraryHints<'a> {
    /// `minecraft/paper`.
    pub id: &'a str,
    pub settings: Option<RaptrSettings>,
    /// The port players use, unless the user picks another.
    pub default_port: u16,
}

/// A recipe that only names a library entry; the egg itself comes from the library
/// built into the app, so servers made from it follow the app's updates.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LibraryStub {
    library: String,
}

/// What [`crate::Core`] saves for a server made from the library.
pub fn library_stub(id: &str) -> String {
    serde_json::json!({ "library": id }).to_string()
}

/// A JSON field that may be a string holding JSON, or JSON already.
fn embedded(value: &Option<Value>) -> Option<Value> {
    match value {
        Some(Value::String(s)) if s.trim().is_empty() => None,
        Some(Value::String(s)) => serde_json::from_str(s).ok(),
        Some(Value::Null) | None => None,
        Some(other) => Some(other.clone()),
    }
}

fn slug(name: &str) -> String {
    let mut out: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    while out.contains("--") {
        out = out.replace("--", "-");
    }
    out.trim_matches('-').chars().take(40).collect()
}

fn value_text(value: &Option<Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

fn plain_variable(key: &str, label: &str) -> Variable {
    Variable {
        key: key.into(),
        label: label.into(),
        help: None,
        kind: VariableKind::String,
        default: String::new(),
        hidden: false,
        advanced: false,
        protocol: Protocol::Tcp,
        min: None,
        max: None,
        options: Vec::new(),
        required: false,
        pattern: None,
        min_len: None,
        max_len: None,
    }
}

/// Splits Laravel rules at `|`, except inside a `regex:` pattern (`regex:/^(a|b)$/`).
fn split_rules(rules: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut open_regex = false;
    for part in rules.split('|') {
        if open_regex && let Some(last) = out.last_mut() {
            last.push('|');
            last.push_str(part);
            open_regex = !regex_closed(last);
            continue;
        }
        out.push(part.to_string());
        let part = part.trim();
        if part.starts_with("regex:") || part.starts_with("not_regex:") {
            open_regex = !regex_closed(part);
        }
    }
    out.into_iter().map(|r| r.trim().to_string()).collect()
}

/// Whether `regex:/…/flags` has its closing delimiter.
fn regex_closed(rule: &str) -> bool {
    let body = rule.split_once(':').map_or("", |(_, b)| b.trim());
    php_regex_parts(body).is_some()
}

/// `/body/flags` → (body, flags), with any delimiter PHP allows.
fn php_regex_parts(text: &str) -> Option<(&str, &str)> {
    let open = text.chars().next()?;
    let close = match open {
        '(' => ')',
        '{' => '}',
        '[' => ']',
        '<' => '>',
        c if c.is_alphanumeric() || c == '\\' || c.is_whitespace() => return None,
        c => c,
    };
    let start = open.len_utf8();
    let end = text.rfind(close)?;
    if end < start {
        return None;
    }
    let flags = &text[end + close.len_utf8()..];
    flags
        .chars()
        .all(|c| "imsxuUAD".contains(c))
        .then(|| (&text[start..end], flags))
}

/// A PHP (PCRE) pattern as a Rust regex, or `None` if it uses what Rust's can't do.
fn php_regex(text: &str) -> Option<String> {
    let (body, flags) = php_regex_parts(text.trim())?;
    let mut inline: String = flags.chars().filter(|c| "imsx".contains(*c)).collect();
    if flags.contains('U') {
        return None;
    }
    let mut pattern = String::new();
    if !inline.is_empty() {
        inline = format!("(?{inline})");
        pattern.push_str(&inline);
    }
    if flags.contains('A') {
        pattern.push('^');
    }
    pattern.push_str(body);
    regex::Regex::new(&pattern).ok().map(|_| pattern)
}

/// Laravel's parameter list: `in: a, b` or `in:"a,b",c`.
fn rule_params(params: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for c in params.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut current).trim().to_string()),
            c => current.push(c),
        }
    }
    out.push(current.trim().to_string());
    out
}

/// Names that people usually want to set when they make the server; everything
/// else an egg asks for goes under "Advanced".
fn is_basic(key: &str) -> bool {
    [
        "VERSION",
        "NAME",
        "PASSWORD",
        "PASS",
        "MAX_PLAYERS",
        "SEED",
        "WORLD",
        "MOTD",
    ]
    .iter()
    .any(|word| key.contains(word))
}

fn variable(v: &EggVariable) -> Variable {
    let rules: Vec<String> = match &v.rules {
        Some(Value::String(s)) => split_rules(s),
        Some(Value::Array(list)) => list
            .iter()
            .filter_map(|r| r.as_str().map(|s| s.trim().to_string()))
            .collect(),
        _ => Vec::new(),
    };
    let has = |name: &str| rules.iter().any(|r| r == name);
    let param = |name: &str| {
        rules
            .iter()
            .find_map(|r| r.strip_prefix(name)?.strip_prefix(':').map(str::to_string))
    };
    let default = value_text(&v.default_value);
    let numeric = has("integer") || has("int") || has("numeric");
    // An "integer" whose default isn't a number would never validate.
    let kind = if numeric && default.parse::<i64>().is_ok() {
        VariableKind::Int
    } else {
        VariableKind::String
    };
    let (mut min, mut max) = (
        param("min").and_then(|n| n.trim().parse::<i64>().ok()),
        param("max").and_then(|n| n.trim().parse::<i64>().ok()),
    );
    if let Some((a, b)) = param("between").as_deref().and_then(|r| r.split_once(',')) {
        min = a.trim().parse().ok();
        max = b.trim().parse().ok();
    }
    if let Some(n) = param("size").and_then(|n| n.trim().parse().ok()) {
        (min, max) = (Some(n), Some(n));
    }
    let mut out = plain_variable(&v.env_variable, &v.name);
    out.help = v.description.clone().filter(|d| !d.is_empty());
    out.kind = kind;
    out.default = default.clone();
    out.hidden = !v.user_viewable;
    // Hidden values can't be filled in, so they're never required.
    out.required = has("required") && v.user_viewable;
    if kind == VariableKind::Int {
        (out.min, out.max) = (min, max);
    } else {
        out.min_len = min.and_then(|n| usize::try_from(n).ok());
        out.max_len = max.and_then(|n| usize::try_from(n).ok());
    }
    if let Some(list) = param("in") {
        out.options = rule_params(&list);
    } else if has("boolean") || has("bool") {
        out.options = if default == "true" || default == "false" {
            vec!["true".into(), "false".into()]
        } else {
            vec!["1".into(), "0".into()]
        };
    }
    out.pattern = param("regex").and_then(|p| php_regex(&p));
    // Extra ports (query, RCON): Docker has to publish them too.
    if v.env_variable.ends_with("PORT")
        && default.parse::<u16>().is_ok_and(|p| p >= 1024)
        && out.options.is_empty()
    {
        out.kind = VariableKind::Port;
        out.protocol = Protocol::Both;
        (out.min, out.max) = (None, None);
    }
    out.advanced = out.kind == VariableKind::Port
        || !(is_basic(&v.env_variable) || (out.required && default.is_empty()));
    // Some eggs' defaults break their own rules; loosen rather than refuse the egg.
    if !default.is_empty() && out.check(&default).is_err() {
        out.pattern = None;
        out.options.clear();
        (out.min_len, out.max_len) = (None, None);
        if out.check(&default).is_err() {
            (out.min, out.max) = (None, None);
        }
    }
    out
}

/// Turns Pterodactyl's `{{server.build.…}}` placeholders into ours. `None` when the
/// value uses something we can't provide.
fn translate(value: &str, keys: &[String]) -> Option<String> {
    let mut out = value
        .replace("{{server.build.default.port}}", "{{PORT}}")
        .replace("{{server.allocations.default.port}}", "{{PORT}}")
        .replace("{{server.build.memory}}", "{{MEMORY}}")
        .replace("{{server.build.memory_limit}}", "{{MEMORY}}")
        .replace("{{server.build.default.ip}}", "0.0.0.0")
        .replace("{{server.allocations.default.ip}}", "0.0.0.0");
    let aliases = [("SERVER_PORT", "PORT"), ("SERVER_MEMORY", "MEMORY")];
    for key in keys.iter().map(|k| (k.as_str(), k.as_str())).chain(aliases) {
        let (name, ours) = key;
        for form in ["server.build.env.", "server.environment.", "env."] {
            out = out.replace(&format!("{{{{{form}{name}}}}}"), &format!("{{{{{ours}}}}}"));
        }
    }
    out = out.replace("{{SERVER_IP}}", "0.0.0.0");
    // Anything left must be one of our own keys.
    let mut rest = out.as_str();
    while let Some(start) = rest.find("{{") {
        let end = rest[start..].find("}}")? + start;
        if !keys.iter().any(|k| *k == rest[start + 2..end].trim()) {
            return None;
        }
        rest = &rest[end + 2..];
    }
    Some(out)
}

/// The text a backup waits for. Library hooks can be `regex:…`; recipes match plain
/// text, so this keeps the pattern's literal start (`regex:Saved the (game|world)` →
/// `Saved the `).
fn wait_text(wait_for: &str) -> Option<String> {
    let Some(pattern) = wait_for.strip_prefix("regex:") else {
        return Some(wait_for.to_string()).filter(|s| !s.is_empty());
    };
    let first = pattern.split('|').next().unwrap_or_default();
    let literal: String = first
        .chars()
        .take_while(|c| !"()[]{}.*+?\\^$".contains(*c))
        .collect();
    Some(literal).filter(|s| s.trim().len() >= 3)
}

fn addon_kind(name: &str) -> Option<AddonKind> {
    match name {
        "plugins" => Some(AddonKind::Plugin),
        "mods" => Some(AddonKind::Mod),
        "datapacks" => Some(AddonKind::Datapack),
        _ => None,
    }
}

/// `x86_64` → `amd64`, `aarch64` → `arm64`.
fn normal_arch(arch: &str) -> String {
    match arch {
        "x86_64" | "x86-64" => "amd64".into(),
        "aarch64" => "arm64".into(),
        other => other.to_lowercase(),
    }
}

/// Converts an egg into a recipe. A library stub (`{"library": "minecraft/quilt"}`)
/// becomes that library entry's recipe.
pub fn convert(json: &str) -> Result<Recipe, String> {
    if let Ok(stub) = serde_json::from_str::<LibraryStub>(json) {
        return crate::catalog::library::recipe(&stub.library);
    }
    convert_with(json, None)
}

/// Converts an egg, with what the library knows about it.
pub fn convert_with(json: &str, library: Option<LibraryHints>) -> Result<Recipe, String> {
    let egg: Egg =
        serde_json::from_str(json).map_err(|e| format!("this isn't a Pterodactyl egg: {e}"))?;

    let mut settings = library
        .as_ref()
        .and_then(|l| l.settings.clone())
        .unwrap_or_default();
    if settings.is_empty() {
        settings = if egg.raptr.is_empty() {
            egg.x_raptr.clone().unwrap_or_default()
        } else {
            egg.raptr.clone()
        };
    }
    let features = egg.features.clone().unwrap_or_default();

    let mut choices: Vec<ImageChoice> = egg
        .docker_images
        .iter()
        .flatten()
        .filter_map(|(label, image)| {
            Some(ImageChoice {
                label: label.clone(),
                image: image.as_str()?.to_string(),
            })
        })
        .collect();
    if choices.is_empty() {
        let image = egg
            .image
            .clone()
            .filter(|i| !i.starts_with("data:"))
            .or_else(|| egg.images.as_ref().and_then(|i| i.first().cloned()))
            .ok_or("the egg has no Docker image")?;
        choices.push(ImageChoice {
            label: image.clone(),
            image: image.clone(),
        });
    }
    let image = choices[0].image.clone();

    let mut variables = vec![
        Variable {
            help: Some("The most memory the server may use.".into()),
            kind: VariableKind::Int,
            default: "2048".into(),
            min: Some(256),
            max: Some(65536),
            ..plain_variable("MEMORY", "Memory (MB)")
        },
        Variable {
            help: Some("Players join on this port.".into()),
            kind: VariableKind::Port,
            default: library
                .as_ref()
                .map_or(25565, |l| l.default_port)
                .to_string(),
            advanced: true,
            protocol: Protocol::Both,
            ..plain_variable("PORT", "Port")
        },
    ];
    if choices.len() > 1 {
        let java = features.iter().any(|f| f == "java_version");
        variables.push(Variable {
            help: Some(if java {
                "The Java the server runs on. The newest works for current versions; \
                 older Minecraft versions need an older Java."
                    .into()
            } else {
                "Which build of the runtime the server runs in.".into()
            }),
            default: choices[0].label.clone(),
            options: choices.iter().map(|c| c.label.clone()).collect(),
            advanced: true,
            ..plain_variable(
                IMAGE_VARIABLE,
                if java { "Java version" } else { "Runtime" },
            )
        });
    }
    variables.extend(
        egg.variables
            .iter()
            // Raptr provides these itself.
            .filter(|v| {
                ![
                    "MEMORY",
                    "PORT",
                    "SERVER_MEMORY",
                    "SERVER_PORT",
                    IMAGE_VARIABLE,
                ]
                .contains(&v.env_variable.as_str())
            })
            .filter(|v| {
                v.env_variable
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
            })
            .map(variable),
    );
    let keys: Vec<String> = variables.iter().map(|v| v.key.clone()).collect();

    let mut config_files = Vec::new();
    let mut skipped = Vec::new();
    if let Some(Value::Object(files)) = embedded(&egg.config.files) {
        for (path, rule) in files {
            let parser = rule.get("parser").and_then(Value::as_str).unwrap_or("file");
            let format = match parser {
                "properties" => ConfigFormat::Properties,
                "file" => ConfigFormat::File,
                "ini" => ConfigFormat::Ini,
                "json" => ConfigFormat::Json,
                "yaml" | "yml" => ConfigFormat::Yaml,
                "xml" => ConfigFormat::Xml,
                other => {
                    skipped.push(format!("{path} ({other})"));
                    continue;
                }
            };
            let mut set = BTreeMap::new();
            if let Some(Value::Object(find)) = rule.get("find") {
                for (key, value) in find {
                    let text = match value {
                        Value::String(s) => Some(s.clone()),
                        Value::Number(_) | Value::Bool(_) => Some(value.to_string()),
                        // Conditional rules (`{"regex:…": "…"}`) aren't supported.
                        _ => None,
                    };
                    match text.and_then(|t| translate(&t, &keys)) {
                        Some(text) => {
                            set.insert(key.clone(), text);
                        }
                        None => skipped.push(format!("{path}: {key}")),
                    }
                }
            }
            if !set.is_empty() && !path.contains("..") && !path.starts_with('/') {
                config_files.push(ConfigFile { path, format, set });
            }
        }
    }

    let done_any = match embedded(&egg.config.startup).and_then(|s| s.get("done").cloned()) {
        Some(Value::String(s)) => vec![s],
        Some(Value::Array(items)) => items
            .into_iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    };
    // Library done lines may be patterns (`regex:VirtualServerBase.*listening on`).
    let (patterns, done_any): (Vec<String>, Vec<String>) = done_any
        .into_iter()
        .filter(|s| !s.is_empty())
        .partition(|s| s.starts_with("regex:"));
    let done_regex: Vec<regex::Regex> = patterns
        .iter()
        .filter_map(|p| regex::Regex::new(&p["regex:".len()..]).ok())
        .collect();

    let install_timeout = settings
        .install
        .as_ref()
        .and_then(|i| i.timeout.as_ref())
        .and_then(duration_secs);
    let install = egg.scripts.and_then(|s| s.installation).and_then(|i| {
        let script = i.script.filter(|s| !s.trim().is_empty())?;
        Some(InstallScript {
            container: i
                .container
                .unwrap_or_else(|| "ghcr.io/pterodactyl/installers:debian".into()),
            entrypoint: i.entrypoint.unwrap_or_else(|| "bash".into()),
            script,
            timeout_secs: install_timeout.or(i.timeout.as_ref().and_then(duration_secs)),
        })
    });

    let eula = features
        .iter()
        .any(|f| f == "eula")
        .then_some(crate::catalog::recipe::Eula::Minecraft);

    let description = egg
        .description
        .unwrap_or_default()
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(300)
        .collect();

    let stop = egg
        .config
        .stop
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "stop".into());
    let minecraft_java = settings
        .players
        .as_ref()
        .is_some_and(|p| p.query == "minecraft")
        || done_any.iter().any(|d| d.contains(")! For help, type"));
    let java_server_line = done_any.iter().any(|d| d.contains(")! For help, type"));
    let backup = match &settings.backup {
        Some(hooks) => Some(BackupCommands {
            pause: hooks.pre.clone(),
            wait_for: hooks.wait_for.as_deref().and_then(wait_text),
            resume: hooks.post.clone(),
        }),
        // Java servers (not proxies) save safely without saying so.
        None if java_server_line && stop == "stop" => Some(BackupCommands {
            pause: vec!["save-off".into(), "save-all flush".into()],
            wait_for: Some("Saved the ".into()),
            resume: vec!["save-on".into()],
        }),
        None => None,
    };
    let mut version_variable = None;
    let addons = settings
        .addons
        .iter()
        .filter_map(|(name, a)| {
            let kind = addon_kind(name)?;
            version_variable = version_variable.clone().or(a.version.clone());
            Some(Addons {
                kind,
                loaders: a.loaders.clone(),
                folder: a.dir.clone().filter(|d| d != kind.default_folder()),
            })
        })
        .collect();

    let id = match &library {
        Some(l) => format!("lib-{}", slug(&l.id.replace('/', "-"))),
        None => format!("egg-{}", slug(&egg.name)),
    };
    let game = if minecraft_java {
        "Minecraft: Java Edition".to_string()
    } else {
        egg.name.clone()
    };
    let recipe = Recipe {
        id,
        name: egg.name,
        game,
        description,
        provider: ProviderKind::None,
        runtime: RuntimeKind::None,
        eula,
        platforms: vec!["windows".into(), "macos".into(), "linux".into()],
        backends: vec![BackendKind::Docker],
        docker: Some(DockerSpec { image, choices }),
        startup: Startup {
            command: egg.startup,
            done: Vec::new(),
            done_any,
            done_regex,
            stop,
        },
        variables,
        config_files,
        backup,
        addons,
        steam: None,
        env: BTreeMap::new(),
        executables: Vec::new(),
        keep_files: Vec::new(),
        folders: Vec::new(),
        arch: settings.arch.iter().map(|a| normal_arch(a)).collect(),
        egg: Some(EggParts {
            install,
            skipped,
            library: library.map(|l| l.id.to_string()),
            version_variable,
            // Steam's query (A2S); the Minecraft ping is decided by `game`.
            source_query: settings
                .players
                .as_ref()
                .filter(|p| p.query == "source")
                .map(|p| p.port.clone().unwrap_or_else(|| "PORT".into()))
                .filter(|key| keys.contains(key)),
        }),
    };
    recipe.validate()?;
    Ok(recipe)
}

#[cfg(test)]
mod tests;

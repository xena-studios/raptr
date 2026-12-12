//! Making a blueprint from a server ("Save as blueprint"): which of its files are
//! configs worth keeping, secrets taken out of them, and the blueprint file written.

use std::collections::BTreeMap;
use std::path::Path;

/// Config files a blueprint keeps, by extension.
const CONFIG_EXTENSIONS: &[&str] = &[
    "properties",
    "yml",
    "yaml",
    "json",
    "toml",
    "conf",
    "cfg",
    "ini",
    "txt",
    "hocon",
    "json5",
    "xml",
    "lua",
];

/// Folders whose files count as config wherever they are (`ShooterGame/Saved/Config/…`,
/// `BepInEx/config`, `oxide/config`, `cfg/`).
const CONFIG_FOLDERS: &[&str] = &["config", "configs", "cfg", "settings", "serverconfig"];

/// Never kept: what the game, its players and Raptr write, and what the EULA needs a
/// person to accept.
const LEFT_OUT_FILES: &[&str] = &[
    "eula.txt",
    "raptr.toml",
    "usercache.json",
    "usernamecache.json",
    "ops.json",
    "whitelist.json",
    "allowlist.json",
    "banned-players.json",
    "banned-ips.json",
    "permissions.json",
    "version_history.json",
    "help.yml",
    "commands.yml",
];

/// Folders never looked in.
const LEFT_OUT_FOLDERS: &[&str] = &[
    "logs",
    "crash-reports",
    "cache",
    ".cache",
    "libraries",
    "versions",
    "bundler",
    "debug",
    "world",
    "world_nether",
    "world_the_end",
    "worlds",
    "userdata",
    "playerdata",
    "players",
    "data",
    "backups",
    "steamcmd",
    "steamapps",
    ".git",
    "node_modules",
    // A game's own install: engines, binaries and content.
    "engine",
    "binaries",
    "content",
    "paks",
    "linux64",
    "win64",
    "managed",
    "mono",
];

/// The biggest config file kept.
const MAX_SIZE: u64 = 1024 * 1024;

/// The server's config files worth keeping in a blueprint, relative to its folder:
/// text configs at the top, in `config/`, and in each plugin's (or mod's) folder,
/// without worlds, logs, caches, player lists, plugin data and big files.
pub fn pick_files(folder: &Path, plugin_dir: &str, declared: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let walker = walkdir::WalkDir::new(folder)
        .follow_links(false)
        .max_depth(8)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 || !e.file_type().is_dir() {
                return true;
            }
            let name = e.file_name().to_string_lossy().to_lowercase();
            // A world: any folder with level.dat in it.
            !LEFT_OUT_FOLDERS.contains(&name.as_str())
                && !name.starts_with(".raptr")
                && !e.path().join("level.dat").exists()
        });
    for entry in walker.flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(folder) else {
            continue;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let ext = name.rsplit('.').next().unwrap_or_default();
        if !CONFIG_EXTENSIONS.contains(&ext)
            || LEFT_OUT_FILES.contains(&name.as_str())
            || name.starts_with(".raptr")
            || entry.metadata().map(|m| m.len() > MAX_SIZE).unwrap_or(true)
        {
            continue;
        }
        let depth = rel.matches('/').count();
        let top = rel.split('/').next().unwrap_or_default();
        // The top's own files; `config/…`; and `plugins/<Plugin>/…` (one level of
        // subfolder at most).
        let in_config_folder = rel
            .split('/')
            .rev()
            .skip(1)
            .any(|seg| CONFIG_FOLDERS.contains(&seg.to_ascii_lowercase().as_str()));
        let wanted = depth == 0
            || top == "config"
            || in_config_folder
            || declared.iter().any(|d| d.trim_start_matches("./") == rel)
            || (!plugin_dir.is_empty() && rel.starts_with(&format!("{plugin_dir}/")) && depth <= 3);
        if !wanted {
            continue;
        }
        if looks_binary(entry.path()) {
            continue;
        }
        out.push(rel);
    }
    out
}

fn looks_binary(path: &Path) -> bool {
    let Ok(bytes) = std::fs::read(path) else {
        return true;
    };
    bytes.iter().take(8000).any(|b| *b == 0)
}

/// A secret taken out of a config file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Its name in the blueprint (`DB_PASSWORD`).
    pub name: String,
    pub value: String,
    /// Where it was, for the question: `password in plugins/LuckPerms/config.yml`.
    pub key: String,
}

/// Whether a key names something secret.
pub fn secret_key(key: &str) -> bool {
    let k = key.to_ascii_lowercase().replace(['-', '.', ' '], "_");
    const WORDS: &[&str] = &[
        "password",
        "passwd",
        "pass",
        "secret",
        "token",
        "apikey",
        "api_key",
        "private_key",
        "privatekey",
        "license",
        "licence",
        "webhook",
        "auth_key",
        "access_key",
        "client_secret",
        "rcon_password",
        "forwarding_secret",
        "credentials",
    ];
    let k = k.trim_matches('_');
    // Where a secret is kept isn't the secret.
    if k.ends_with("_file") || k.ends_with("_path") || k.ends_with("_location") {
        return false;
    }
    WORDS
        .iter()
        .any(|w| k == *w || k.ends_with(&format!("_{w}")) || k.starts_with(&format!("{w}_")))
        || k.ends_with("password")
        || k.ends_with("secret")
        || k.ends_with("token")
}

/// A value that's empty or plainly not a secret.
fn not_a_value(v: &str) -> bool {
    let t = v.trim().trim_matches(['"', '\'']);
    t.is_empty()
        || t.contains("${")
        || t.contains("{{")
        || matches!(
            t.to_ascii_lowercase().as_str(),
            "null"
                | "none"
                | "~"
                | "true"
                | "false"
                | "changeme"
                | "change-me"
                | "password"
                | "secret"
                | "your-token-here"
                | "[]"
                | "{}"
        )
}

/// A name for a secret from where it was: `plugins/LuckPerms/config.yml` and
/// `password` → `LUCKPERMS_PASSWORD`.
fn name_for(rel: &str, key: &str, taken: &BTreeMap<String, String>) -> String {
    let clean = |s: &str| -> String {
        s.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_uppercase()
                } else {
                    '_'
                }
            })
            .collect::<String>()
            .split('_')
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join("_")
    };
    let parts: Vec<&str> = rel.split('/').collect();
    let owner = if parts.len() >= 2 && parts[0] != "config" {
        parts[parts.len() - 2]
    } else {
        parts
            .last()
            .and_then(|f| f.split('.').next())
            .unwrap_or("SERVER")
    };
    let leaf = key.rsplit(['.', ':']).next().unwrap_or(key);
    let mut name = format!("{}_{}", clean(owner), clean(leaf));
    if name.starts_with(|c: char| c.is_ascii_digit()) {
        name = format!("S_{name}");
    }
    let base = name.clone();
    let mut n = 2;
    while taken.contains_key(&name) {
        name = format!("{base}_{n}");
        n += 1;
    }
    name
}

/// Takes secrets out of a config file's text, line by line: `key = value`,
/// `key: value` and `"key": "value",`, for keys that name secrets, and passwords in
/// URLs (`postgres://user:pass@host`). Each becomes `${NAME}`, keeping its quotes.
/// `taken` holds names already used (and their values, so one value used twice gets
/// one name).
pub fn scrub(rel: &str, text: &str, taken: &mut BTreeMap<String, String>) -> (String, Vec<Found>) {
    let line_re = regex::Regex::new(
        r#"^(?P<head>\s*(?:-\s+)?["']?(?P<key>[A-Za-z0-9_.\-]+)["']?\s*(?:=|:)\s*)(?P<rest>.*)$"#,
    )
    .expect("regex");
    let url_re =
        regex::Regex::new(r"(?P<pre>[a-z][a-z0-9+.\-]*://[^:/@\s]+:)(?P<pass>[^@\s/]+)(?P<post>@)")
            .expect("regex");
    let mut found = Vec::new();
    let mut out = Vec::with_capacity(text.lines().count());
    let mut use_name =
        |key: String, value: String, taken: &mut BTreeMap<String, String>| -> String {
            if let Some((name, _)) = taken.iter().find(|(_, v)| **v == value) {
                return name.clone();
            }
            let name = name_for(rel, &key, taken);
            taken.insert(name.clone(), value.clone());
            found.push(Found {
                name: name.clone(),
                value,
                key: format!("{key} in {rel}"),
            });
            name
        };
    for line in text.split_inclusive('\n') {
        let (body, newline) = match line.strip_suffix('\n') {
            Some(b) => (b, "\n"),
            None => (line, ""),
        };
        let trimmed = body.trim_start();
        if trimmed.starts_with('#') || trimmed.starts_with("//") || trimmed.starts_with(';') {
            out.push(line.to_string());
            continue;
        }
        let mut new_body = body.to_string();
        if let Some(c) = line_re.captures(body)
            && secret_key(&c["key"])
        {
            let key = c["key"].to_string();
            let rest = &c["rest"];
            let (quote, value, after) = split_value(rest);
            if !not_a_value(&value) && !value.contains("://") {
                let name = use_name(key, value, taken);
                new_body = format!("{}{quote}${{{name}}}{quote}{after}", &c["head"]);
            }
        }
        // Passwords inside connection URLs, whatever the key.
        if url_re.is_match(&new_body) {
            let mut replaced = String::new();
            let mut last = 0;
            for c in url_re.captures_iter(&new_body.clone()) {
                let m = c.get(0).expect("match");
                let pass = c["pass"].to_string();
                if pass.contains("${") || pass.contains("{{") {
                    continue;
                }
                let name = use_name("password".into(), pass, taken);
                replaced.push_str(&new_body[last..m.start()]);
                replaced.push_str(&format!("{}${{{name}}}{}", &c["pre"], &c["post"]));
                last = m.end();
            }
            if last > 0 {
                replaced.push_str(&new_body[last..]);
                new_body = replaced;
            }
        }
        out.push(format!("{new_body}{newline}"));
    }
    (out.concat(), found)
}

/// A value after `key:` / `key =`: its quote (if any), the value, and what follows
/// (a comma, a comment).
fn split_value(rest: &str) -> (String, String, String) {
    let r = rest.trim_end();
    if let Some(q) = r.chars().next().filter(|c| *c == '"' || *c == '\'') {
        if let Some(end) = r[1..].find(q) {
            let value = &r[1..1 + end];
            let after = &rest[1 + end + 1..];
            return (q.to_string(), value.to_string(), after.to_string());
        }
        return (String::new(), r.to_string(), String::new());
    }
    // Unquoted: up to a trailing comma or comment.
    let mut end = r.len();
    if let Some(i) = r.find(" #") {
        end = end.min(i);
    }
    let value = r[..end].trim_end();
    let value = value.strip_suffix(',').unwrap_or(value).trim_end();
    let after = &rest[value.len()..];
    (String::new(), value.to_string(), after.to_string())
}

/// A TOML string, quoted.
pub fn quote(s: &str) -> String {
    toml::Value::String(s.to_string()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_come_out_of_every_format() {
        let mut taken = BTreeMap::new();
        let (text, found) = scrub(
            "plugins/LuckPerms/config.yml",
            "storage-method: postgresql\ndata:\n  address: localhost\n  password: 'hunter2' # db\n  username: lp\n",
            &mut taken,
        );
        assert_eq!(
            text,
            "storage-method: postgresql\ndata:\n  address: localhost\n  password: '${LUCKPERMS_PASSWORD}' # db\n  username: lp\n"
        );
        assert_eq!(found[0].value, "hunter2");
        assert_eq!(found[0].key, "password in plugins/LuckPerms/config.yml");

        let (text, found) = scrub(
            "server.properties",
            "rcon.password=abc123\nmotd=Hi\n",
            &mut taken,
        );
        assert_eq!(text, "rcon.password=${SERVER_PASSWORD}\nmotd=Hi\n");
        assert_eq!(found.len(), 1);

        let (text, _) = scrub(
            "config/app.json",
            "{\n  \"api_key\": \"k-1\",\n  \"db\": \"postgres://user:hunter2@db:5432/x\"\n}\n",
            &mut taken,
        );
        // The same password as LuckPerms': the same name.
        assert!(text.contains("\"api_key\": \"${APP_API_KEY}\","), "{text}");
        assert!(
            text.contains("postgres://user:${LUCKPERMS_PASSWORD}@db"),
            "{text}"
        );

        let (text, found) = scrub(
            "velocity.toml",
            "forwarding-secret-file = \"forwarding.secret\"\nplayer-info-forwarding-mode = \"modern\"\nsecret = \"\"\n",
            &mut taken,
        );
        assert!(found.is_empty(), "{found:?}");
        assert!(text.contains("player-info-forwarding-mode = \"modern\""));
    }

    #[test]
    fn plain_values_stay() {
        let mut taken = BTreeMap::new();
        let src = "password: ''\ntoken: ${TOKEN}\npassword-required: true\n# password: old\n";
        let (text, found) = scrub("a.yml", src, &mut taken);
        assert_eq!(text, src);
        assert!(found.is_empty());
    }

    #[test]
    fn picks_other_games_configs() {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        for (rel, text) in [
            (
                "ShooterGame/Saved/Config/LinuxServer/GameUserSettings.ini",
                "[ServerSettings]\nDifficultyOffset=1\n",
            ),
            ("ShooterGame/Binaries/Linux/thing.ini", "x=1"),
            ("ShooterGame/Content/Paks/a.ini", "x=1"),
            (
                "BepInEx/config/valheim_plus.cfg",
                "[Server]\nenabled=true\n",
            ),
            ("BepInEx/plugins/ValheimPlus.dll", "\0dll"),
            ("server/cfg/server.cfg", "hostname \"Mine\"\n"),
            (
                "Pal/Saved/Config/LinuxServer/PalWorldSettings.ini",
                "[/Script/Pal.PalGameWorldSettings]\n",
            ),
            ("deep/declared/settings.xml", "<x/>"),
            ("steamapps/appmanifest.txt", "x"),
        ] {
            let p = r.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        assert_eq!(
            pick_files(r, "", &["deep/declared/settings.xml".to_string()]),
            [
                "BepInEx/config/valheim_plus.cfg",
                "Pal/Saved/Config/LinuxServer/PalWorldSettings.ini",
                "ShooterGame/Saved/Config/LinuxServer/GameUserSettings.ini",
                "deep/declared/settings.xml",
                "server/cfg/server.cfg",
            ]
        );
    }

    #[test]
    fn picks_configs_not_worlds_or_data() {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        for (rel, text) in [
            ("server.properties", "motd=x"),
            ("eula.txt", "eula=true"),
            ("ops.json", "[]"),
            ("spigot.yml", "a: 1"),
            ("config/paper-global.yml", "b: 2"),
            ("plugins/LuckPerms/config.yml", "c: 3"),
            ("plugins/LuckPerms/luckperms-h2.mv.db", "\0\0"),
            ("plugins/Essentials/userdata/abc.yml", "money: 1"),
            ("world/level.dat", "\0"),
            ("world/paper-world.yml", "d: 4"),
            ("logs/latest.log", "log"),
            ("server.jar", "\0jar"),
        ] {
            let p = r.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        assert_eq!(
            pick_files(r, "plugins", &[]),
            [
                "config/paper-global.yml",
                "plugins/LuckPerms/config.yml",
                "server.properties",
                "spigot.yml"
            ]
        );
    }
}

// ---- Overlays: only what changed from the defaults --------------------------------

use super::format::Format;
use serde_json::Value;

/// An overlay of `server` over `default`: only the keys the server changed or added,
/// with the comments above them. `None` when it can't be made exactly (keep the whole
/// file then); `Some("")` when nothing changed.
pub fn overlay(format: Format, server: &str, default: &str) -> Option<String> {
    let adopted = adopt_own_values(format, server, default);
    let default = adopted.as_str();
    let text = match format {
        Format::Properties => overlay_lines(server, default, false)?,
        Format::Ini => overlay_lines(server, default, true)?,
        Format::Cfg => overlay_cfg(server, default),
        Format::Yaml => overlay_yaml(server, default)?,
        Format::Json => overlay_json(server, default)?,
        Format::Toml => overlay_toml(server, default)?,
    };
    // Merged back onto the defaults, it has to give the server's file exactly.
    if text.trim().is_empty() {
        return same_data(format, server, default).then(String::new);
    }
    let merged = super::merge::merge(format, default, &text).ok()?;
    same_data(format, &merged.text, server).then_some(text)
}

/// Keys whose values belong to the computer or the install, not to a blueprint: ports,
/// the address to listen on, and ids each install makes up.
const OWN_KEYS: &[&str] = &[
    "server-port",
    "query.port",
    "rcon.port",
    "server-ip",
    "serverUuid",
    "server-uuid",
    "server-id",
];

/// The defaults, with the server's own values for [`OWN_KEYS`] (so they never count as
/// changes).
fn adopt_own_values(format: Format, server: &str, default: &str) -> String {
    match format {
        Format::Properties => {
            let pairs: Vec<(String, String)> = line_pairs(server, false)
                .into_iter()
                .filter(|((_, k), _)| OWN_KEYS.contains(&k.as_str()))
                .map(|((_, k), v)| (k, v))
                .collect();
            let pairs: Vec<(&str, String)> =
                pairs.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
            if pairs.is_empty() {
                default.to_string()
            } else {
                crate::minecraft::properties::apply(default, &pairs)
            }
        }
        Format::Yaml => {
            let Ok(Value::Object(s)) = serde_norway::from_str::<Value>(server) else {
                return default.to_string();
            };
            let own: serde_json::Map<String, Value> = s
                .into_iter()
                .filter(|(k, _)| OWN_KEYS.contains(&k.as_str()))
                .collect();
            if own.is_empty() {
                return default.to_string();
            }
            let Ok(text) = serde_norway::to_string(&Value::Object(own)) else {
                return default.to_string();
            };
            super::merge::merge(Format::Yaml, default, &text)
                .map(|m| m.text)
                .unwrap_or_else(|_| default.to_string())
        }
        _ => default.to_string(),
    }
}

/// Whether two files hold the same settings.
fn same_data(format: Format, a: &str, b: &str) -> bool {
    match format {
        Format::Cfg => cfg_lines(a) == cfg_lines(b),
        Format::Properties | Format::Ini => {
            line_pairs(a, format == Format::Ini) == line_pairs(b, format == Format::Ini)
        }
        Format::Yaml => {
            let pa: Option<Value> = serde_norway::from_str(a).ok();
            let pb: Option<Value> = serde_norway::from_str(b).ok();
            pa.is_some() && pa == pb
        }
        Format::Json => {
            let pa: Option<Value> = serde_json::from_str(a).ok();
            pa.is_some() && pa == serde_json::from_str(b).ok()
        }
        Format::Toml => {
            let pa: Option<toml::Table> = a.parse().ok();
            pa.is_some() && pa == b.parse().ok()
        }
    }
}

/// `(section, key) → value` of a properties or INI file.
fn line_pairs(text: &str, sections: bool) -> std::collections::BTreeMap<(String, String), String> {
    let mut out = std::collections::BTreeMap::new();
    let mut section = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with(['#', '!', ';']) {
            continue;
        }
        if sections && t.starts_with('[') && t.ends_with(']') {
            section = t[1..t.len() - 1].to_string();
            continue;
        }
        let sep = if sections {
            t.find('=')
        } else {
            t.find(['=', ':'])
        };
        if let Some(at) = sep {
            out.insert(
                (section.clone(), t[..at].trim().to_string()),
                t[at + 1..].trim().to_string(),
            );
        }
    }
    out
}

/// Properties and INI: the changed lines, with the comments right above them (and
/// their section headers).
fn overlay_lines(server: &str, default: &str, sections: bool) -> Option<String> {
    let defaults = line_pairs(default, sections);
    let mut out: Vec<String> = Vec::new();
    let mut comments: Vec<&str> = Vec::new();
    let mut section = String::new();
    let mut section_written = String::from("\u{0}");
    for line in server.lines() {
        let t = line.trim();
        if t.is_empty() {
            comments.clear();
            continue;
        }
        if t.starts_with(['#', '!', ';']) {
            comments.push(line);
            continue;
        }
        if sections && t.starts_with('[') && t.ends_with(']') {
            section = t[1..t.len() - 1].to_string();
            comments.clear();
            continue;
        }
        let sep = if sections {
            t.find('=')
        } else {
            t.find(['=', ':'])
        };
        if let Some(at) = sep {
            let key = (section.clone(), t[..at].trim().to_string());
            let value = t[at + 1..].trim();
            if defaults.get(&key).map(String::as_str) != Some(value) {
                if sections && section_written != section {
                    if !section.is_empty() {
                        out.push(format!("[{section}]"));
                    }
                    section_written = section.clone();
                }
                out.extend(comments.iter().map(|c| c.to_string()));
                out.push(line.to_string());
            }
        }
        comments.clear();
    }
    Some(if out.is_empty() {
        String::new()
    } else {
        out.join("\n") + "\n"
    })
}

/// A cfg file's settings: each key's last line, spaces evened out.
fn cfg_lines(text: &str) -> std::collections::BTreeMap<String, String> {
    text.lines()
        .filter_map(|l| {
            let k = super::merge::cfg_key(l)?;
            Some((k, l.split_whitespace().collect::<Vec<_>>().join(" ")))
        })
        .collect()
}

/// cfg: the lines whose setting changed or is new, with the comments right above.
fn overlay_cfg(server: &str, default: &str) -> String {
    let defaults = cfg_lines(default);
    let mut out: Vec<&str> = Vec::new();
    let mut comments: Vec<&str> = Vec::new();
    for line in server.lines() {
        match super::merge::cfg_key(line) {
            None if line.trim().is_empty() => comments.clear(),
            None => comments.push(line),
            Some(k) => {
                let even = line.split_whitespace().collect::<Vec<_>>().join(" ");
                if defaults.get(&k) != Some(&even) {
                    out.append(&mut comments);
                    out.push(line);
                }
                comments.clear();
            }
        }
    }
    if out.is_empty() {
        String::new()
    } else {
        out.join("\n") + "\n"
    }
}

/// JSON: the changed values only (objects merge; anything else is whole).
fn diff_value(server: &Value, default: &Value) -> Option<Value> {
    match (server, default) {
        (Value::Object(s), Value::Object(d)) => {
            let mut out = serde_json::Map::new();
            for (k, v) in s {
                match d.get(k) {
                    Some(dv) => {
                        if let Some(changed) = diff_value(v, dv) {
                            out.insert(k.clone(), changed);
                        }
                    }
                    None => {
                        out.insert(k.clone(), v.clone());
                    }
                }
            }
            (!out.is_empty()).then_some(Value::Object(out))
        }
        (s, d) if s == d => None,
        (s, _) => Some(s.clone()),
    }
}

fn overlay_json(server: &str, default: &str) -> Option<String> {
    let s: Value = serde_json::from_str(server).ok()?;
    let d: Value = serde_json::from_str(default).ok()?;
    match diff_value(&s, &d) {
        None => Some(String::new()),
        Some(v) => Some(serde_json::to_string_pretty(&v).ok()? + "\n"),
    }
}

/// TOML: the changed keys, keeping their comments (`toml_edit` carries them along).
fn overlay_toml(server: &str, default: &str) -> Option<String> {
    let s: toml_edit::DocumentMut = server.parse().ok()?;
    let d: toml_edit::DocumentMut = default.parse().ok()?;
    fn walk(s: &toml_edit::Table, d: Option<&toml_edit::Table>) -> toml_edit::Table {
        let mut out = toml_edit::Table::new();
        out.set_implicit(true);
        for (k, item) in s.iter() {
            let dv = d.and_then(|d| d.get(k));
            match item {
                toml_edit::Item::Table(t) => {
                    let sub = walk(t, dv.and_then(|v| v.as_table()));
                    if !sub.is_empty() {
                        let mut sub = sub;
                        sub.decor_mut().clone_from(t.decor());
                        out.insert(k, toml_edit::Item::Table(sub));
                    }
                }
                other => {
                    let same = match (other.as_value(), dv.and_then(|v| v.as_value())) {
                        (Some(a), Some(b)) => a.to_string().trim() == b.to_string().trim(),
                        _ => false,
                    };
                    if !same {
                        out.insert(k, other.clone());
                        if let (Some(mut key), Some(orig)) = (out.key_mut(k), s.key(k)) {
                            key.leaf_decor_mut().clone_from(orig.leaf_decor());
                        }
                    }
                }
            }
        }
        out
    }
    let table = walk(s.as_table(), Some(d.as_table()));
    let doc = toml_edit::DocumentMut::from(table);
    Some(doc.to_string())
}

/// YAML: the lines on the way to each changed value (and a changed value's own
/// block), with the comments right above them. Checked by the caller.
fn overlay_yaml(server: &str, default: &str) -> Option<String> {
    let s: Value = serde_norway::from_str(server).ok()?;
    let d: Value = if default.trim().is_empty() {
        Value::Object(Default::default())
    } else {
        serde_norway::from_str(default).ok()?
    };
    let Some(changed) = diff_value(&s, &d) else {
        return Some(String::new());
    };
    // The changed paths.
    let mut paths: Vec<Vec<String>> = Vec::new();
    fn collect(v: &Value, path: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
        match v {
            Value::Object(m) if !m.is_empty() => {
                for (k, v) in m {
                    path.push(k.clone());
                    collect(v, path, out);
                    path.pop();
                }
            }
            _ => out.push(path.clone()),
        }
    }
    collect(&changed, &mut Vec::new(), &mut paths);

    let lines: Vec<&str> = server.lines().collect();
    let mut keep = vec![false; lines.len()];
    // Each line's key path, by indentation.
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut line_path: Vec<Option<Vec<String>>> = vec![None; lines.len()];
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim_start();
        if t.is_empty() || t.starts_with('#') || t.starts_with('-') {
            continue;
        }
        let indent = line.len() - t.len();
        let Some(colon) = t.find(':') else { continue };
        let key = t[..colon].trim().trim_matches(['"', '\'']).to_string();
        while stack.last().is_some_and(|(ind, _)| *ind >= indent) {
            stack.pop();
        }
        stack.push((indent, key));
        line_path[i] = Some(stack.iter().map(|(_, k)| k.clone()).collect());
    }
    for (i, p) in line_path.iter().enumerate() {
        let Some(p) = p else { continue };
        let on_the_way = paths.iter().any(|c| c.starts_with(p));
        if !on_the_way {
            continue;
        }
        keep[i] = true;
        // A changed value: its own block (lists, nested values) too.
        if paths.iter().any(|c| c == p) {
            let indent = lines[i].len() - lines[i].trim_start().len();
            for j in i + 1..lines.len() {
                let t = lines[j].trim_start();
                if t.is_empty() {
                    continue;
                }
                let ind = lines[j].len() - t.len();
                if ind <= indent && !t.starts_with('-') {
                    break;
                }
                if ind < indent {
                    break;
                }
                keep[j] = true;
            }
        }
        // The comments right above it.
        let mut j = i;
        while j > 0 && lines[j - 1].trim_start().starts_with('#') {
            j -= 1;
            keep[j] = true;
        }
    }
    let out: Vec<&str> = lines
        .iter()
        .zip(&keep)
        .filter(|(_, k)| **k)
        .map(|(l, _)| *l)
        .collect();
    Some(out.join("\n") + "\n")
}

#[cfg(test)]
mod overlay_tests {
    use super::*;

    #[test]
    fn properties_keep_changed_lines_and_their_comments() {
        let default = "motd=A Minecraft Server\nview-distance=10\nmax-players=20\n";
        let server = "# Raptr\nmotd=A Minecraft Server\n# MostWanted: shorter\nview-distance=8\nmax-players=20\nwhite-list=true\n";
        assert_eq!(
            overlay(Format::Properties, server, default).unwrap(),
            "# MostWanted: shorter\nview-distance=8\nwhite-list=true\n"
        );
        assert_eq!(overlay(Format::Properties, default, default).unwrap(), "");
        // Ports and install ids aren't the blueprint's.
        assert_eq!(
            overlay(
                Format::Properties,
                "server-port=25611\nmotd=x\n",
                "server-port=25565\nmotd=x\n"
            )
            .unwrap(),
            ""
        );
        assert_eq!(
            overlay(
                Format::Yaml,
                "enabled: true\nserverUuid: abc\n",
                "enabled: true\nserverUuid: def\n"
            )
            .unwrap(),
            ""
        );
    }

    #[test]
    fn yaml_keeps_the_way_to_each_change_with_comments() {
        let default = "world-settings:\n  default:\n    view-distance: 10\n    mob-spawn-range: 8\nsettings:\n  debug: false\n";
        let server = "# spigot\nworld-settings:\n  default:\n    # MostWanted: shorter\n    view-distance: 6\n    mob-spawn-range: 8\nsettings:\n  debug: false\n  bungeecord: true\n";
        let o = overlay(Format::Yaml, server, default).unwrap();
        assert_eq!(
            o,
            "# spigot\nworld-settings:\n  default:\n    # MostWanted: shorter\n    view-distance: 6\nsettings:\n  bungeecord: true\n"
        );
    }

    #[test]
    fn yaml_lists_come_whole() {
        let default = "worlds:\n- world\nx: 1\n";
        let server = "worlds:\n- world\n- lobby\nx: 1\n";
        let o = overlay(Format::Yaml, server, default).unwrap();
        assert_eq!(o, "worlds:\n- world\n- lobby\n");
    }

    #[test]
    fn cfg_overlays() {
        let default = "hostname \"Counter-Strike 2\"\nsv_cheats 0\nmp_maxrounds 24\n";
        let server =
            "// ours\nhostname \"My CS2\"\nsv_cheats 0\nmp_maxrounds 30\nsv_password \"\"\n";
        assert_eq!(
            overlay(Format::Cfg, server, default).unwrap(),
            "// ours\nhostname \"My CS2\"\nmp_maxrounds 30\nsv_password \"\"\n"
        );
    }

    #[test]
    fn toml_and_json() {
        let default = "bind = \"0.0.0.0:25577\"\n[servers]\nlobby = \"127.0.0.1:30066\"\n";
        let server = "# Velocity\nbind = \"0.0.0.0:25565\" # ours\n[servers]\nlobby = \"127.0.0.1:30066\"\nsurvival = \"127.0.0.1:25566\"\n";
        let o = overlay(Format::Toml, server, default).unwrap();
        assert!(o.contains("bind = \"0.0.0.0:25565\""), "{o}");
        assert!(o.contains("survival") && !o.contains("lobby"), "{o}");
        let o = overlay(
            Format::Json,
            "{\"a\":1,\"b\":{\"c\":2,\"d\":3}}",
            "{\"a\":1,\"b\":{\"c\":2,\"d\":4}}",
        )
        .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&o).unwrap(),
            serde_json::json!({"b": {"d": 3}})
        );
    }
}

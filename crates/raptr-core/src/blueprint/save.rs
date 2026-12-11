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
];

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
];

/// The biggest config file kept.
const MAX_SIZE: u64 = 1024 * 1024;

/// The server's config files worth keeping in a blueprint, relative to its folder:
/// text configs at the top, in `config/`, and in each plugin's (or mod's) folder,
/// without worlds, logs, caches, player lists, plugin data and big files.
pub fn pick_files(folder: &Path, plugin_dir: &str) -> Vec<String> {
    let mut out = Vec::new();
    let walker = walkdir::WalkDir::new(folder)
        .follow_links(false)
        .max_depth(4)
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
        let wanted = depth == 0
            || top == "config"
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
                if pass.contains("${") {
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
            pick_files(r, "plugins"),
            [
                "config/paper-global.yml",
                "plugins/LuckPerms/config.yml",
                "server.properties",
                "spigot.yml"
            ]
        );
    }
}

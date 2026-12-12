//! Minecraft players: the whitelist (Bedrock's allowlist), operators and bans as the
//! server keeps them in JSON files, the console commands that change them while it
//! runs, reading the server's replies, and looking up a player's UUID.

use std::path::Path;

use chrono::{DateTime, Local};
use md5::Digest as _;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Value, json};

use crate::catalog::recipe::Recipe;
use crate::server::tools::{MINECRAFT_BEDROCK, MINECRAFT_JAVA};
use crate::{Error, Result};

/// Where names are looked up when the server checks accounts (`online-mode=true`).
pub const MOJANG_PROFILE_URL: &str = "https://api.mojang.com/users/profiles/minecraft/";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Edition {
    Java,
    Bedrock,
}

impl Edition {
    /// Java servers (not proxies, which have no players or worlds of their own) and
    /// Bedrock servers.
    pub fn of(recipe: &Recipe) -> Option<Edition> {
        if recipe.game == MINECRAFT_JAVA && recipe.eula.is_some() {
            Some(Edition::Java)
        } else if recipe.game == MINECRAFT_BEDROCK {
            Some(Edition::Bedrock)
        } else {
            None
        }
    }

    pub fn whitelist_file(self) -> &'static str {
        match self {
            Edition::Java => "whitelist.json",
            Edition::Bedrock => "allowlist.json",
        }
    }

    /// The `server.properties` key that turns the whitelist on.
    pub fn whitelist_key(self) -> &'static str {
        match self {
            Edition::Java => "white-list",
            Edition::Bedrock => "allow-list",
        }
    }

    /// What the game calls it.
    pub fn whitelist_word(self) -> &'static str {
        match self {
            Edition::Java => "whitelist",
            Edition::Bedrock => "allowlist",
        }
    }
}

pub const OPS_FILE: &str = "ops.json";
pub const BANS_FILE: &str = "banned-players.json";

/// One entry in the whitelist, ops or bans.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Player {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uuid: Option<String>,
    /// Bans: why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Ops: the permission level (1–4).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u64>,
}

/// Who's on and who's on each list, as `players_list` returns it.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct PlayerLists {
    pub edition: Edition,
    pub running: bool,
    /// Who's on now (empty when stopped). May be partial when the server only shares
    /// a sample; `online_count` is the real count.
    pub online: Vec<String>,
    pub online_count: u32,
    pub max: u32,
    pub whitelist_on: bool,
    pub whitelist: Vec<Player>,
    /// Java only.
    pub ops: Vec<Player>,
    /// Java only.
    pub banned: Vec<Player>,
}

/// The entries of a whitelist, ops or bans file. Missing or broken files read as empty.
pub fn read_list(text: &str) -> Vec<Player> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let name = item.get("name")?.as_str()?.to_string();
            let text = |key: &str| {
                item.get(key)
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            };
            Some(Player {
                name,
                uuid: text("uuid"),
                reason: text("reason"),
                level: item.get("level").and_then(Value::as_u64),
            })
        })
        .collect()
}

/// Whether the list in `text` has `name` (names are matched ignoring case).
pub fn has(text: &str, name: &str) -> bool {
    read_list(text)
        .iter()
        .any(|p| p.name.eq_ignore_ascii_case(name))
}

fn entries(text: &str) -> Result<Vec<Value>> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Array(items)) => Ok(items),
        _ => Err(Error::InvalidState(
            "The server's player file isn't valid JSON, so Raptr left it alone. Fix or delete it in Files."
                .into(),
        )),
    }
}

fn to_text(items: &[Value]) -> String {
    let mut text = serde_json::to_string_pretty(items).unwrap_or_else(|_| "[]".into());
    text.push('\n');
    text
}

/// The list with `entry` added (replacing an entry with the same name). Other entries,
/// and fields Raptr doesn't know, are kept as they were.
pub fn with_entry(text: &str, entry: Value) -> Result<String> {
    let name = entry["name"].as_str().unwrap_or_default().to_string();
    let mut items = entries(text)?;
    items.retain(|item| {
        !item
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|n| n.eq_ignore_ascii_case(&name))
    });
    items.push(entry);
    Ok(to_text(&items))
}

/// The list without `name`, and whether it was there.
pub fn without(text: &str, name: &str) -> Result<(String, bool)> {
    let mut items = entries(text)?;
    let before = items.len();
    items.retain(|item| {
        !item
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|n| n.eq_ignore_ascii_case(name))
    });
    Ok((to_text(&items), items.len() != before))
}

pub fn whitelist_entry(edition: Edition, name: &str, uuid: Option<&str>) -> Value {
    match edition {
        Edition::Java => json!({ "uuid": uuid.unwrap_or_default(), "name": name }),
        Edition::Bedrock => json!({ "ignoresPlayerLimit": false, "name": name }),
    }
}

pub fn op_entry(name: &str, uuid: &str, level: u64) -> Value {
    json!({ "uuid": uuid, "name": name, "level": level, "bypassesPlayerLimit": false })
}

pub fn ban_entry(name: &str, uuid: &str, reason: Option<&str>, now: DateTime<Local>) -> Value {
    json!({
        "uuid": uuid,
        "name": name,
        "created": now.format("%Y-%m-%d %H:%M:%S %z").to_string(),
        "source": "Raptr",
        "expires": "forever",
        "reason": reason.unwrap_or("Banned by an operator."),
    })
}

/// A player name someone typed, checked so it can go into a console command safely.
pub fn check_name(edition: Edition, name: &str) -> Result<String> {
    let name = name.trim();
    let ok = match edition {
        // Mojang account names.
        Edition::Java => {
            (1..=16).contains(&name.len())
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        }
        // Gamertags can have spaces; quotes and line breaks would break the command.
        Edition::Bedrock => {
            (1..=32).contains(&name.chars().count())
                && !name
                    .chars()
                    .any(|c| c.is_control() || c == '"' || c == '\\')
        }
    };
    if ok {
        Ok(name.to_string())
    } else if name.is_empty() {
        Err(Error::InvalidState("Type a player's name.".into()))
    } else {
        Err(Error::InvalidState(format!(
            "{name:?} isn't a valid player name{}.",
            match edition {
                Edition::Java => " (letters, numbers and _, up to 16)",
                Edition::Bedrock => "",
            }
        )))
    }
}

/// A ban or kick reason on one line, or `None` when blank.
pub fn clean_reason(reason: Option<&str>) -> Option<String> {
    let reason: String = reason?
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(200)
        .collect();
    let reason = reason.trim();
    (!reason.is_empty()).then(|| reason.to_string())
}

/// The UUID an offline-mode (`online-mode=false`) server gives a name: version 3 of
/// MD5("OfflinePlayer:<name>").
pub fn offline_uuid(name: &str) -> String {
    let mut bytes: [u8; 16] = md5::Md5::digest(format!("OfflinePlayer:{name}")).into();
    bytes[6] = (bytes[6] & 0x0f) | 0x30;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    hyphenate(&hex::encode(bytes))
}

/// `069a79f444e94726a5befca90e38aaf5` → `069a79f4-44e9-4726-a5be-fca90e38aaf5`.
pub fn hyphenate(hex: &str) -> String {
    if hex.len() != 32 {
        return hex.to_string();
    }
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// Looks up a Mojang account: its name as spelled and its UUID. Answers are kept in
/// `cache` (a JSON file), so a name is asked about once. `Ok(None)` when there's no
/// such account.
pub async fn lookup(
    http: &reqwest::Client,
    base_url: &str,
    cache: &Path,
    name: &str,
) -> Result<Option<(String, String)>> {
    let key = name.to_lowercase();
    let mut known: serde_json::Map<String, Value> = std::fs::read_to_string(cache)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    if let Some(hit) = known.get(&key)
        && let (Some(name), Some(uuid)) = (hit["name"].as_str(), hit["uuid"].as_str())
    {
        return Ok(Some((name.to_string(), uuid.to_string())));
    }
    let response = http
        .get(format!("{base_url}{name}"))
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await?;
    if matches!(response.status().as_u16(), 204 | 404) {
        return Ok(None);
    }
    let profile: Value = response.error_for_status()?.json().await?;
    let (Some(found), Some(id)) = (profile["name"].as_str(), profile["id"].as_str()) else {
        return Ok(None);
    };
    let uuid = hyphenate(id);
    known.insert(key, json!({ "name": found, "uuid": uuid }));
    if let Some(parent) = cache.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = crate::storage::store::write_atomic(
        cache,
        serde_json::to_string(&known).unwrap_or_default().as_bytes(),
    );
    Ok(Some((found.to_string(), uuid)))
}

// Commands -----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Kick,
    Ban,
    Unban,
    Op,
    Deop,
    WhitelistAdd,
    WhitelistRemove,
    WhitelistOn,
    WhitelistOff,
}

impl Action {
    pub const ALL: [Action; 9] = [
        Action::Kick,
        Action::Ban,
        Action::Unban,
        Action::Op,
        Action::Deop,
        Action::WhitelistAdd,
        Action::WhitelistRemove,
        Action::WhitelistOn,
        Action::WhitelistOff,
    ];

    /// `kick`, `whitelist_add`, …; also takes `pardon`, `allowlist add`, `whitelist-on`.
    pub fn parse(word: &str) -> Option<Action> {
        let word = word
            .trim()
            .to_lowercase()
            .replace([' ', '-'], "_")
            .replace("allowlist", "whitelist");
        match word.as_str() {
            "pardon" => Some(Action::Unban),
            _ => Action::ALL.into_iter().find(|a| a.word() == word),
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Action::Kick => "kick",
            Action::Ban => "ban",
            Action::Unban => "unban",
            Action::Op => "op",
            Action::Deop => "deop",
            Action::WhitelistAdd => "whitelist_add",
            Action::WhitelistRemove => "whitelist_remove",
            Action::WhitelistOn => "whitelist_on",
            Action::WhitelistOff => "whitelist_off",
        }
    }

    /// Turning the whitelist on or off takes no player.
    pub fn needs_player(self) -> bool {
        !matches!(self, Action::WhitelistOn | Action::WhitelistOff)
    }

    /// The console command for it. Bedrock has no bans, and its operators need Xbox
    /// ids Raptr doesn't have, so only the allowlist and kicking work there.
    pub fn command(self, edition: Edition, name: &str, reason: Option<&str>) -> Result<String> {
        let with_reason = |cmd: &str| match reason {
            Some(r) => format!("{cmd} {name} {r}"),
            None => format!("{cmd} {name}"),
        };
        Ok(match (edition, self) {
            (Edition::Java, Action::Kick) => with_reason("kick"),
            (Edition::Java, Action::Ban) => with_reason("ban"),
            (Edition::Java, Action::Unban) => format!("pardon {name}"),
            (Edition::Java, Action::Op) => format!("op {name}"),
            (Edition::Java, Action::Deop) => format!("deop {name}"),
            (Edition::Java, Action::WhitelistAdd) => format!("whitelist add {name}"),
            (Edition::Java, Action::WhitelistRemove) => format!("whitelist remove {name}"),
            (Edition::Java, Action::WhitelistOn) => "whitelist on".into(),
            (Edition::Java, Action::WhitelistOff) => "whitelist off".into(),
            (Edition::Bedrock, Action::Kick) => match reason {
                Some(r) => format!("kick \"{name}\" {r}"),
                None => format!("kick \"{name}\""),
            },
            (Edition::Bedrock, Action::WhitelistAdd) => format!("allowlist add \"{name}\""),
            (Edition::Bedrock, Action::WhitelistRemove) => format!("allowlist remove \"{name}\""),
            (Edition::Bedrock, Action::WhitelistOn) => "allowlist on".into(),
            (Edition::Bedrock, Action::WhitelistOff) => "allowlist off".into(),
            (Edition::Bedrock, _) => {
                return Err(Error::InvalidState(
                    "Bedrock servers only support the allowlist and kicking here.".into(),
                ));
            }
        })
    }

    /// What the server says when it worked (lowercase).
    fn done_text(self, edition: Edition, name: &str) -> Vec<String> {
        let n = name.to_lowercase();
        match (edition, self) {
            (_, Action::Kick) => vec![format!("kicked {n}")],
            (_, Action::Ban) => vec![format!("banned {n}")],
            (_, Action::Unban) => vec![format!("unbanned {n}")],
            (_, Action::Op) => vec![format!("made {n} a server operator")],
            (_, Action::Deop) => vec![format!("made {n} no longer a server operator")],
            (Edition::Java, Action::WhitelistAdd) => vec![format!("added {n} to the whitelist")],
            (Edition::Java, Action::WhitelistRemove) => {
                vec![format!("removed {n} from the whitelist")]
            }
            (Edition::Bedrock, Action::WhitelistAdd) => vec!["player added to allowlist".into()],
            (Edition::Bedrock, Action::WhitelistRemove) => {
                vec!["player removed from allowlist".into()]
            }
            (_, Action::WhitelistOn) => vec!["list is now turned on".into()],
            (_, Action::WhitelistOff) => vec!["list is now turned off".into()],
        }
    }
}

/// What came of a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Done,
    /// It was already so ("Nothing changed").
    Unchanged,
    Failed,
    /// Sent, but the server didn't say anything Raptr recognises.
    Sent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct Reply {
    pub outcome: Outcome,
    /// What the server said, or what Raptr did, in words.
    pub message: String,
}

impl Reply {
    pub fn new(outcome: Outcome, message: impl Into<String>) -> Self {
        Self {
            outcome,
            message: message.into(),
        }
    }
}

const UNCHANGED_TEXT: &[&str] = &[
    "nothing changed",
    "already",
    "is not whitelisted",
    "not in allowlist",
];

const FAILED_TEXT: &[&str] = &[
    "unknown or incomplete command",
    "unknown command",
    "incorrect argument",
    "does not exist",
    "no player was found",
    "no targets matched",
    "could not",
    "you do not have permission",
];

/// A console line without its time and thread prefix, colour codes or `§` codes:
/// `[12:00:00] [Server thread/INFO]: Made Steve…` → `Made Steve…`.
pub fn message_of(line: &str) -> String {
    let mut text = strip_ansi(line);
    let mut rest = text.trim_start();
    // `[12:00:00] [Server thread/INFO]: ` or `[12:00:00 INFO]: ` or Bedrock's
    // `[2024-01-01 12:00:00:000 INFO] `.
    let mut stripped = false;
    while let Some(after) = rest.strip_prefix('[') {
        let Some(end) = after.find(']') else { break };
        let inside = &after[..end];
        let prefix = inside.starts_with(|c: char| c.is_ascii_digit())
            || (inside.contains('/') && !inside.contains(": "));
        if !prefix {
            break;
        }
        rest = after[end + 1..].trim_start();
        stripped = true;
    }
    if stripped {
        rest = rest.strip_prefix(':').unwrap_or(rest).trim_start();
    }
    text = super::motd::strip_codes(rest);
    text.trim().to_string()
}

pub(crate) fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            // ESC [ … letter
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Reads the server's answer to `action` from the lines it printed after it, or
/// `None` while nothing recognisable has come yet.
pub fn parse_reply(
    action: Action,
    edition: Edition,
    name: &str,
    lines: &[String],
) -> Option<Reply> {
    let done = action.done_text(edition, name);
    lines.iter().find_map(|line| {
        let lower = line.to_lowercase();
        let outcome = if done.iter().any(|d| lower.contains(d.as_str())) {
            Outcome::Done
        } else if UNCHANGED_TEXT.iter().any(|t| lower.contains(t)) {
            Outcome::Unchanged
        } else if FAILED_TEXT.iter().any(|t| lower.contains(t)) {
            Outcome::Failed
        } else {
            return None;
        };
        Some(Reply::new(outcome, message_of(line)))
    })
}

/// Reads who's on from the answer to `list`, or `None` until it's all there.
/// Handles `There are 2 of a max of 20 players online: Steve, Alex`, and the older
/// and Bedrock form with the names on the next line.
pub fn parse_online(lines: &[String]) -> Option<Vec<String>> {
    let at = lines
        .iter()
        .position(|l| l.to_lowercase().contains("players online"))?;
    let header = message_of(&lines[at]);
    let split = |names: &str| -> Vec<String> {
        // Bukkit plugins group them: "default: Steve, Alex".
        let names = names.rsplit_once(": ").map_or(names, |(_, n)| n);
        names
            .split(',')
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .collect()
    };
    if let Some((_, after)) = header.split_once("online:")
        && !after.trim().is_empty()
    {
        return Some(split(after));
    }
    let count: u32 = header
        .split(|c: char| !c.is_ascii_digit())
        .find(|s| !s.is_empty())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if count == 0 {
        return Some(Vec::new());
    }
    lines.get(at + 1).map(|next| split(&message_of(next)))
}

// Joins and leaves ----------------------------------------------------------------------------

/// A player came or went, read from the server's console.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Presence {
    Joined(String),
    Left(String),
}

/// Reads a join or leave from a console line: Java's `[12:00:00] [Server thread/INFO]:
/// Steve joined the game` (and Paper's, Forge's), Bedrock's `[… INFO] Player connected:
/// Steve, xuid: …`. Only the server's own lines count: chat that says "joined the game"
/// has the speaker's `<name>` first, so it doesn't match.
pub fn presence(edition: Edition, line: &str) -> Option<Presence> {
    use std::sync::LazyLock;
    // Colours some consoles add.
    static ANSI: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").unwrap());
    // One or more [..] groups, then ":", then a name and nothing else.
    static JAVA: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"^(?:\[[^\]]*\]\s*)+:\s*([.*]?[A-Za-z0-9_]{1,16})(?: \(formerly known as [A-Za-z0-9_]{1,16}\))? (joined|left) the game$",
        )
        .unwrap()
    });
    static BEDROCK: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"^(?:\[[^\]]*\]\s*)+Player (connected|disconnected): ([^,]{1,32}), xuid:",
        )
        .unwrap()
    });
    if !line.contains(" the game") && !line.contains("Player ") {
        return None; // most lines: skip the regexes
    }
    let line = ANSI.replace_all(line, "");
    let line = line.trim_end();
    let (joined, name) = match edition {
        Edition::Java => {
            let caps = JAVA.captures(line)?;
            (&caps[2] == "joined", caps[1].to_string())
        }
        Edition::Bedrock => {
            let caps = BEDROCK.captures(line)?;
            (&caps[1] == "connected", caps[2].trim().to_string())
        }
    };
    if name.is_empty() {
        return None;
    }
    Some(if joined {
        Presence::Joined(name)
    } else {
        Presence::Left(name)
    })
}

#[cfg(test)]
mod tests;

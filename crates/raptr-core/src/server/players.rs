//! Players on a Minecraft server: who's on, the whitelist, ops and bans, and changing
//! them. While the server runs, Raptr types the game's own commands and reads the
//! reply; while it's stopped, it edits the JSON files the server reads at start.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use chrono::Local;
use tokio::sync::broadcast::error::RecvError;

use crate::minecraft::players::{
    self as mc, Action, BANS_FILE, Edition, OPS_FILE, Outcome, PlayerLists, Reply,
};
use crate::minecraft::worlds::property;
use crate::runtime::supervisor::ProcessHandle;
use crate::storage::activity::Kind;
use crate::storage::files::{read_inside, write_inside};
use crate::{Error, Result, ServerState};

use super::{Core, Inner, lock};

/// How long to wait for the server's answer to a command.
const REPLY_WAIT: Duration = Duration::from_secs(5);
/// Player heads are fetched again after this long (skins change).
const HEAD_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);

/// Whether commands can be typed now, or files edited.
pub(super) enum Live {
    Running(ProcessHandle),
    Stopped,
}

impl Inner {
    /// The server's Minecraft edition, or an error for other games.
    pub(super) fn edition(&self, id: &str) -> Result<Edition> {
        let config = self.config(id)?;
        self.recipe(&config.recipe)
            .as_ref()
            .and_then(Edition::of)
            .ok_or_else(|| {
                Error::InvalidState("Players and worlds are for Minecraft servers.".into())
            })
    }

    pub(super) fn live(&self, id: &str) -> Result<Live> {
        let state = self.state(id)?;
        if state == ServerState::Running
            && let Some(process) = self.process(id)
        {
            return Ok(Live::Running(process));
        }
        if state.can_kill() || state == ServerState::Installing {
            return Err(Error::InvalidState(
                "Wait until the server has finished starting or stopping.".into(),
            ));
        }
        Ok(Live::Stopped)
    }

    /// A text file in the server's folder; empty when it isn't there.
    pub(super) fn server_text(&self, id: &str, name: &str) -> Result<String> {
        let root = self.paths.server(id);
        Ok(read_inside(&root, &root.join(name))?.unwrap_or_default())
    }

    fn write_server_text(&self, id: &str, name: &str, text: &str) -> Result<()> {
        let root = self.paths.server(id);
        write_inside(&root, &root.join(name), text.as_bytes())
    }
}

/// Types `command` and collects what the server prints until `done` says the answer
/// is in, or `wait` passes.
pub(super) async fn run_and_read(
    inner: &Arc<Inner>,
    id: &str,
    process: &ProcessHandle,
    command: &str,
    done: impl Fn(&[String]) -> bool,
    wait: Duration,
) -> Result<Vec<String>> {
    // Listen before typing, so a quick answer isn't missed.
    let mut rx = process.lines.subscribe();
    inner.send_command(id, command)?;
    let mut lines = Vec::new();
    let _ = tokio::time::timeout(wait, async {
        loop {
            match rx.recv().await {
                Ok(line) => {
                    lines.push(line);
                    if done(&lines) {
                        return;
                    }
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            }
        }
    })
    .await;
    Ok(lines)
}

impl Core {
    /// Java or Bedrock for Minecraft servers (not proxies); `None` for everything else.
    pub fn minecraft_edition(&self, id: &str) -> Option<Edition> {
        self.inner.edition(id).ok()
    }

    /// Who's on, and the whitelist, operators and bans.
    pub fn players(&self, id: &str) -> impl Future<Output = Result<PlayerLists>> + 'static {
        let inner = self.inner.clone();
        let id = id.to_string();
        self.spawn(async move { players(&inner, &id).await })
    }

    /// Kicks, bans, ops… a player, or turns the whitelist on or off (`name` is ignored
    /// then). Uses the console while the server runs, its files while it's stopped.
    pub fn player_action(
        &self,
        id: &str,
        action: Action,
        name: &str,
        reason: Option<&str>,
    ) -> impl Future<Output = Result<Reply>> + 'static {
        let inner = self.inner.clone();
        let (id, name) = (id.to_string(), name.to_string());
        let reason = mc::clean_reason(reason);
        self.spawn(async move {
            let reply = player_action(&inner, &id, action, &name, reason.as_deref()).await?;
            if reply.outcome == Outcome::Done {
                let mut event =
                    crate::storage::activity::Event::new(Kind::Players, reply.message.clone())
                        .event(action.word());
                if !matches!(action, Action::WhitelistOn | Action::WhitelistOff) {
                    event = event.subject(name.as_str());
                }
                if let Some(reason) = &reason {
                    event = event.detail(format!("Reason: {reason}"));
                }
                inner.log(&id, event);
            }
            Ok(reply)
        })
    }

    /// A player's face (32×32 PNG), downloaded once a week and kept in `<data>/cache/heads`.
    pub fn player_head(&self, name: &str) -> impl Future<Output = Result<PathBuf>> + 'static {
        let (http, cache, name) = (
            self.inner.http.clone(),
            self.inner.paths.root().join("cache").join("heads"),
            name.to_string(),
        );
        self.spawn(async move {
            let name = mc::check_name(Edition::Java, &name)?;
            let path = cache.join(format!("{}.png", name.to_lowercase()));
            let fresh = std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age < HEAD_MAX_AGE);
            if !fresh {
                let url = format!("https://mc-heads.net/avatar/{name}/32");
                crate::runtime::download::download(&http, &url, None, &path, |_| {}).await?;
            }
            Ok(path)
        })
    }
}

async fn players(inner: &Arc<Inner>, id: &str) -> Result<PlayerLists> {
    let edition = inner.edition(id)?;
    let properties = inner.server_text(id, "server.properties")?;
    let whitelist_on = property(&properties, edition.whitelist_key())
        .or_else(|| property(&properties, "white-list"))
        .is_some_and(|v| v == "true");
    let info = lock(&inner.servers).get(id).map(super::Entry::info);
    let running = info
        .as_ref()
        .is_some_and(|i| i.state == ServerState::Running);
    let pinged = info.and_then(|i| i.players).filter(|_| running);
    let mut online = pinged.as_ref().map(|p| p.names.clone()).unwrap_or_default();
    let mut online_count = pinged.as_ref().map_or(0, |p| p.online);
    let max = pinged.as_ref().map(|p| p.max).unwrap_or_else(|| {
        property(&properties, "max-players")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    });
    // The ping only shares a sample (Bedrock none): ask the console for everyone.
    let partial = edition == Edition::Bedrock || online_count as usize > online.len();
    if running
        && partial
        && let Ok(Live::Running(process)) = inner.live(id)
    {
        let lines = run_and_read(
            inner,
            id,
            &process,
            "list",
            |l| mc::parse_online(l).is_some(),
            Duration::from_secs(3),
        )
        .await?;
        if let Some(names) = mc::parse_online(&lines) {
            online_count = online_count.max(names.len() as u32);
            online = names;
        }
    }
    let java = edition == Edition::Java;
    let list = |file: &str| -> Result<Vec<mc::Player>> {
        Ok(mc::read_list(&inner.server_text(id, file)?))
    };
    Ok(PlayerLists {
        edition,
        running,
        online,
        online_count,
        max,
        whitelist_on,
        whitelist: list(edition.whitelist_file())?,
        ops: if java { list(OPS_FILE)? } else { Vec::new() },
        banned: if java { list(BANS_FILE)? } else { Vec::new() },
    })
}

async fn player_action(
    inner: &Arc<Inner>,
    id: &str,
    action: Action,
    name: &str,
    reason: Option<&str>,
) -> Result<Reply> {
    let edition = inner.edition(id)?;
    let name = if action.needs_player() {
        mc::check_name(edition, name)?
    } else {
        String::new()
    };
    // Checked up front, so Bedrock says it can't before anything happens.
    let command = action.command(edition, &name, reason)?;
    match inner.live(id)? {
        Live::Running(process) => {
            let lines = run_and_read(
                inner,
                id,
                &process,
                &command,
                |l| mc::parse_reply(action, edition, &name, l).is_some(),
                REPLY_WAIT,
            )
            .await?;
            Ok(
                mc::parse_reply(action, edition, &name, &lines).unwrap_or_else(|| {
                    Reply::new(
                        Outcome::Sent,
                        format!("Sent \"{command}\". The server didn't say whether it worked."),
                    )
                }),
            )
        }
        Live::Stopped => edit_files(inner, id, edition, action, &name, reason).await,
    }
}

/// The stopped server's version of each action: the same change, made in its files.
async fn edit_files(
    inner: &Arc<Inner>,
    id: &str,
    edition: Edition,
    action: Action,
    name: &str,
    reason: Option<&str>,
) -> Result<Reply> {
    let word = edition.whitelist_word();
    let (file, adding) = match action {
        Action::Kick => {
            return Err(Error::InvalidState(
                "The server isn't running, so nobody's on to kick.".into(),
            ));
        }
        Action::WhitelistOn | Action::WhitelistOff => {
            let on = action == Action::WhitelistOn;
            let root = inner.paths.server(id);
            crate::minecraft::properties::set(
                &root,
                &root.join("server.properties"),
                &[(edition.whitelist_key(), on.to_string())],
            )?;
            return Ok(Reply::new(
                Outcome::Done,
                if on {
                    format!("Turned the {word} on: only players on it can join.")
                } else {
                    format!("Turned the {word} off: anyone can join.")
                },
            ));
        }
        Action::WhitelistAdd => (edition.whitelist_file(), true),
        Action::WhitelistRemove => (edition.whitelist_file(), false),
        Action::Op => (OPS_FILE, true),
        Action::Deop => (OPS_FILE, false),
        Action::Ban => (BANS_FILE, true),
        Action::Unban => (BANS_FILE, false),
    };
    let what = match action {
        Action::WhitelistAdd | Action::WhitelistRemove => format!("on the {word}"),
        Action::Op | Action::Deop => "an operator".to_string(),
        _ => "banned".to_string(),
    };

    // The Mojang lookup first (it can take seconds), outside the lock.
    let mut resolved = None;
    if adding {
        if mc::has(&inner.server_text(id, file)?, name) {
            return Ok(Reply::new(
                Outcome::Unchanged,
                format!("{name} is already {what}."),
            ));
        }
        resolved = Some(match edition {
            Edition::Java => resolve(inner, id, name).await?,
            Edition::Bedrock => (name.to_string(), String::new()),
        });
    }

    // Then read, change and write the file in one go, with no other edit in between,
    // and only while the server is still stopped (it rewrites these files itself).
    let _edit = lock(&PLAYER_EDITS);
    if !matches!(inner.live(id)?, Live::Stopped) {
        return Err(Error::InvalidState(
            "The server started meanwhile. Try again: Raptr types the command now.".into(),
        ));
    }
    let text = inner.server_text(id, file)?;

    let Some((name, uuid)) = resolved else {
        let (new, was_there) = mc::without(&text, name)?;
        if !was_there {
            return Ok(Reply::new(
                Outcome::Unchanged,
                format!("{name} isn't {what}."),
            ));
        }
        inner.write_server_text(id, file, &new)?;
        let message = match action {
            Action::WhitelistRemove => format!("Removed {name} from the {word}."),
            Action::Deop => format!("{name} is no longer an operator."),
            _ => format!("Unbanned {name}."),
        };
        return Ok(Reply::new(Outcome::Done, message));
    };

    if mc::has(&text, &name) {
        return Ok(Reply::new(
            Outcome::Unchanged,
            format!("{name} is already {what}."),
        ));
    }
    let (entry, message) = match action {
        Action::WhitelistAdd => (
            mc::whitelist_entry(edition, &name, Some(&uuid)),
            format!("Added {name} to the {word}."),
        ),
        Action::Op => {
            let properties = inner.server_text(id, "server.properties")?;
            let level = property(&properties, "op-permission-level")
                .and_then(|v| v.parse().ok())
                .filter(|l| (1..=4).contains(l))
                .unwrap_or(4);
            (
                mc::op_entry(&name, &uuid, level),
                format!("Made {name} an operator."),
            )
        }
        _ => (
            mc::ban_entry(&name, &uuid, reason, Local::now()),
            format!("Banned {name}."),
        ),
    };
    inner.write_server_text(id, file, &mc::with_entry(&text, entry)?)?;
    Ok(Reply::new(Outcome::Done, message))
}

/// A new server's first players, put on its whitelist while it installs (the server
/// isn't running, and nothing else writes these files yet). A name that can't be added
/// is said in the console and skipped: the install goes on.
pub(super) async fn add_first_players(inner: &Arc<Inner>, id: &str, players: &super::FirstPlayers) {
    let Ok(edition) = inner.edition(id) else {
        return;
    };
    let word = edition.whitelist_word();
    let mut done: Vec<String> = Vec::new();
    let everyone = players
        .operators
        .iter()
        .map(|n| (n, true))
        .chain(players.allow.iter().map(|n| (n, false)));
    for (name, operator) in everyone {
        if done.iter().any(|d| d.eq_ignore_ascii_case(name.trim())) {
            continue;
        }
        done.push(name.trim().to_string());
        let said = match add_first_player(inner, id, edition, name, operator).await {
            Ok(name) if operator && edition == Edition::Java => {
                format!("Added {name} to the {word}, as an operator.")
            }
            Ok(name) => format!("Added {name} to the {word}."),
            Err(e) => format!(
                "Couldn't add {} to the {word}: {e} Add them in the Players tab.",
                name.trim()
            ),
        };
        inner.say(id, said);
    }
}

async fn add_first_player(
    inner: &Arc<Inner>,
    id: &str,
    edition: Edition,
    name: &str,
    operator: bool,
) -> Result<String> {
    let name = mc::check_name(edition, name)?;
    let (name, uuid) = match edition {
        Edition::Java => resolve(inner, id, &name).await?,
        Edition::Bedrock => (name, String::new()),
    };
    let _edit = lock(&PLAYER_EDITS);
    let file = edition.whitelist_file();
    let text = inner.server_text(id, file)?;
    if !mc::has(&text, &name) {
        let entry = mc::whitelist_entry(edition, &name, Some(&uuid));
        inner.write_server_text(id, file, &mc::with_entry(&text, entry)?)?;
    }
    if operator && edition == Edition::Java {
        let ops = inner.server_text(id, OPS_FILE)?;
        if !mc::has(&ops, &name) {
            let properties = inner.server_text(id, "server.properties")?;
            let level = property(&properties, "op-permission-level")
                .and_then(|v| v.parse().ok())
                .filter(|l| (1..=4).contains(l))
                .unwrap_or(4);
            let entry = mc::op_entry(&name, &uuid, level);
            inner.write_server_text(id, OPS_FILE, &mc::with_entry(&ops, entry)?)?;
        }
    }
    Ok(name)
}

/// Held while a stopped server's player list is read, changed and written, so two
/// edits can't both start from the same file and lose one. Only held for that moment
/// (never across the Mojang lookup), so one lock for every server is enough.
static PLAYER_EDITS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A Java player's name as spelled and UUID: from Mojang when the server checks
/// accounts (itself, or through a proxy that forwards them), else the offline-mode UUID
/// the server would give them.
async fn resolve(inner: &Arc<Inner>, id: &str, name: &str) -> Result<(String, String)> {
    let properties = inner.server_text(id, "server.properties")?;
    let read = |file: &str| inner.server_text(id, file).unwrap_or_default();
    if property(&properties, "online-mode").is_some_and(|v| v == "false")
        && !behind_proxy(
            &read("config/paper-global.yml"),
            &read("paper.yml"),
            &read("spigot.yml"),
        )
    {
        return Ok((name.to_string(), mc::offline_uuid(name)));
    }
    let cache: &Path = &inner.paths.root().join("cache").join("players.json");
    match mc::lookup(&inner.http, mc::MOJANG_PROFILE_URL, cache, name).await {
        Ok(Some(found)) => Ok(found),
        Ok(None) => Err(Error::InvalidState(format!(
            "There's no Minecraft account called {name}."
        ))),
        Err(e) => Err(Error::InvalidState(format!(
            "Couldn't look {name} up with Mojang ({e}). Start the server and try again: it looks names up itself."
        ))),
    }
}

/// The server has `online-mode=false` only because a proxy in front of it checks
/// accounts and forwards them (Velocity's modern forwarding, or BungeeCord's), so its
/// players have their real Mojang UUIDs. `paper_global` is `config/paper-global.yml`,
/// `paper_legacy` the old `paper.yml`, `spigot` is `spigot.yml`.
fn behind_proxy(paper_global: &str, paper_legacy: &str, spigot: &str) -> bool {
    let at = |text: &str, path: &[&str]| -> bool {
        let Ok(mut v) = serde_norway::from_str::<serde_norway::Value>(text) else {
            return false;
        };
        for key in path {
            match v.get(*key) {
                Some(next) => v = next.clone(),
                None => return false,
            }
        }
        v.as_bool() == Some(true)
    };
    at(paper_global, &["proxies", "velocity", "enabled"])
        || at(paper_legacy, &["settings", "velocity-support", "enabled"])
        || at(spigot, &["settings", "bungeecord"])
}

#[cfg(test)]
mod tests {
    use super::behind_proxy;

    #[test]
    fn a_server_behind_a_forwarding_proxy_is_known() {
        assert!(!behind_proxy("", "", ""));
        assert!(!behind_proxy("not: [yaml", "", ""));
        let velocity = "proxies:\n  velocity:\n    enabled: true\n    online-mode: true\n";
        assert!(behind_proxy(velocity, "", ""));
        assert!(!behind_proxy(
            &velocity.replace("true\n    online", "false\n    online"),
            "",
            ""
        ));
        assert!(behind_proxy("", "", "settings:\n  bungeecord: true\n"));
        assert!(!behind_proxy("", "", "settings:\n  bungeecord: false\n"));
        assert!(behind_proxy(
            "",
            "settings:\n  velocity-support:\n    enabled: true\n",
            ""
        ));
    }
}

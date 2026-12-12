//! "Share online": a public address for a server through playit.gg, with no router
//! changes.
//!
//! How it works:
//! - **Linking.** Raptr makes a claim code; the user opens `https://playit.gg/claim/<code>`
//!   and approves it with their free playit.gg account. Raptr then trades the code for
//!   an agent secret, kept in `<data>/playit/secret` (owner-only).
//! - **The agent.** The official `playitd` program (pinned version, checksum-checked,
//!   downloaded from playit's GitHub releases on first use) runs as a child process while
//!   any shared server runs, with its own secret, socket and log. It's restarted with a
//!   backoff if it crashes, and stopped with the last shared server or when Raptr quits.
//! - **Tunnels.** Raptr creates one tunnel per shared server through playit's API
//!   (Minecraft Java and Bedrock get their own tunnel types; other games get raw TCP/UDP
//!   ports) and reuses it next time, so the address stays the same. Unsharing disables it.
//!
//! Nothing here can stop a server from running: every failure ends up as a message in
//! [`ShareStatus`].

mod agent;
mod api;
mod manager;

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::catalog::recipe::{Protocol, Recipe};
use crate::{Core, Error, Event, Result, ServerConfig, ServerState};

use agent::{claim_code, save_saved, secret_path, write_secret};
use api::call;
use manager::{Shared, claim};

pub use agent::ensure_agent;
pub use manager::Playit;

const API: &str = "https://api.playit.gg";

/// The playit agent release Raptr runs. Bump on purpose, with the new checksums.
pub const AGENT_VERSION: &str = "2.1.0";

/// How long a claim link stays worth waiting for.
const CLAIM_TIMEOUT: Duration = Duration::from_secs(15 * 60);

// ---------------------------------------------------------------------------------------
// What the UI sees
// ---------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Account {
    NotLinked,
    /// Waiting for the user to approve this computer at `url`.
    Linking {
        url: String,
    },
    Linked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountStatus {
    pub account: Account,
    /// Why the last link attempt failed.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharePhase {
    /// Not shared.
    Off,
    /// Shared; it goes online when the server starts.
    Waiting,
    /// Starting playit or making the address.
    Connecting,
    Online,
    Problem,
}

impl SharePhase {
    pub fn label(self) -> &'static str {
        match self {
            SharePhase::Off => "OFF",
            SharePhase::Waiting => "WAITING",
            SharePhase::Connecting => "CONNECTING",
            SharePhase::Online => "ONLINE",
            SharePhase::Problem => "PROBLEM",
        }
    }

    pub fn tone(self) -> crate::Tone {
        match self {
            SharePhase::Online => crate::Tone::Ok,
            SharePhase::Connecting => crate::Tone::Warn,
            SharePhase::Problem => crate::Tone::Danger,
            SharePhase::Off | SharePhase::Waiting => crate::Tone::Neutral,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShareStatus {
    pub phase: SharePhase,
    /// The address players use, once playit.gg has given one.
    pub address: Option<String>,
    /// What it's waiting for, or what went wrong, in plain words.
    pub message: Option<String>,
}

impl ShareStatus {
    pub fn shared(&self) -> bool {
        self.phase != SharePhase::Off
    }
}

// ---------------------------------------------------------------------------------------
// Tunnel types
// ---------------------------------------------------------------------------------------

/// The kind of playit tunnel a server gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TunnelKind {
    MinecraftJava,
    MinecraftBedrock,
    Tcp,
    Udp,
    Both,
}

impl TunnelKind {
    /// Minecraft gets playit's Minecraft tunnels (a short `*.joinmc.link` address);
    /// everything else gets raw ports of the recipe's protocol.
    pub fn for_game(game: &str, protocol: Protocol) -> Self {
        let game = game.to_lowercase();
        if game.contains("minecraft") {
            if game.contains("bedrock") || protocol == Protocol::Udp {
                return TunnelKind::MinecraftBedrock;
            }
            // Java servers and proxies, whatever protocol an imported egg gave the port.
            return TunnelKind::MinecraftJava;
        }
        match protocol {
            Protocol::Tcp => TunnelKind::Tcp,
            Protocol::Udp => TunnelKind::Udp,
            Protocol::Both => TunnelKind::Both,
        }
    }

    /// The name saved with a server's tunnel, to notice when the kind changes.
    pub fn key(self) -> &'static str {
        match self {
            TunnelKind::MinecraftJava => "minecraft-java",
            TunnelKind::MinecraftBedrock => "minecraft-bedrock",
            TunnelKind::Tcp => "tcp",
            TunnelKind::Udp => "udp",
            TunnelKind::Both => "both",
        }
    }

    /// The `protocol` of a `/v1/tunnels/create` request.
    fn protocol_json(self, software: &str) -> Value {
        let raw = |port_type: &str| {
            json!({ "type": "raw-ports", "details": {
                "port_type": port_type, "port_count": 1, "software_description": software,
            }})
        };
        match self {
            TunnelKind::MinecraftJava => {
                json!({ "type": "tunnel-type", "details": "minecraft-java" })
            }
            TunnelKind::MinecraftBedrock => {
                json!({ "type": "tunnel-type", "details": "minecraft-bedrock" })
            }
            TunnelKind::Tcp => raw("tcp"),
            TunnelKind::Udp => raw("udp"),
            TunnelKind::Both => raw("both"),
        }
    }
}

/// What a running server needs from its tunnel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Target {
    port: u16,
    kind: TunnelKind,
    name: String,
    game: String,
}

impl Target {
    pub(crate) fn new(recipe: &Recipe, config: &ServerConfig) -> Option<Self> {
        let (port, protocol) = recipe.ports(&config.values).into_iter().next()?;
        Some(Self {
            port,
            kind: TunnelKind::for_game(&recipe.game, protocol),
            name: config.name.clone(),
            game: recipe.game.clone(),
        })
    }
}

/// playit wants short ASCII names.
fn ascii(text: &str, max: usize) -> String {
    let clean: String = text
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || " -_.".contains(c) {
                c
            } else {
                ' '
            }
        })
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    clean
        .chars()
        .take(max)
        .collect::<String>()
        .trim()
        .to_string()
}

// ---------------------------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------
// playit's API
// ---------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------
// The manager
// ---------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------
// Core's side
// ---------------------------------------------------------------------------------------

/// Called on every server state change (one line in `server::state`).
pub(crate) fn on_state(inner: &crate::server::Inner, id: &str, state: ServerState) {
    let target = (state == ServerState::Running)
        .then(|| {
            let config = inner.config(id).ok()?;
            Target::new(&inner.recipe(&config.recipe)?, &config)
        })
        .flatten();
    inner.playit.set_running(id, target);
}

/// Stops sharing the server and turns its tunnel off (but keeps it).
fn unshare(s: &Arc<Shared>, id: &str) {
    let mut st = s.st.lock().unwrap();
    st.saved.shared.remove(id);
    save_saved(&s.paths, &st.saved);
    st.live.remove(id);
    let tunnel = st.saved.tunnels.get(id).map(|t| t.id.clone());
    let secret = st.secret.clone();
    drop(st);
    s.wake.notify_one();
    if let (Some(tunnel), Some(secret)) = (tunnel, secret) {
        let task = s.clone();
        s.rt.spawn(async move {
            let body = json!({ "tunnel_id": tunnel, "enabled": false });
            if let Err(e) = call(&task.http, Some(&secret), "/tunnels/enable", body).await {
                tracing::warn!("playit: couldn't turn the tunnel off: {}", e.words());
            }
        });
    }
}

/// A deleted server: stop sharing it and forget its tunnel, so a new server that gets
/// the same id isn't shared, and gets a tunnel (and address) of its own.
pub(crate) fn forget(inner: &crate::server::Inner, id: &str) {
    let s = &inner.playit.s;
    unshare(s, id);
    let mut st = s.st.lock().unwrap();
    st.running.remove(id);
    if st.saved.tunnels.remove(id).is_some() {
        save_saved(&s.paths, &st.saved);
    }
}

impl Core {
    fn playit(&self) -> &Arc<Shared> {
        &self.inner.playit.s
    }

    /// Whether a playit.gg account is linked, or being linked.
    pub fn playit_account(&self) -> AccountStatus {
        let st = self.playit().st.lock().unwrap();
        let account = if st.secret.is_some() {
            Account::Linked
        } else if let Some((_, url)) = &st.claim {
            Account::Linking { url: url.clone() }
        } else {
            Account::NotLinked
        };
        AccountStatus {
            account,
            error: st.claim_error.clone(),
        }
    }

    /// Starts linking a playit.gg account. Returns the page the user opens to approve
    /// it; [`Core::playit_account`] turns `Linked` once they have.
    pub fn playit_link(&self) -> Result<String> {
        let s = self.playit().clone();
        let mut st = s.st.lock().unwrap();
        if st.secret.is_some() {
            return Err(Error::InvalidState(
                "A playit.gg account is already linked.".into(),
            ));
        }
        if let Some((_, url)) = &st.claim {
            return Ok(url.clone());
        }
        let code = claim_code();
        let url = format!("https://playit.gg/claim/{code}");
        st.claim_generation += 1;
        st.claim_error = None;
        st.claim = Some((code.clone(), url.clone()));
        let generation = st.claim_generation;
        drop(st);

        // Fetch the agent while the user approves, so sharing starts quickly.
        let (http, paths) = (s.http.clone(), s.paths.clone());
        s.rt.spawn(async move {
            if let Err(e) = ensure_agent(&http, &paths).await {
                tracing::info!("playit: {e}");
            }
        });
        let task = s.clone();
        s.rt.spawn(async move {
            let result = claim(&task, &code, generation).await;
            let mut st = task.st.lock().unwrap();
            if st.claim_generation != generation {
                return; // cancelled
            }
            st.claim = None;
            match result.and_then(|secret| {
                write_secret(&task.paths, &secret)
                    .map(|()| secret)
                    .map_err(|e| e.to_string())
            }) {
                Ok(secret) => {
                    st.secret = Some(secret);
                    st.claim_error = None;
                    drop(st);
                    let _ = task.events.try_send(Event::ServersChanged);
                    task.ensure_task();
                }
                Err(e) => {
                    st.claim_error = (!e.is_empty()).then_some(e);
                    drop(st);
                    let _ = task.events.try_send(Event::ServersChanged);
                }
            }
        });
        Ok(url)
    }

    /// Stops waiting for a link to be approved.
    pub fn playit_cancel_link(&self) {
        let mut st = self.playit().st.lock().unwrap();
        st.claim_generation += 1;
        st.claim = None;
        st.claim_error = None;
    }

    /// Forgets the linked account on this computer and stops sharing. The agent stays
    /// listed on playit.gg until it's removed there.
    pub fn playit_unlink(&self) -> Result<()> {
        let s = self.playit();
        let path = secret_path(&s.paths);
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(Error::io("delete", &path)(e)),
        }
        let mut st = s.st.lock().unwrap();
        st.secret = None;
        st.live.clear();
        st.saved.tunnels.clear();
        save_saved(&s.paths, &st.saved);
        drop(st);
        s.wake.notify_one();
        Ok(())
    }

    /// Shares the server online through playit.gg: now if it runs, and every time it
    /// starts from now on.
    pub fn playit_share(&self, id: &str) -> Result<()> {
        let config = self.inner.config(id)?;
        let recipe = self
            .inner
            .recipe(&config.recipe)
            .ok_or_else(|| Error::InvalidState("This server's recipe isn't installed.".into()))?;
        let target = Target::new(&recipe, &config).ok_or_else(|| {
            Error::InvalidState("This server has no port players connect to.".into())
        })?;
        let s = self.playit().clone();
        {
            let mut st = s.st.lock().unwrap();
            st.saved.shared.insert(id.to_string());
            save_saved(&s.paths, &st.saved);
            if self.inner.state(id)? == ServerState::Running {
                st.running.insert(id.to_string(), target);
            }
        }
        s.ensure_task();
        s.wake.notify_one();
        Ok(())
    }

    /// Stops sharing the server. Its playit tunnel is turned off but kept, so sharing
    /// again gives the same address.
    pub fn playit_unshare(&self, id: &str) -> Result<()> {
        unshare(self.playit(), id);
        Ok(())
    }

    /// Whether the server is shared online, and its public address.
    pub fn playit_status(&self, id: &str) -> ShareStatus {
        let st = self.playit().st.lock().unwrap();
        let status = |phase, address: Option<String>, message: Option<&str>| ShareStatus {
            phase,
            address,
            message: message.map(str::to_string),
        };
        if !st.saved.shared.contains(id) {
            return status(SharePhase::Off, None, None);
        }
        if st.secret.is_none() {
            return status(
                SharePhase::Problem,
                None,
                Some("Link a playit.gg account to share this server."),
            );
        }
        if !st.running.contains_key(id) {
            return status(
                SharePhase::Waiting,
                None,
                Some("Goes online when the server starts."),
            );
        }
        if let Some(problem) = &st.agent_problem {
            return status(SharePhase::Problem, None, Some(problem));
        }
        match st.live.get(id) {
            Some(live) if live.online => status(SharePhase::Online, live.address.clone(), None),
            Some(live) if live.problem => status(
                SharePhase::Problem,
                live.address.clone(),
                live.message.as_deref(),
            ),
            Some(live) => status(
                SharePhase::Connecting,
                live.address.clone(),
                live.message.as_deref(),
            ),
            None => status(
                SharePhase::Connecting,
                None,
                Some(if st.agent_starting {
                    "Starting playit…"
                } else {
                    "Connecting to playit.gg…"
                }),
            ),
        }
    }
}

#[cfg(test)]
mod tests;

//! Raptr Cloud (Link): this machine reached from the web, phone and desktop apps through
//! Raptr Cloud, with no ports opened. docs/link-protocol.md is the contract.
//!
//! - **Pairing** ([`Link::start`]): the engine makes an Ed25519 machine key, asks Cloud
//!   for a code (`POST /v1/pair/start`), and polls (`/v1/pair/poll`, signed) until a
//!   signed-in person claims the code in the app. Then it saves `<data>/link.toml`
//!   ([`file`]) with its key and the Cloud key it pins.
//! - **The connection** ([`client`]): while linked, the data folder's owner keeps one
//!   outbound WebSocket to Cloud, authenticated with the machine key, and serves the
//!   client sessions Cloud relays: each one's link token checked here ([`token`]), its
//!   messages end-to-end encrypted ([`e2e`]), and its requests run as a
//!   [`Caller::Link`](crate::integrations::control::Caller::Link) with the token's
//!   permissions.
//! - **Unlinking** deletes link.toml; Cloud is told when it's connected.
//! - **The other end** ([`session`]): a client's session with a machine through Cloud,
//!   signed in with an API token, for `raptr mcp --cloud`.

mod client;
pub mod e2e;
pub mod file;
pub mod session;
pub mod token;

pub use client::tls;

#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signer as _, SigningKey};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::integrations::control::Remote;
use crate::protocol as p;
use crate::storage::paths::Paths;
use crate::{Core, Error, Result};

use client::Command;
use file::LinkFile;

/// The Cloud a machine links to unless told otherwise (`RAPTR_CLOUD_URL` overrides it).
pub const DEFAULT_CLOUD_URL: &str = "https://cloud.raptr.dev";

/// Unpadded base64url, Link's only binary encoding.
pub fn b64e(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Strict unpadded base64url: padding, `+`, `/` and stray bits are refused.
pub fn b64d(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text).ok()
}

/// Now, in unix seconds.
pub(crate) fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// What the engine signs to authenticate its socket.
pub fn engine_auth_message(machine_id: &str, ts: i64, nonce: &str) -> String {
    format!("raptr-engine-auth\n{machine_id}\n{ts}\n{nonce}")
}

/// What the engine signs to poll for its pairing.
pub fn pair_poll_message(pair_id: &str, ts: i64) -> String {
    format!("raptr-pair-poll\n{pair_id}\n{ts}")
}

/// What the engine signs to answer the account that claimed its code.
pub fn pair_confirm_message(pair_id: &str, ts: i64, accept: bool) -> String {
    let answer = if accept { "accept" } else { "decline" };
    format!("raptr-pair-confirm\n{pair_id}\n{ts}\n{answer}")
}

/// An Ed25519 signature as base64url.
pub fn sign(key: &SigningKey, message: &str) -> String {
    b64e(&key.sign(message.as_bytes()).to_bytes())
}

fn host_of(rest: &str) -> &str {
    let authority = rest.split('/').next().unwrap_or("");
    match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => authority.split(':').next().unwrap_or(""),
    }
}

/// Whether a Cloud URL is this computer itself (a Cloud under `wrangler dev`).
pub fn is_loopback(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    matches!(host_of(rest), "localhost" | "127.0.0.1" | "::1")
}

/// A Cloud URL as given (`https://cloud.raptr.dev/`), checked and without its trailing
/// slash. Plain http only for this computer itself (a Cloud under `wrangler dev`).
pub fn cloud_url(given: &str) -> Result<String> {
    let url = given.trim().trim_end_matches('/');
    let (scheme, rest) = url
        .split_once("://")
        .ok_or_else(|| Error::Other(format!("{url:?} isn't a web address")))?;
    let host = host_of(rest);
    let loopback = matches!(host, "localhost" | "127.0.0.1" | "::1");
    match scheme {
        "https" if !host.is_empty() => Ok(url.to_string()),
        "http" if loopback => Ok(url.to_string()),
        _ => Err(Error::Other(format!(
            "the Raptr Cloud address must start with https:// (got {url:?})"
        ))),
    }
}

// The manager --------------------------------------------------------------------------

/// This machine's link to Raptr Cloud: pairing, and the connection while linked. One per
/// control server (the data folder's owner).
pub struct Link {
    shared: Arc<Shared>,
}

pub(crate) struct Shared {
    paths: Paths,
    runtime: tokio::runtime::Handle,
    remote: Remote,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    pairing: Option<Pairing>,
    /// Someone claimed the code: waiting for this machine's owner to say yes or no.
    confirm: Option<Confirm>,
    runner: Option<Runner>,
    connection: Connection,
    sessions: u32,
    error: Option<String>,
    /// Counts pairings, so an old poller can't clear a newer one.
    pairings: u64,
}

struct Pairing {
    number: u64,
    code: String,
    url: String,
    expires_at: i64,
    cloud_url: String,
    task: JoinHandle<()>,
}

/// A claimed code, waiting for the owner's answer (link_confirm).
struct Confirm {
    job: Poll,
    claimed: Value,
    account: p::LinkAccount,
}

struct Runner {
    task: JoinHandle<()>,
    commands: mpsc::Sender<Command>,
}

impl Runner {
    fn running(&self) -> bool {
        !self.task.is_finished()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Connection {
    #[default]
    Connecting,
    Connected,
    Offline,
}

impl Shared {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn changed(&self) {
        self.remote.emit(p::Event::LinkChanged);
    }

    fn set_connection(&self, connection: Connection, error: Option<String>) {
        {
            let mut state = self.state();
            if state.connection == connection && state.error == error {
                return;
            }
            state.connection = connection;
            state.error = error;
            if connection != Connection::Connected {
                state.sessions = 0;
            }
        }
        self.changed();
    }

    fn set_sessions(&self, sessions: usize) {
        let sessions = u32::try_from(sessions).unwrap_or(u32::MAX);
        {
            let mut state = self.state();
            if state.sessions == sessions {
                return;
            }
            state.sessions = sessions;
        }
        self.changed();
    }

    /// Cloud unlinked this machine (or it unlinked itself): forget the link.
    fn forget_link(&self) {
        if let Err(e) = file::remove(&self.paths) {
            tracing::warn!("Raptr Cloud: couldn't delete {}: {e}", file::FILE);
        }
        {
            let mut state = self.state();
            state.connection = Connection::default();
            state.sessions = 0;
            state.error = None;
        }
        tracing::info!("Raptr Cloud: this machine was unlinked");
        self.changed();
    }
}

/// Starts or stops the connection to match link.toml and the `cloud_link` setting.
fn refresh(shared: &Arc<Shared>) {
    let linked = matches!(file::load(&shared.paths), Ok(Some(_)));
    let enabled = crate::storage::settings::load(&shared.paths).cloud_link;
    let mut state = shared.state();
    let running = state.runner.as_ref().is_some_and(Runner::running);
    if linked && enabled && !running {
        let (commands, receiver) = mpsc::channel(4);
        let task = shared.runtime.spawn(client::run(shared.clone(), receiver));
        state.runner = Some(Runner { task, commands });
        state.connection = Connection::Connecting;
    } else if (!linked || !enabled) && running {
        if let Some(runner) = state.runner.take() {
            runner.task.abort();
        }
        state.sessions = 0;
    } else {
        return;
    }
    drop(state);
    shared.changed();
}

/// The control server is going: so is the connection, and any pairing.
impl Drop for Link {
    fn drop(&mut self) {
        let mut state = self.shared.state();
        if let Some(runner) = state.runner.take() {
            runner.task.abort();
        }
        if let Some(pairing) = state.pairing.take() {
            pairing.task.abort();
        }
    }
}

impl Link {
    pub(crate) fn new(core: &Core, remote: Remote) -> Link {
        Link {
            shared: Arc::new(Shared {
                paths: core.paths().clone(),
                runtime: core.runtime_handle(),
                remote,
                state: Mutex::default(),
            }),
        }
    }

    /// Starts or stops the connection to match link.toml and the `cloud_link` setting.
    pub(crate) fn refresh(&self) {
        refresh(&self.shared);
    }

    pub(crate) fn status(&self) -> p::LinkStatus {
        let loaded = file::load(&self.shared.paths);
        let enabled = crate::storage::settings::load(&self.shared.paths).cloud_link;
        let state = self.shared.state();
        let error = state
            .error
            .clone()
            .or_else(|| loaded.as_ref().err().map(ToString::to_string));
        let mut status = p::LinkStatus {
            state: "not_linked".into(),
            code: None,
            url: None,
            expires_at: None,
            cloud_url: None,
            machine_id: None,
            connection: None,
            sessions: 0,
            error,
            account: None,
        };
        if let Some(confirm) = &state.confirm {
            status.state = "confirm".into();
            status.cloud_url = Some(confirm.job.base.clone());
            status.expires_at = Some(confirm.job.expires_at);
            status.machine_id = confirm.claimed["machine_id"].as_str().map(str::to_string);
            status.account = Some(confirm.account.clone());
        } else if let Some(pairing) = state.pairing.as_ref().filter(|p| !p.task.is_finished()) {
            status.state = "pairing".into();
            status.code = Some(pairing.code.clone());
            status.url = Some(pairing.url.clone());
            status.expires_at = Some(pairing.expires_at);
            status.cloud_url = Some(pairing.cloud_url.clone());
        } else if let Ok(Some(link)) = loaded {
            let running = state.runner.as_ref().is_some_and(Runner::running);
            status.state = "linked".into();
            status.account = link.account.clone();
            status.cloud_url = Some(link.cloud_url);
            status.machine_id = Some(link.machine_id);
            status.connection = Some(
                match (enabled, running, state.connection) {
                    (false, _, _) => "off",
                    (true, false, _) | (true, true, Connection::Offline) => "offline",
                    (true, true, Connection::Connecting) => "connecting",
                    (true, true, Connection::Connected) => "connected",
                }
                .into(),
            );
            status.sessions = if running { state.sessions } else { 0 };
        }
        status
    }

    /// Starts pairing: asks Cloud for a code and waits, in the background, for someone to
    /// claim it. Pairing again while a code is out returns that code.
    pub(crate) async fn start(&self, q: p::LinkStart) -> Result<p::LinkStatus> {
        if file::load(&self.shared.paths)?.is_some() {
            return Err(Error::Other(
                "this machine is already linked to Raptr Cloud; unlink it first (raptr unlink)"
                    .into(),
            ));
        }
        let given = q
            .cloud_url
            .filter(|u| !u.trim().is_empty())
            .or_else(|| std::env::var("RAPTR_CLOUD_URL").ok())
            .unwrap_or_else(|| DEFAULT_CLOUD_URL.into());
        let base = cloud_url(&given)?;
        {
            let state = self.shared.state();
            if let Some(pairing) = &state.pairing
                && !pairing.task.is_finished()
                && pairing.cloud_url == base
            {
                drop(state);
                return Ok(self.status());
            }
        }
        let key = file::new_machine_key();
        let this = crate::integrations::machines::this_machine();
        let name = q
            .name
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or(this.name);
        let started = post(
            &base,
            "/v1/pair/start",
            &json!({
                "machine_public_key": b64e(key.verifying_key().as_bytes()),
                "name": truncate(&name, 100),
                "os": truncate(&this.os, 32),
                "arch": truncate(&this.arch, 32),
                "version": truncate(env!("CARGO_PKG_VERSION"), 32),
            }),
        )
        .await
        .map_err(|e| Error::Other(e.to_string()))?;
        let field = |name: &str| {
            started[name]
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| Error::Other(format!("Raptr Cloud's answer had no {name}")))
        };
        let (pair_id, code) = (field("pair_id")?, field("code")?);
        let url = started["verification_uri_complete"]
            .as_str()
            .map_or_else(String::new, str::to_string);
        let expires_at = now() + started["expires_in"].as_i64().unwrap_or(600);
        let interval = started["interval"].as_u64().unwrap_or(3).clamp(1, 30);
        let mut state = self.shared.state();
        if let Some(old) = state.pairing.take() {
            old.task.abort();
        }
        state.confirm = None;
        state.pairings += 1;
        let number = state.pairings;
        let task = self.shared.runtime.spawn(poll(
            self.shared.clone(),
            Poll {
                number,
                base: base.clone(),
                key,
                pair_id,
                interval,
                expires_at,
            },
        ));
        state.pairing = Some(Pairing {
            number,
            code,
            url,
            expires_at,
            cloud_url: base,
            task,
        });
        state.error = None;
        drop(state);
        self.shared.changed();
        Ok(self.status())
    }

    /// Stops pairing. A claim waiting for an answer is declined.
    pub(crate) fn cancel(&self) -> p::LinkStatus {
        let (had, confirm) = {
            let mut state = self.shared.state();
            (state.pairing.take(), state.confirm.take())
        };
        if let Some(pairing) = &had {
            pairing.task.abort();
        }
        if let Some(confirm) = confirm {
            // Best effort: Cloud drops the claim after 10 minutes anyway.
            self.shared
                .runtime
                .spawn(async move { answer(&confirm.job, false).await });
        }
        self.shared.changed();
        self.status()
    }

    /// The owner's answer to the account that claimed the code: accept saves link.toml
    /// and connects; decline tells Cloud, which drops the machine from that account.
    pub(crate) async fn confirm(&self, accept: bool) -> Result<p::LinkStatus> {
        let Some(confirm) = self.shared.state().confirm.take() else {
            return Err(Error::Other(
                "nobody has claimed this machine's code; link it first (raptr link)".into(),
            ));
        };
        let answered = answer(&confirm.job, accept).await;
        let outcome = match (answered, accept) {
            (Err(e), _) => Err(e.to_string()),
            (Ok(()), true) => save_link(
                &self.shared.paths,
                &confirm.job,
                &confirm.claimed,
                &confirm.account,
            ),
            (Ok(()), false) => Ok(()),
        };
        self.shared.state().error = outcome.as_ref().err().cloned();
        self.shared.changed();
        if accept && outcome.is_ok() {
            refresh(&self.shared);
        }
        outcome.map_err(Error::Other)?;
        Ok(self.status())
    }

    /// Forgets the link: tells Cloud when connected, deletes link.toml and closes every
    /// Cloud session.
    pub(crate) async fn unlink(&self) -> Result<p::LinkStatus> {
        self.cancel();
        let commands = {
            let state = self.shared.state();
            state
                .runner
                .as_ref()
                .filter(|r| r.running())
                .map(|r| r.commands.clone())
        };
        if let Some(commands) = commands {
            let (done, told) = oneshot::channel();
            if commands.send(Command::Unlink(done)).await.is_ok() {
                let _ = tokio::time::timeout(Duration::from_secs(5), told).await;
            }
        }
        if let Some(runner) = self.shared.state().runner.take() {
            runner.task.abort();
        }
        file::remove(&self.shared.paths)?;
        {
            let mut state = self.shared.state();
            state.connection = Connection::default();
            state.sessions = 0;
            state.error = None;
        }
        self.shared.changed();
        Ok(self.status())
    }
}

fn truncate(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

// Pairing --------------------------------------------------------------------------------

/// Why a Cloud request failed.
#[derive(Debug)]
pub(crate) enum CloudError {
    /// Cloud answered with an error: its code (`authorization_pending`, …) and message.
    Api {
        status: u16,
        code: String,
        message: String,
        retry_after: Option<u64>,
    },
    /// Cloud couldn't be reached, or answered nonsense.
    Network(String),
}

impl std::fmt::Display for CloudError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CloudError::Api { message, code, .. } if message.is_empty() => {
                write!(f, "Raptr Cloud said {code}")
            }
            CloudError::Api { message, .. } => f.write_str(message),
            CloudError::Network(why) => write!(f, "couldn't reach Raptr Cloud: {why}"),
        }
    }
}

fn http() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .user_agent(concat!("raptr/", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_default()
    })
}

/// POSTs JSON to Cloud (with the `X-Raptr: 1` every mutating request carries).
pub(crate) async fn post(
    base: &str,
    path: &str,
    body: &Value,
) -> std::result::Result<Value, CloudError> {
    let response = http()
        .post(format!("{base}{path}"))
        .header("X-Raptr", "1")
        .json(body)
        .send()
        .await
        .map_err(|e| CloudError::Network(e.without_url().to_string()))?;
    let status = response.status();
    let retry_after = response
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok());
    let body: Value = response
        .json()
        .await
        .map_err(|e| CloudError::Network(format!("a reply that isn't JSON ({e})")))?;
    if status.is_success() {
        return Ok(body);
    }
    Err(CloudError::Api {
        status: status.as_u16(),
        code: body["error"].as_str().unwrap_or("").to_string(),
        message: body["message"].as_str().unwrap_or("").to_string(),
        retry_after,
    })
}

struct Poll {
    number: u64,
    base: String,
    key: SigningKey,
    pair_id: String,
    interval: u64,
    expires_at: i64,
}

/// Polls until the code is claimed (then saves link.toml and connects), expires or is
/// refused.
async fn poll(shared: Arc<Shared>, mut job: Poll) {
    let outcome: std::result::Result<Value, String> = loop {
        tokio::time::sleep(Duration::from_secs(job.interval)).await;
        if now() >= job.expires_at {
            break Err("The code expired. Link again for a new one.".into());
        }
        let ts = now();
        let body = json!({
            "pair_id": job.pair_id,
            "ts": ts,
            "sig": sign(&job.key, &pair_poll_message(&job.pair_id, ts)),
        });
        match post(&job.base, "/v1/pair/poll", &body).await {
            Ok(claimed) => break Ok(claimed),
            Err(CloudError::Api { code, .. }) if code == "authorization_pending" => {}
            Err(CloudError::Api { code, .. }) if code == "slow_down" => job.interval += 1,
            Err(CloudError::Api {
                retry_after: Some(wait),
                status: 429,
                ..
            }) => tokio::time::sleep(Duration::from_secs(wait.min(600))).await,
            Err(CloudError::Api { code, .. }) if code == "expired_token" => {
                break Err("The code expired. Link again for a new one.".into());
            }
            Err(CloudError::Api { code, .. }) if code == "bad_signature" => {
                break Err(
                    "Raptr Cloud didn't accept this machine's signature. Is its clock right?"
                        .into(),
                );
            }
            Err(e) => tracing::debug!("Raptr Cloud: polling for the pairing: {e}"),
        }
    };
    {
        let mut state = shared.state();
        if state.pairing.as_ref().map(|p| p.number) != Some(job.number) {
            return;
        }
        state.pairing = None;
        match outcome.and_then(|claimed| {
            let account = claimed
                .get("account")
                .cloned()
                .and_then(|a| serde_json::from_value::<p::LinkAccount>(a).ok())
                .filter(|a| !a.id.is_empty())
                .ok_or_else(|| {
                    "Raptr Cloud didn't say which account claimed the code".to_string()
                })?;
            Ok((claimed, account))
        }) {
            // Claimed: nothing is linked until this machine's owner says it's theirs.
            Ok((claimed, account)) => {
                tracing::info!(
                    "Raptr Cloud: {} claimed this machine's code; waiting for a yes here",
                    account.name
                );
                state.confirm = Some(Confirm {
                    job,
                    claimed,
                    account,
                });
                state.error = None;
            }
            Err(e) => state.error = Some(e),
        }
    }
    shared.changed();
}

/// Tells Cloud the owner's answer (`POST /v1/pair/confirm`, signed with the machine key).
async fn answer(job: &Poll, accept: bool) -> std::result::Result<(), CloudError> {
    let ts = now();
    let body = json!({
        "pair_id": job.pair_id,
        "ts": ts,
        "accept": accept,
        "sig": sign(&job.key, &pair_confirm_message(&job.pair_id, ts, accept)),
    });
    post(&job.base, "/v1/pair/confirm", &body).await.map(|_| ())
}

fn save_link(
    paths: &Paths,
    job: &Poll,
    claimed: &Value,
    account: &p::LinkAccount,
) -> std::result::Result<(), String> {
    let text = |name: &str| {
        claimed[name]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .ok_or_else(|| format!("Raptr Cloud's answer had no {name}"))
    };
    let link = LinkFile {
        cloud_url: job.base.clone(),
        // Exactly as Cloud writes it in tokens' `iss`.
        issuer: claimed["cloud_url"]
            .as_str()
            .filter(|u| !u.is_empty())
            .map_or_else(|| job.base.clone(), str::to_string),
        machine_id: text("machine_id")?,
        org_id: claimed["org_id"].as_str().unwrap_or("").to_string(),
        cloud_public_key: text("cloud_public_key")?,
        machine_key: file::key_text(&job.key),
        linked_at: now(),
        account: Some(account.clone()),
    };
    if link.cloud_key().is_none() {
        return Err("Raptr Cloud's key isn't an Ed25519 key".into());
    }
    file::save(paths, &link).map_err(|e| e.to_string())?;
    tracing::info!(
        "Raptr Cloud: linked as {} ({})",
        link.machine_id,
        link.cloud_url
    );
    Ok(())
}

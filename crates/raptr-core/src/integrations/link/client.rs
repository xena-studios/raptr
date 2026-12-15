//! The Link client: one outbound WebSocket to Raptr Cloud while this machine is linked
//! (docs/link-protocol.md, "Engine socket"), reconnecting with jittered backoff (1 s up to
//! 60 s) and pinging every 30 s.
//!
//! Each client session Cloud relays gets its own control-API session
//! ([`crate::integrations::control::RemoteSession`]) as a `Caller::Link`, so permissions,
//! the event filter and the activity log work as for any connection. Per session:
//! - a **worker** runs its requests one at a time, like a socket connection;
//! - a **pump** seals what the session sends (replies and events) and queues it for the
//!   socket. Its queue is bounded: the control API drops console lines and stats first
//!   when a session falls behind, and the pump closes a session that stays stuck.
//!
//! The socket loop owns everything else (token checks, the handshake, opening sealed
//! messages in order, renewals, idle and expiry sweeps), so there are no locks.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ed25519_dalek::{SigningKey, VerifyingKey};
use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::integrations::control::{Caller, LinkCaller, RemoteSession};
use crate::storage::activity::Actor;

use super::e2e::{self, Opener, Sealer};
use super::file::{self, LinkFile};
use super::token::{self, Claims, TokenError};
use super::{Connection, Shared, now, sign};

/// The most a WebSocket message may be, either way.
pub const MAX_FRAME: usize = 1024 * 1024;
/// The most a session's plaintext message may be, so that sealed (a third bigger, plus
/// the nonce and tag) and framed it still fits in [`MAX_FRAME`].
pub const MAX_PLAINTEXT: usize = 768 * 1024;
/// Sessions open at once, at most (Cloud counts too).
pub const MAX_SESSIONS: usize = 64;
/// A session with no messages from its client for this long, and no subscription, is
/// closed (seconds).
pub const IDLE: i64 = 600;
const PING_EVERY: Duration = Duration::from_secs(30);
/// Nothing at all from Cloud for this long (pongs included): the connection is dead.
const SILENCE: Duration = Duration::from_secs(75);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const AUTH_TIMEOUT: Duration = Duration::from_secs(10);
const SWEEP_EVERY: Duration = Duration::from_secs(15);
const MAX_BACKOFF: Duration = Duration::from_secs(60);
/// How long a revocation is kept (by this computer's clock), so tokens issued before it
/// are refused while any could still be valid: their longest life, plus the clock
/// leeway.
const REVOKED_FOR: i64 = 660;
/// Requests queued for a session's worker; a client that pipelines more is cut off.
const INBOUND_QUEUE: usize = 64;
/// Lines queued for a session's pump (like a socket connection's).
const OUT_QUEUE: usize = 256;
/// How long a session's pump may wait for room on the socket before it gives up.
const SEND_WAIT: Duration = Duration::from_secs(30);

pub(super) enum Command {
    /// Tell Cloud this machine unlinks itself, then stop.
    Unlink(oneshot::Sender<()>),
}

enum Outcome {
    /// Cloud unlinked the machine, or it unlinked itself: forget the link.
    Unlinked,
    /// Told to stop.
    Stop,
    /// The connection failed or dropped: try again after a while.
    Lost(String),
}

/// Keeps the connection while the machine is linked.
pub(super) async fn run(shared: Arc<Shared>, mut commands: mpsc::Receiver<Command>) {
    let mut backoff = Duration::from_secs(1);
    loop {
        let link = match file::load(&shared.paths) {
            Ok(Some(link)) => link,
            Ok(None) => return,
            Err(e) => {
                shared.set_connection(Connection::Offline, Some(e.to_string()));
                return;
            }
        };
        shared.set_connection(Connection::Connecting, None);
        let started = Instant::now();
        match connect_and_serve(&shared, &link, &mut commands).await {
            Outcome::Unlinked => {
                shared.forget_link();
                return;
            }
            Outcome::Stop => return,
            Outcome::Lost(why) => {
                tracing::info!("Raptr Cloud: {why}");
                shared.set_connection(Connection::Offline, Some(why));
                // A connection that lasted starts the backoff again.
                if started.elapsed() > MAX_BACKOFF {
                    backoff = Duration::from_secs(1);
                }
                let wait = jitter(backoff);
                backoff = (backoff * 2).min(MAX_BACKOFF);
                tokio::select! {
                    () = tokio::time::sleep(wait) => {}
                    command = commands.recv() => match command {
                        Some(Command::Unlink(done)) => {
                            shared.forget_link();
                            let _ = done.send(());
                            return;
                        }
                        None => return,
                    },
                }
            }
        }
    }
}

/// Between half and all of `wait`, so many machines don't reconnect in step.
fn jitter(wait: Duration) -> Duration {
    let mut byte = [0u8; 1];
    let _ = getrandom::fill(&mut byte);
    wait.mul_f64(0.5 + f64::from(byte[0]) / 510.0)
}

/// `wss://<cloud>/v1/machines/<id>/engine`.
fn engine_url(cloud_url: &str, machine_id: &str) -> Result<String, String> {
    let rest = cloud_url
        .strip_prefix("https://")
        .map(|r| format!("wss://{r}"))
        .or_else(|| {
            cloud_url
                .strip_prefix("http://")
                .map(|r| format!("ws://{r}"))
        })
        .ok_or_else(|| format!("{cloud_url:?} isn't a Raptr Cloud address"))?;
    Ok(format!("{rest}/v1/machines/{machine_id}/engine"))
}

/// TLS for the socket: rustls with ring, like the rest of Raptr, and the Mozilla roots.
/// (The desktop app's Cloud sessions use it too.)
pub fn tls() -> Arc<rustls::ClientConfig> {
    static CONFIG: std::sync::OnceLock<Arc<rustls::ClientConfig>> = std::sync::OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = rustls::RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            // ring lacks post-quantum key exchange; that's what the deprecation is about.
            #[allow(deprecated)]
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            Arc::new(
                rustls::ClientConfig::builder_with_provider(provider)
                    .with_safe_default_protocol_versions()
                    .expect("ring supports TLS 1.2 and 1.3")
                    .with_root_certificates(roots)
                    .with_no_client_auth(),
            )
        })
        .clone()
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;
type Sink = futures_util::stream::SplitSink<Socket, Message>;
type Stream = futures_util::stream::SplitStream<Socket>;

/// The next JSON frame from Cloud, or why there isn't one.
async fn next_frame(stream: &mut Stream) -> Result<Value, String> {
    loop {
        match stream.next().await {
            Some(Ok(Message::Text(text))) => {
                return serde_json::from_str(&text).map_err(|_| "a frame that isn't JSON".into());
            }
            Some(Ok(Message::Close(frame))) => return Err(closed(frame.as_ref())),
            Some(Ok(_)) => {}
            Some(Err(e)) => return Err(e.to_string()),
            None => return Err("Raptr Cloud closed the connection".into()),
        }
    }
}

fn closed(frame: Option<&tokio_tungstenite::tungstenite::protocol::CloseFrame>) -> String {
    match frame.map(|f| (u16::from(f.code), f.reason.to_string())) {
        Some((4001, _)) => {
            "Raptr Cloud didn't accept this machine's key (is its clock right?)".into()
        }
        Some((4013, _)) => "another connection for this machine replaced this one".into(),
        Some((code, reason)) if !reason.is_empty() => {
            format!("Raptr Cloud closed the connection ({code}: {reason})")
        }
        Some((code, _)) => format!("Raptr Cloud closed the connection ({code})"),
        None => "Raptr Cloud closed the connection".into(),
    }
}

async fn connect_and_serve(
    shared: &Arc<Shared>,
    link: &LinkFile,
    commands: &mut mpsc::Receiver<Command>,
) -> Outcome {
    let (Some(machine_key), Some(cloud_key)) = (link.machine_key(), link.cloud_key()) else {
        return Outcome::Lost(format!("{} has a damaged key", file::FILE));
    };
    let url = match engine_url(&link.cloud_url, &link.machine_id) {
        Ok(url) => url,
        Err(e) => return Outcome::Lost(e),
    };
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME + 64 * 1024))
        .max_frame_size(Some(MAX_FRAME + 64 * 1024));
    let connecting = tokio_tungstenite::connect_async_tls_with_config(
        url.as_str(),
        Some(config),
        true,
        Some(tokio_tungstenite::Connector::Rustls(tls())),
    );
    let socket = match tokio::time::timeout(CONNECT_TIMEOUT, connecting).await {
        Ok(Ok((socket, _))) => socket,
        Ok(Err(e)) => return Outcome::Lost(format!("couldn't connect to Raptr Cloud: {e}")),
        Err(_) => return Outcome::Lost("connecting to Raptr Cloud timed out".into()),
    };
    let (mut sink, mut stream) = socket.split();

    // Authenticate: sign Cloud's nonce with the machine key.
    let nonce = match tokio::time::timeout(AUTH_TIMEOUT, next_frame(&mut stream)).await {
        Ok(Ok(frame)) if frame["t"] == "nonce" => frame["nonce"].as_str().unwrap_or("").to_string(),
        Ok(Ok(_)) => return Outcome::Lost("Raptr Cloud didn't start with a nonce".into()),
        Ok(Err(e)) => return Outcome::Lost(e),
        Err(_) => return Outcome::Lost("Raptr Cloud didn't answer".into()),
    };
    let ts = now();
    let auth = json!({
        "t": "auth",
        "machine_id": link.machine_id,
        "ts": ts,
        "sig": sign(&machine_key, &super::engine_auth_message(&link.machine_id, ts, &nonce)),
        "version": env!("CARGO_PKG_VERSION"),
    });
    if let Err(e) = sink.send(Message::text(auth.to_string())).await {
        return Outcome::Lost(e.to_string());
    }
    match tokio::time::timeout(AUTH_TIMEOUT, next_frame(&mut stream)).await {
        Ok(Ok(frame)) if frame["t"] == "ready" => {}
        Ok(Ok(frame)) if frame["t"] == "unlink" => return Outcome::Unlinked,
        Ok(Ok(_)) => return Outcome::Lost("Raptr Cloud answered the sign-in oddly".into()),
        Ok(Err(e)) => return Outcome::Lost(e),
        Err(_) => return Outcome::Lost("Raptr Cloud didn't answer the sign-in".into()),
    }
    shared.set_connection(Connection::Connected, None);
    tracing::info!("Raptr Cloud: connected as {}", link.machine_id);

    let (frames_tx, frames) = mpsc::channel(OUT_QUEUE);
    let (closes_tx, closes) = mpsc::unbounded_channel();
    let mut serve = Serve {
        shared: shared.clone(),
        machine_id: link.machine_id.clone(),
        issuer: link.issuer.clone(),
        loopback: super::is_loopback(&link.cloud_url),
        machine_key,
        cloud_key,
        sessions: HashMap::new(),
        revoked: HashMap::new(),
        revoked_users: HashMap::new(),
        outbox: Vec::new(),
        frames_tx,
        closes_tx,
    };
    let outcome = serve
        .run(&mut sink, &mut stream, frames, closes, commands)
        .await;
    serve.sessions.clear();
    let _ = sink.close().await;
    outcome
}

// Serving sessions -----------------------------------------------------------------------

/// Records a revocation of `key` at `at`, keeping the latest `at` (a replay or an older
/// frame never moves it back) and forgetting it [`REVOKED_FOR`] from now.
fn remember(map: &mut HashMap<String, Revoked>, key: &str, at: i64) {
    let until = now() + REVOKED_FOR;
    let entry = map.entry(key.to_string()).or_insert(Revoked { at, until });
    entry.at = entry.at.max(at);
    entry.until = entry.until.max(until);
}

struct Serve {
    shared: Arc<Shared>,
    machine_id: String,
    issuer: String,
    /// The Cloud is this computer itself: only then may sessions skip E2E.
    loopback: bool,
    machine_key: SigningKey,
    cloud_key: VerifyingKey,
    sessions: HashMap<String, Session>,
    /// Devices whose tokens issued until then are refused.
    revoked: HashMap<String, Revoked>,
    /// Users whose tokens issued until then are refused.
    revoked_users: HashMap<String, Revoked>,
    /// Frames to send once this turn of the loop is done.
    outbox: Vec<String>,
    /// Sessions' sealed messages, for the socket.
    frames_tx: mpsc::Sender<String>,
    /// Sessions that must close (their pump gave up), and why.
    closes_tx: mpsc::UnboundedSender<(String, &'static str)>,
}

/// A revocation: tokens issued at or before `at` (Cloud's clock, as their `iat` is) are
/// refused, until `until` (this computer's clock, only for forgetting it).
#[derive(Debug, Clone, Copy)]
struct Revoked {
    at: i64,
    until: i64,
}

impl Revoked {
    /// Whether a token issued at `iat` is refused.
    fn refuses(entry: Option<&Revoked>, iat: i64) -> bool {
        entry.is_some_and(|r| iat <= r.at)
    }
}

struct Session {
    claims: Claims,
    phase: Phase,
    /// When its client last sent something (unix seconds).
    last_in: i64,
    /// Set once the handshake is done.
    live: Option<Live>,
}

enum Phase {
    /// Waiting for the client's hello.
    Hello,
    /// Without E2E (only when the machine allows it).
    Plain,
    Sealed(Box<Opener>),
}

/// A session's running half.
struct Live {
    /// Requests for the worker.
    inbound: mpsc::Sender<String>,
    /// The session's own output (control replies like `renewed` go out through the pump).
    out: mpsc::Sender<Vec<u8>>,
    caller: watch::Sender<(Caller, Actor)>,
    subscribed: Arc<AtomicBool>,
    worker: JoinHandle<()>,
    pump: JoinHandle<()>,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.worker.abort();
        self.pump.abort();
    }
}

fn caller_of(claims: &Claims) -> (Caller, Actor) {
    (
        Caller::Link(LinkCaller {
            user: claims.sub.clone(),
            org: claims.org.clone(),
            device: claims.dev.clone(),
            name: claims.name.clone(),
            role: claims.role.clone(),
            perms: claims.perms.clone(),
        }),
        Actor::cloud(&claims.name, &claims.dn, claims.role.as_deref()),
    )
}

impl Serve {
    async fn run(
        &mut self,
        sink: &mut Sink,
        stream: &mut Stream,
        mut frames: mpsc::Receiver<String>,
        mut closes: mpsc::UnboundedReceiver<(String, &'static str)>,
        commands: &mut mpsc::Receiver<Command>,
    ) -> Outcome {
        let mut ping =
            tokio::time::interval_at(tokio::time::Instant::now() + PING_EVERY, PING_EVERY);
        let mut sweep = tokio::time::interval(SWEEP_EVERY);
        let mut heard = Instant::now();
        loop {
            let mut sent = None;
            tokio::select! {
                message = stream.next() => {
                    heard = Instant::now();
                    match message {
                        Some(Ok(Message::Text(text))) => {
                            if let Some(outcome) = self.frame(&text) {
                                return outcome;
                            }
                        }
                        Some(Ok(Message::Close(frame))) => return Outcome::Lost(closed(frame.as_ref())),
                        Some(Ok(_)) => {}
                        Some(Err(e)) => return Outcome::Lost(e.to_string()),
                        None => return Outcome::Lost("Raptr Cloud closed the connection".into()),
                    }
                }
                Some(frame) = frames.recv() => sent = Some(frame),
                Some((session, reason)) = closes.recv() => self.close(&session, reason),
                _ = ping.tick() => {
                    if heard.elapsed() > SILENCE {
                        return Outcome::Lost("Raptr Cloud stopped answering".into());
                    }
                    self.outbox.push(json!({ "t": "ping" }).to_string());
                }
                _ = sweep.tick() => self.sweep(),
                command = commands.recv() => match command {
                    Some(Command::Unlink(done)) => {
                        let _ = sink.send(Message::text(json!({ "t": "unlink" }).to_string())).await;
                        let _ = done.send(());
                        return Outcome::Unlinked;
                    }
                    None => return Outcome::Stop,
                },
            }
            for frame in self.outbox.drain(..).chain(sent) {
                if let Err(e) = sink.send(Message::text(frame)).await {
                    return Outcome::Lost(e.to_string());
                }
            }
            self.shared.set_sessions(self.sessions.len());
        }
    }

    /// One frame from Cloud.
    fn frame(&mut self, text: &str) -> Option<Outcome> {
        let Ok(f) = serde_json::from_str::<Value>(text) else {
            return None;
        };
        let session = f["session"].as_str().unwrap_or("");
        match f["t"].as_str().unwrap_or("") {
            "open" => self.open(session, f["token"].as_str().unwrap_or("")),
            "data" => self.data(session, f["body"].as_str()),
            "close" => {
                self.sessions.remove(session);
            }
            // `at` is Cloud's time of the revocation (an older relay sends none: now).
            "revoke" => {
                let at = f["at"].as_i64().unwrap_or_else(now);
                match f["user"].as_str() {
                    Some(user) => self.revoke_user(user, at),
                    None => self.revoke(f["device"].as_str().unwrap_or(""), at),
                }
            }
            "unlink" => return Some(Outcome::Unlinked),
            // pong, and frames newer Clouds may add.
            _ => {}
        }
        None
    }

    fn send(&mut self, frame: Value) {
        self.outbox.push(frame.to_string());
    }

    fn refuse(&mut self, session: &str, reason: &str) {
        self.send(json!({ "t": "refused", "session": session, "reason": reason }));
    }

    /// Ends a session, telling Cloud why.
    fn close(&mut self, session: &str, reason: &str) {
        if self.sessions.remove(session).is_some() {
            self.send(json!({ "t": "close", "session": session, "reason": reason }));
        }
    }

    fn check(&self, token: &str) -> Result<Claims, TokenError> {
        token::verify(
            token,
            &token::Expect {
                key: &self.cloud_key,
                iss: &self.issuer,
                aud: &self.machine_id,
                now: now(),
            },
        )
    }

    fn open(&mut self, session: &str, token: &str) {
        if session.is_empty() || session.len() > 128 || self.sessions.contains_key(session) {
            return;
        }
        if self.sessions.len() >= MAX_SESSIONS {
            return self.refuse(session, "too_many_sessions");
        }
        let claims = match self.check(token) {
            Ok(claims) => claims,
            Err(TokenError::Expired | TokenError::NotYetValid) => {
                return self.refuse(session, "expired");
            }
            Err(e) => {
                tracing::debug!("Raptr Cloud: a session's token was refused: {e}");
                return self.refuse(session, "bad_token");
            }
        };
        if self.device_revoked(&claims) {
            return self.refuse(session, "revoked");
        }
        // Not "revoked": the client should get a fresh token and come back with its new rights.
        if self.user_revoked(&claims) {
            return self.refuse(session, "access_changed");
        }
        if claims.perms.is_empty() {
            return self.refuse(session, "forbidden");
        }
        self.sessions.insert(
            session.to_string(),
            Session {
                claims,
                phase: Phase::Hello,
                last_in: now(),
                live: None,
            },
        );
        self.send(json!({ "t": "opened", "session": session }));
    }

    fn data(&mut self, id: &str, body: Option<&str>) {
        let Some(session) = self.sessions.get_mut(id) else {
            // Cloud thinks it's open; it isn't here.
            if !id.is_empty() {
                self.send(json!({ "t": "close", "session": id, "reason": "gone" }));
            }
            return;
        };
        let Some(body) = body else {
            return self.close(id, "protocol");
        };
        session.last_in = now();
        let text = match &mut session.phase {
            Phase::Hello => return self.hello(id, body),
            Phase::Plain => body.to_string(),
            Phase::Sealed(opener) => match opener.open(body) {
                Ok(text) => text,
                Err(e) => return self.close(id, e.code()),
            },
        };
        self.deliver(id, text);
    }

    /// The client's hello: the E2E handshake (or, when allowed, none).
    fn hello(&mut self, id: &str, body: &str) {
        let Ok(hello) = serde_json::from_str::<Value>(body) else {
            return self.close(id, "bad_hello");
        };
        let Some(session) = self.sessions.get(id) else {
            return;
        };
        match (hello["e2e"].as_i64(), hello["epk"].as_str()) {
            (Some(1), Some(epk)) => {
                match e2e::engine_accept(
                    epk,
                    &session.claims.dk_pub,
                    &self.machine_id,
                    id,
                    &self.machine_key,
                    None,
                ) {
                    Ok(accepted) => {
                        self.send(json!({
                            "t": "data",
                            "session": id,
                            "body": accepted.reply.to_string(),
                        }));
                        let channel = accepted.channel;
                        self.start(
                            id,
                            Some(channel.sealer),
                            Phase::Sealed(Box::new(channel.opener)),
                        );
                    }
                    Err(e) => self.close(id, e.code()),
                }
            }
            (Some(0), _) => {
                // Only for a Cloud on this computer (debugging a self-hosted Cloud): through
                // any other, a plain session would hand the relay replayable owner access.
                if self.loopback
                    && crate::storage::settings::load(&self.shared.paths).cloud_allow_unencrypted
                {
                    self.send(json!({ "t": "data", "session": id, "body": "{\"e2e\":0}" }));
                    self.start(id, None, Phase::Plain);
                } else {
                    self.close(id, "e2e_required");
                }
            }
            _ => self.close(id, "bad_hello"),
        }
    }

    /// Starts a session's worker and pump once its handshake is done.
    fn start(&mut self, id: &str, sealer: Option<Sealer>, phase: Phase) {
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        let (caller, actor) = caller_of(&session.claims);
        let (out, lines) = mpsc::channel(OUT_QUEUE);
        let Some(remote) = self
            .shared
            .remote
            .session(caller.clone(), actor.clone(), out.clone())
        else {
            return self.close(id, "gone");
        };
        let subscribed = remote.subscribed();
        let (caller_tx, caller_rx) = watch::channel((caller, actor));
        let (inbound, requests) = mpsc::channel(INBOUND_QUEUE);
        session.phase = phase;
        session.live = Some(Live {
            inbound,
            out,
            caller: caller_tx,
            subscribed,
            worker: tokio::spawn(worker(remote, requests, caller_rx)),
            pump: tokio::spawn(pump(
                id.to_string(),
                lines,
                sealer,
                self.frames_tx.clone(),
                self.closes_tx.clone(),
            )),
        });
    }

    /// One plaintext message from a client: a control message, or a request.
    fn deliver(&mut self, id: &str, text: String) {
        // JSON-RPC lines always say "jsonrpc"; control messages never do.
        if !text.contains("\"jsonrpc\"")
            && let Ok(control) = serde_json::from_str::<Value>(&text)
            && let Some(t) = control.get("t").and_then(Value::as_str)
        {
            if t == "renew" {
                self.renew(id, control["token"].as_str().unwrap_or(""));
            }
            return;
        }
        let Some(live) = self.sessions.get(id).and_then(|s| s.live.as_ref()) else {
            return;
        };
        match live.inbound.try_send(text) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(_)) => self.close(id, "too_busy"),
            Err(mpsc::error::TrySendError::Closed(_)) => self.close(id, "gone"),
        }
    }

    /// A renewed token for a long session: same user, device and machine.
    fn renew(&mut self, id: &str, token: &str) {
        let checked = self.check(token);
        let device_revoked = checked.as_ref().is_ok_and(|c| self.device_revoked(c));
        let revoked = checked.as_ref().is_ok_and(|c| self.user_revoked(c));
        let Some(session) = self.sessions.get_mut(id) else {
            return;
        };
        let claims = match checked {
            Ok(c) if c.sub == session.claims.sub && c.dev == session.claims.dev => c,
            _ => return self.close(id, "bad_token"),
        };
        if device_revoked {
            return self.close(id, "revoked");
        }
        if revoked {
            return self.close(id, "access_changed");
        }
        if claims.perms.is_empty() {
            return self.close(id, "forbidden");
        }
        let exp = claims.exp;
        let caller = caller_of(&claims);
        session.claims = claims;
        if let Some(live) = &session.live {
            let _ = live.caller.send(caller);
            let mut line = json!({ "t": "renewed", "exp": exp })
                .to_string()
                .into_bytes();
            line.push(b'\n');
            let _ = live.out.try_send(line);
        }
    }

    /// A revoked device (a signed-out browser, a revoked API token): its sessions whose
    /// token was issued at or before `at` close, and such tokens are refused. Saying it
    /// again (the relay replays recent revocations after reconnecting) changes nothing.
    fn revoke(&mut self, device: &str, at: i64) {
        if device.is_empty() {
            return;
        }
        remember(&mut self.revoked, device, at);
        let gone: Vec<String> = self
            .sessions
            .iter()
            .filter(|(_, s)| s.claims.dev == device && s.claims.iat <= at)
            .map(|(id, _)| id.clone())
            .collect();
        for id in gone {
            self.close(&id, "revoked");
        }
    }

    /// A user removed from the org, or whose role or grants changed: their sessions
    /// whose token was issued at or before `at` close (a client reconnects with a fresh
    /// token), and such tokens are refused while any could still be valid. Idempotent.
    fn revoke_user(&mut self, user: &str, at: i64) {
        if user.is_empty() {
            return;
        }
        remember(&mut self.revoked_users, user, at);
        let gone: Vec<String> = self
            .sessions
            .iter()
            .filter(|(_, s)| s.claims.sub == user && s.claims.iat <= at)
            .map(|(id, _)| id.clone())
            .collect();
        for id in gone {
            self.close(&id, "access_changed");
        }
    }

    /// Whether the token was issued before its user was revoked.
    fn user_revoked(&self, claims: &Claims) -> bool {
        Revoked::refuses(self.revoked_users.get(&claims.sub), claims.iat)
    }

    /// Whether the token was issued before its device was revoked.
    fn device_revoked(&self, claims: &Claims) -> bool {
        Revoked::refuses(self.revoked.get(&claims.dev), claims.iat)
    }

    /// Closes sessions whose token ran out, and idle ones.
    fn sweep(&mut self) {
        let t = now();
        self.revoked.retain(|_, r| t < r.until);
        self.revoked_users.retain(|_, r| t < r.until);
        let mut ending = Vec::new();
        for (id, s) in &self.sessions {
            if t >= s.claims.exp + token::LEEWAY {
                ending.push((id.clone(), "token_expired"));
            } else if t - s.last_in >= IDLE
                && !s
                    .live
                    .as_ref()
                    .is_some_and(|l| l.subscribed.load(Ordering::Relaxed))
            {
                ending.push((id.clone(), "idle"));
            }
        }
        for (id, reason) in ending {
            self.close(&id, reason);
        }
    }
}

/// Runs a session's requests one at a time.
async fn worker(
    mut session: RemoteSession,
    mut requests: mpsc::Receiver<String>,
    mut caller: watch::Receiver<(Caller, Actor)>,
) {
    while let Some(line) = requests.recv().await {
        if caller.has_changed().unwrap_or(false) {
            let (who, actor) = caller.borrow_and_update().clone();
            session.set_caller(who, actor);
        }
        if !session.handle(line.as_bytes()).await {
            return;
        }
    }
}

/// Seals what a session sends and queues it for the socket.
async fn pump(
    id: String,
    mut lines: mpsc::Receiver<Vec<u8>>,
    mut sealer: Option<Sealer>,
    frames: mpsc::Sender<String>,
    closes: mpsc::UnboundedSender<(String, &'static str)>,
) {
    while let Some(line) = lines.recv().await {
        let Some(text) = fit(line) else { continue };
        let body = match &mut sealer {
            Some(sealer) => sealer.seal(&text),
            None => text,
        };
        let frame = json!({ "t": "data", "session": id, "body": body }).to_string();
        match tokio::time::timeout(SEND_WAIT, frames.send(frame)).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) => return,
            Err(_) => {
                let _ = closes.send((id, "too_slow"));
                return;
            }
        }
    }
}

/// A line as one message for the client. A reply too big for a frame becomes an error
/// reply (big files go in chunks: file_download); an event that big is dropped.
fn fit(line: Vec<u8>) -> Option<String> {
    let mut text = String::from_utf8(line).ok()?;
    while text.ends_with('\n') {
        text.pop();
    }
    if text.len() <= MAX_PLAINTEXT {
        return Some(text);
    }
    let value: Value = serde_json::from_str(&text).ok()?;
    if value.get("method").is_some() {
        return None;
    }
    let id = value.get("id")?;
    Some(
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32000,
                "message": "That's too big to send through Raptr Cloud in one go. Big files are read in parts (file_download).",
            },
        })
        .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_urls() {
        assert_eq!(
            engine_url("https://cloud.raptr.dev", "mch_1").unwrap(),
            "wss://cloud.raptr.dev/v1/machines/mch_1/engine"
        );
        assert_eq!(
            engine_url("http://127.0.0.1:8787", "mch_1").unwrap(),
            "ws://127.0.0.1:8787/v1/machines/mch_1/engine"
        );
        assert!(engine_url("ftp://x", "mch_1").is_err());
    }

    #[test]
    fn big_replies_become_errors_and_big_events_are_dropped() {
        let small = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\n".to_vec();
        assert_eq!(
            fit(small).unwrap(),
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}"
        );
        let big = "x".repeat(MAX_PLAINTEXT + 1);
        let reply = json!({ "jsonrpc": "2.0", "id": 7, "result": big }).to_string();
        let fitted: Value = serde_json::from_str(&fit(reply.into_bytes()).unwrap()).unwrap();
        assert_eq!(fitted["id"], 7);
        assert_eq!(fitted["error"]["code"], -32000);
        let event = json!({ "jsonrpc": "2.0", "method": "event", "params": { "line": big } });
        assert!(fit(event.to_string().into_bytes()).is_none());
    }

    /// Revocations compare Cloud's time with the token's `iat` (both Cloud's clock), keep
    /// the latest, and say nothing new when replayed.
    #[test]
    fn revocations_use_clouds_time_and_replays_change_nothing() {
        let mut map = HashMap::new();
        remember(&mut map, "usr_1", 1_000);
        assert!(Revoked::refuses(map.get("usr_1"), 1_000));
        assert!(Revoked::refuses(map.get("usr_1"), 900));
        assert!(!Revoked::refuses(map.get("usr_1"), 1_001));
        // A replay, and an older frame arriving late, don't move it back.
        remember(&mut map, "usr_1", 1_000);
        remember(&mut map, "usr_1", 500);
        assert_eq!(map["usr_1"].at, 1_000);
        remember(&mut map, "usr_1", 2_000);
        assert!(Revoked::refuses(map.get("usr_1"), 1_500));
        // Kept by this computer's clock, however far Cloud's is.
        assert!(map["usr_1"].until >= now() + REVOKED_FOR - 1);
        assert!(!Revoked::refuses(map.get("usr_2"), 0));
    }

    #[test]
    fn backoff_jitters_within_bounds() {
        for _ in 0..50 {
            let wait = jitter(Duration::from_secs(10));
            assert!(wait >= Duration::from_secs(5) && wait <= Duration::from_secs(10));
        }
    }
}

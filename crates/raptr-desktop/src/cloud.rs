//! Raptr Cloud from the desktop app (docs/link-protocol.md). Rust holds what must stay out
//! of the web view: the device token and this computer's P-256 device key, both in
//! `<data>/cloud.toml` (0600). The window reaches Cloud's HTTP API through `cloud_request`
//! (Rust adds the token), signs in with the device authorization flow (RFC 8628: the
//! system browser approves a code), and talks to Cloud machines with the same `rpc` and
//! `subscribe` commands as SSH ones. [`crate::remote`] keeps each machine's bookkeeping
//! (calls waiting for replies, subscribers, states); [`supervise`] here runs a Cloud
//! machine's session: the client socket with a link token, the end-to-end handshake
//! (the engine's hello must be signed by the machine key pinned the first time), sealed
//! JSON-RPC lines, token renewal, pings and reconnects.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use futures_util::{SinkExt as _, StreamExt as _};
use raptr_core::integrations::link::e2e::{self, Channel, ClientHandshake, E2eError};
use raptr_core::integrations::link::{b64d, b64e};
use raptr_core::protocol::{Compat, compatible};
use raptr_core::storage::paths::Paths;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter as _, Manager as _, State};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::engine::RpcFailure;
use crate::remote::{Backoff, ConnState, Remote, Remotes};

pub const DEFAULT_URL: &str = "https://cloud.raptr.dev";
const FILE: &str = "cloud.toml";
/// A WebSocket message, at most (the relay's limit).
const MAX_FRAME: usize = 1024 * 1024;
/// A plaintext message, at most, so it fits a frame once sealed.
const MAX_PLAINTEXT: usize = 768 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// How long the relay and engine may take to open a session and answer the hello.
const OPEN_TIMEOUT: Duration = Duration::from_secs(40);
const PING_EVERY: Duration = Duration::from_secs(30);
const SILENCE: Duration = Duration::from_secs(75);
/// The JSON-RPC id of the `hello` each session sends first (the window's start at 1).
const HELLO_ID: u64 = 0;
/// An upload (a profile picture), at most: Cloud's own limit.
const MAX_UPLOAD: usize = 200 * 1024;
/// What may be uploaded: the picture types Cloud takes.
const UPLOAD_TYPES: [&str; 3] = ["image/webp", "image/png", "image/jpeg"];

/// What a call to the HTTP API carries.
enum Body {
    None,
    Json(Value),
    /// Raw bytes with their content type (an upload).
    Raw(Vec<u8>, &'static str),
}

impl From<Option<Value>> for Body {
    fn from(body: Option<Value>) -> Self {
        body.map_or(Body::None, Body::Json)
    }
}

/// What's kept in `<data>/cloud.toml`.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct Stored {
    /// The Cloud URL, when it isn't the default (self-hosting).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    /// The device token (`rdt_…`), while signed in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device_id: Option<String>,
    /// This computer's P-256 device key (the 32-byte secret, base64url).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    device_key: Option<String>,
    /// Each Cloud machine's Ed25519 key, pinned the first time it was seen.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pins: BTreeMap<String, String>,
}

/// A failed Cloud call, as the TypeScript `CloudError` reads it.
#[derive(Debug, Clone, Serialize)]
pub struct CloudFailure {
    pub status: u16,
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<u64>,
}

impl CloudFailure {
    fn new(status: u16, code: &str, message: impl Into<String>) -> Self {
        CloudFailure {
            status,
            code: code.into(),
            message: message.into(),
            retry_after: None,
        }
    }

    fn network(e: impl std::fmt::Display) -> Self {
        Self::new(0, "network", format!("Couldn't reach Raptr Cloud: {e}"))
    }
}

/// Raptr Cloud for this app: the stored sign-in and the HTTP client.
pub struct Cloud {
    paths: Paths,
    http: reqwest::Client,
    stored: Mutex<Stored>,
    sign_in: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    app: OnceLock<AppHandle>,
}

impl Cloud {
    pub fn new(paths: Paths) -> Self {
        let stored = match std::fs::read_to_string(paths.root().join(FILE)) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|e| {
                tracing::warn!("{FILE} is damaged, so Raptr Cloud starts signed out: {e}");
                Stored::default()
            }),
            Err(_) => Stored::default(),
        };
        let http = reqwest::Client::builder()
            .user_agent(concat!("Raptr/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(30))
            .build()
            .expect("an HTTP client with rustls");
        Cloud {
            paths,
            http,
            stored: Mutex::new(stored),
            sign_in: Mutex::new(None),
            app: OnceLock::new(),
        }
    }

    pub fn set_app(&self, app: AppHandle) {
        let _ = self.app.set(app);
    }

    pub fn url(&self) -> String {
        self.stored
            .lock()
            .unwrap()
            .url
            .clone()
            .unwrap_or_else(|| DEFAULT_URL.into())
    }

    fn save(&self, stored: &Stored) -> Result<(), String> {
        let text = toml::to_string_pretty(stored).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(self.paths.root()).map_err(|e| e.to_string())?;
        raptr_core::storage::store::write_atomic_private(
            &self.paths.root().join(FILE),
            text.as_bytes(),
        )
        .map_err(|e| e.to_string())
    }

    fn update(&self, change: impl FnOnce(&mut Stored)) -> Result<(), String> {
        let mut stored = self.stored.lock().unwrap();
        change(&mut stored);
        self.save(&stored)
    }

    /// This computer's device key, made (and saved) the first time it's needed.
    fn device_key(&self) -> Result<p256::SecretKey, String> {
        let mut stored = self.stored.lock().unwrap();
        if let Some(key) = stored
            .device_key
            .as_deref()
            .and_then(b64d)
            .and_then(|b| p256::SecretKey::from_slice(&b).ok())
        {
            return Ok(key);
        }
        let key = e2e::p256_generate();
        stored.device_key = Some(b64e(&key.to_bytes()));
        self.save(&stored)?;
        Ok(key)
    }

    fn signed_in(&self) -> bool {
        self.stored.lock().unwrap().token.is_some()
    }

    /// One call to the HTTP API, with the device token when signed in.
    pub async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, CloudFailure> {
        self.request_to(None, method, path, body.into()).await
    }

    /// Uploads raw bytes (a picture: WebP, PNG or JPEG, at most 200 KB) with the device
    /// token, as the web app's `fetch` would.
    pub async fn upload(
        &self,
        method: &str,
        path: &str,
        content_type: &str,
        bytes: Vec<u8>,
    ) -> Result<Value, CloudFailure> {
        let Some(&content_type) = UPLOAD_TYPES.iter().find(|t| **t == content_type) else {
            return Err(CloudFailure::new(
                415,
                "unsupported_media_type",
                "A picture must be a WebP, PNG or JPEG image.",
            ));
        };
        if bytes.len() > MAX_UPLOAD {
            return Err(CloudFailure::new(
                413,
                "payload_too_large",
                "That picture is too big (200 KB at most).",
            ));
        }
        self.request_to(None, method, path, Body::Raw(bytes, content_type))
            .await
    }

    /// One call to the HTTP API at `base` (a sign-in in progress keeps the Cloud it
    /// started with, and sends no token), or at the current Cloud with the token.
    async fn request_to(
        &self,
        base: Option<&str>,
        method: &str,
        path: &str,
        body: Body,
    ) -> Result<Value, CloudFailure> {
        if !path.starts_with("/v1/") || path.contains("..") {
            return Err(CloudFailure::new(
                400,
                "bad_request",
                "Not a Raptr Cloud path.",
            ));
        }
        let method = match method {
            "GET" => reqwest::Method::GET,
            "POST" => reqwest::Method::POST,
            "PATCH" => reqwest::Method::PATCH,
            "PUT" => reqwest::Method::PUT,
            "DELETE" => reqwest::Method::DELETE,
            _ => return Err(CloudFailure::new(400, "bad_request", "Not an HTTP method.")),
        };
        let (url, token) = match base {
            Some(base) => (base.to_string(), None),
            None => {
                let stored = self.stored.lock().unwrap();
                (
                    stored.url.clone().unwrap_or_else(|| DEFAULT_URL.into()),
                    stored.token.clone(),
                )
            }
        };
        let mut req = self.http.request(method.clone(), format!("{url}{path}"));
        if method != reqwest::Method::GET {
            req = req.header("X-Raptr", "1");
        }
        if let Some(token) = &token {
            req = req.bearer_auth(token);
        }
        match body {
            Body::None => {}
            Body::Json(body) => req = req.json(&body),
            Body::Raw(bytes, content_type) => {
                req = req
                    .header(reqwest::header::CONTENT_TYPE, content_type)
                    .body(bytes);
            }
        }
        let res = req.send().await.map_err(CloudFailure::network)?;
        let status = res.status();
        let retry_after = res
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok());
        let text = res.text().await.map_err(CloudFailure::network)?;
        let json: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(json);
        }
        // A token Cloud no longer takes (revoked from another device): signed out here too.
        if status == reqwest::StatusCode::UNAUTHORIZED && token.is_some() {
            self.forget_sign_in();
        }
        Err(CloudFailure {
            status: status.as_u16(),
            code: json["error"].as_str().unwrap_or("internal").into(),
            message: json["message"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| format!("Raptr Cloud answered {status}.")),
            retry_after,
        })
    }

    /// Drops the token (signed out or revoked) and tells the window.
    fn forget_sign_in(&self) {
        let was = self.signed_in();
        let _ = self.update(|s| {
            s.token = None;
            s.device_id = None;
        });
        if was && let Some(app) = self.app.get() {
            app.state::<Remotes>().forget_cloud();
            let _ = app.emit("cloud-changed", json!({ "signed_in": false }));
        }
    }

    /// The machine's Ed25519 key: Cloud's answer, checked against the pin.
    async fn machine_key(&self, machine: &str) -> Result<ed25519_dalek::VerifyingKey, Ending> {
        let list = self
            .request("GET", "/v1/machines", None)
            .await
            .map_err(failure_ending)?;
        let key = list
            .as_array()
            .into_iter()
            .flatten()
            .find(|m| m["id"] == machine)
            .and_then(|m| m["public_key"].as_str().map(String::from))
            .ok_or_else(|| {
                Ending::Stop("This machine isn't in your Raptr Cloud account any more.".into())
            })?;
        let pinned = self.stored.lock().unwrap().pins.get(machine).cloned();
        match pinned {
            Some(pin) if pin != key => {
                return Err(Ending::Stop(
                    "This machine's key changed since it was linked, so Raptr didn't connect. \
                     If you linked it again, remove it here and add it back."
                        .into(),
                ));
            }
            Some(_) => {}
            None => {
                let _ = self.update(|s| {
                    s.pins.insert(machine.to_string(), key.clone());
                });
            }
        }
        let raw: [u8; 32] = b64d(&key)
            .and_then(|b| b.try_into().ok())
            .ok_or_else(|| Ending::Stop("Raptr Cloud gave a damaged machine key.".into()))?;
        ed25519_dalek::VerifyingKey::from_bytes(&raw)
            .map_err(|_| Ending::Stop("Raptr Cloud gave a damaged machine key.".into()))
    }
}

/// What a failed Cloud call means for a session.
fn failure_ending(e: CloudFailure) -> Ending {
    match (e.status, e.code.as_str()) {
        (401, _) => Ending::Stop("Sign in to Raptr Cloud again to reach this machine.".into()),
        (404, _) => Ending::Stop("This machine isn't in your Raptr Cloud account any more.".into()),
        (403, _) => Ending::Stop("Your account isn't allowed to use this machine.".into()),
        (_, "device_key_missing") => Ending::Stop(
            "This computer has no encryption key with Raptr Cloud yet. Sign in again.".into(),
        ),
        _ => Ending::Retry {
            why: e.message,
            away: false,
            uptime: Duration::ZERO,
        },
    }
}

/// How a session ended.
#[derive(Debug)]
enum Ending {
    /// It won't work by trying again (signed out, unlinked, a key that changed).
    Stop(String),
    /// Try again after the backoff. `away`: Cloud says the engine isn't connected.
    Retry {
        why: String,
        away: bool,
        uptime: Duration,
    },
    /// Nobody was using it: closed until something asks again.
    Idle,
    /// The machine was forgotten.
    Gone,
}

/// A close code and reason from the relay, as an ending (docs/link-protocol.md).
fn close_ending(code: u16, reason: &str, uptime: Duration) -> Ending {
    let stop = |why: &str| Ending::Stop(why.into());
    match (code, reason) {
        (4003, _) | (_, "revoked") => stop("This computer was signed out of Raptr Cloud."),
        (4004, _) => stop("This machine was unlinked from Raptr Cloud."),
        (_, "forbidden") => stop("Your account isn't allowed to use this machine."),
        (_, "e2e_required") => stop("The machine refused the session because it wasn't encrypted."),
        (_, "idle") => Ending::Idle,
        (4010, _) | (_, "offline") => Ending::Retry {
            why: "The machine isn't connected to Raptr Cloud right now.".into(),
            away: true,
            uptime,
        },
        (4008, _) | (_, "too_many_sessions") => Ending::Retry {
            why: "Too many sessions are open to this machine.".into(),
            away: false,
            uptime,
        },
        (_, "token_expired") => Ending::Retry {
            why: "The session ran out.".into(),
            away: false,
            uptime,
        },
        _ => Ending::Retry {
            why: "The connection dropped.".into(),
            away: false,
            uptime,
        },
    }
}

/// `wss://<cloud>/v1/machines/<id>/session`.
fn session_url(cloud_url: &str, machine: &str) -> Result<String, String> {
    let rest = cloud_url
        .strip_prefix("https://")
        .map(|r| format!("wss://{r}"))
        .or_else(|| {
            cloud_url
                .strip_prefix("http://")
                .map(|r| format!("ws://{r}"))
        })
        .ok_or_else(|| format!("{cloud_url:?} isn't a Raptr Cloud address"))?;
    let machine: String = machine
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    Ok(format!("{rest}/v1/machines/{machine}/session"))
}

// The machines' sessions -----------------------------------------------------------------

/// Keeps one Cloud machine's session while it's wanted, as `remote::supervise` does for
/// SSH: connects, serves until it drops, waits (longer each time, or until Reconnect),
/// and connects again; stops trying after a failure that won't fix itself.
pub(crate) async fn supervise(r: Arc<Remote>, cloud: Arc<Cloud>, app: Option<AppHandle>) {
    let app = app.as_ref();
    let mut backoff = Backoff::new();
    let mut ever_up = false;
    loop {
        // Between tries, the last reason stays on show.
        let showing = r.state.lock().unwrap().clone();
        if !matches!(
            showing,
            ConnState::Reconnecting { .. } | ConnState::Offline { .. }
        ) {
            r.set_state(
                if ever_up {
                    ConnState::Reconnecting { reason: None }
                } else {
                    ConnState::Connecting
                },
                app,
            );
        }
        let ending = if cloud.signed_in() {
            session(&r, &cloud, app, &mut ever_up).await
        } else {
            Ending::Stop("Sign in to Raptr Cloud to reach this machine.".into())
        };
        let wait = match ending {
            Ending::Gone => return,
            Ending::Idle => {
                tracing::info!("closed the idle Raptr Cloud session to {}", r.id);
                break;
            }
            Ending::Stop(why) => {
                r.fail_pending(&why);
                r.set_state(ConnState::Offline { reason: why }, app);
                // Only Reconnect (or signing in again) tries again.
                tokio::select! {
                    _ = r.wake.notified() => continue,
                    _ = r.stop.notified() => return,
                }
            }
            Ending::Retry { why, away, uptime } => {
                r.fail_pending(&why);
                let wait = if uptime > Duration::ZERO {
                    backoff.dropped(uptime)
                } else {
                    backoff.failed()
                };
                if r.idle() {
                    break;
                }
                r.set_state(
                    if away || wait > Duration::from_secs(8) {
                        ConnState::Offline { reason: why }
                    } else {
                        ConnState::Reconnecting { reason: Some(why) }
                    },
                    app,
                );
                wait
            }
        };
        tokio::select! {
            _ = tokio::time::sleep(jitter(wait)) => {}
            _ = r.wake.notified() => {}
            _ = r.stop.notified() => return,
        }
    }
    if let Some(app) = app {
        app.state::<Remotes>().drop_idle(&r);
    }
}

/// Between 80% and 120% of `wait`.
fn jitter(wait: Duration) -> Duration {
    let mut byte = [0u8; 1];
    let _ = getrandom::fill(&mut byte);
    wait.mul_f64(0.8 + f64::from(byte[0]) / 637.5)
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// The next JSON frame, or how the socket closed.
async fn next_frame(socket: &mut Socket) -> Result<Value, (u16, String)> {
    loop {
        match socket.next().await {
            Some(Ok(Message::Text(text))) => {
                if let Ok(frame) = serde_json::from_str(&text) {
                    return Ok(frame);
                }
            }
            Some(Ok(Message::Close(frame))) => {
                return Err(frame
                    .map(|f| (u16::from(f.code), f.reason.to_string()))
                    .unwrap_or((1005, String::new())));
            }
            Some(Ok(_)) => {}
            Some(Err(e)) => return Err((1006, e.to_string())),
            None => return Err((1006, String::new())),
        }
    }
}

/// The next frame within `limit`, ending the session on a close or timeout.
async fn expect_frame(socket: &mut Socket, limit: Duration) -> Result<Value, Ending> {
    match tokio::time::timeout(limit, next_frame(socket)).await {
        Ok(Ok(frame)) => Ok(frame),
        Ok(Err((code, reason))) => Err(close_ending(code, &reason, Duration::ZERO)),
        Err(_) => Err(Ending::Retry {
            why: "The machine didn't answer.".into(),
            away: false,
            uptime: Duration::ZERO,
        }),
    }
}

async fn send(socket: &mut Socket, frame: Value) -> Result<(), Ending> {
    socket
        .send(Message::text(frame.to_string()))
        .await
        .map_err(|e| Ending::Retry {
            why: e.to_string(),
            away: false,
            uptime: Duration::ZERO,
        })
}

/// One session: open, handshake, then serve until it ends.
async fn session(
    r: &Arc<Remote>,
    cloud: &Arc<Cloud>,
    app: Option<&AppHandle>,
    ever_up: &mut bool,
) -> Ending {
    let token = match cloud
        .request(
            "POST",
            &format!("/v1/machines/{}/token", r.id),
            Some(json!({})),
        )
        .await
    {
        Ok(t) => t,
        Err(e) => return failure_ending(e),
    };
    let Some(token_text) = token["token"].as_str().map(String::from) else {
        return Ending::Retry {
            why: "Raptr Cloud didn't give a token.".into(),
            away: false,
            uptime: Duration::ZERO,
        };
    };
    let lifetime = token["expires_in"].as_u64().unwrap_or(600);
    let machine_key = match cloud.machine_key(&r.id).await {
        Ok(k) => k,
        Err(e) => return e,
    };
    let device = match cloud.device_key() {
        Ok(k) => k,
        Err(e) => return Ending::Stop(format!("Couldn't read this computer's key: {e}")),
    };
    let url = match session_url(&cloud.url(), &r.id) {
        Ok(u) => u,
        Err(e) => return Ending::Stop(e),
    };
    let Some(device_token) = cloud.stored.lock().unwrap().token.clone() else {
        return Ending::Stop("Sign in to Raptr Cloud to reach this machine.".into());
    };
    let Ok(mut request) = url.as_str().into_client_request() else {
        return Ending::Stop("Raptr Cloud's address doesn't look right.".into());
    };
    if let Ok(value) = format!("Bearer {device_token}").parse() {
        request.headers_mut().insert("Authorization", value);
    }
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME + 64 * 1024))
        .max_frame_size(Some(MAX_FRAME + 64 * 1024));
    let connecting = tokio_tungstenite::connect_async_tls_with_config(
        request,
        Some(config),
        true,
        Some(tokio_tungstenite::Connector::Rustls(
            raptr_core::integrations::link::tls(),
        )),
    );
    let mut socket = match tokio::time::timeout(CONNECT_TIMEOUT, connecting).await {
        Ok(Ok((socket, _))) => socket,
        Ok(Err(e)) => {
            return match e {
                tokio_tungstenite::tungstenite::Error::Http(res) if res.status() == 401 => {
                    cloud.forget_sign_in();
                    Ending::Stop("Sign in to Raptr Cloud again to reach this machine.".into())
                }
                tokio_tungstenite::tungstenite::Error::Http(res) if res.status() == 404 => {
                    Ending::Stop("This machine isn't in your Raptr Cloud account any more.".into())
                }
                e => Ending::Retry {
                    why: format!("Couldn't reach Raptr Cloud: {e}"),
                    away: false,
                    uptime: Duration::ZERO,
                },
            };
        }
        Err(_) => {
            return Ending::Retry {
                why: "Connecting to Raptr Cloud timed out.".into(),
                away: false,
                uptime: Duration::ZERO,
            };
        }
    };

    // Open the session with the link token.
    if let Err(e) = send(&mut socket, json!({ "t": "open", "token": token_text })).await {
        return e;
    }
    let session = loop {
        match expect_frame(&mut socket, OPEN_TIMEOUT).await {
            Ok(f) if f["t"] == "opened" => break f["session"].as_str().unwrap_or("").to_string(),
            Ok(f) if f["t"] == "refused" => {
                let reason = f["reason"].as_str().unwrap_or("refused").to_string();
                return close_ending(4011, &reason, Duration::ZERO);
            }
            Ok(_) => {}
            Err(e) => return e,
        }
    };

    // The end-to-end handshake.
    let handshake = ClientHandshake::new();
    let hello = json!({ "t": "data", "body": handshake.hello().to_string() });
    if let Err(e) = send(&mut socket, hello).await {
        return e;
    }
    let mut channel: Channel = loop {
        match expect_frame(&mut socket, OPEN_TIMEOUT).await {
            Ok(f) if f["t"] == "data" => {
                let reply: Value =
                    serde_json::from_str(f["body"].as_str().unwrap_or("")).unwrap_or(Value::Null);
                match handshake.finish(&reply, &device, &r.id, &machine_key, &session) {
                    Ok(channel) => break channel,
                    Err(E2eError::BadEngineSignature) => {
                        return Ending::Stop(
                            "The machine's identity didn't check out, so Raptr didn't connect. \
                             If you linked it again, remove it and add it back."
                                .into(),
                        );
                    }
                    Err(_) => {
                        return Ending::Retry {
                            why: "The encrypted session didn't start.".into(),
                            away: false,
                            uptime: Duration::ZERO,
                        };
                    }
                }
            }
            Ok(f) if f["t"] == "close" => {
                return close_ending(1000, f["reason"].as_str().unwrap_or(""), Duration::ZERO);
            }
            Ok(_) => {}
            Err(e) => return e,
        }
    };
    *ever_up = true;
    serve(r, cloud, app, socket, &mut channel, lifetime).await
}

/// Serves a session until it ends.
async fn serve(
    r: &Arc<Remote>,
    cloud: &Arc<Cloud>,
    app: Option<&AppHandle>,
    mut socket: Socket,
    channel: &mut Channel,
    lifetime: u64,
) -> Ending {
    let opened = Instant::now();
    let uptime = || opened.elapsed().max(Duration::from_millis(1));
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    *r.outbox.lock().unwrap() = Some(tx);
    *r.asked.lock().unwrap() = None;
    // Connected once the engine says hello (its version decides "needs an update").
    let hello = json!({ "jsonrpc": "2.0", "id": HELLO_ID, "method": "hello", "params": {} });
    let body = channel.seal(&hello.to_string());
    if let Err(e) = send(&mut socket, json!({ "t": "data", "body": body })).await {
        return e;
    }
    r.sync_subscription();

    let (renewed_tx, mut renewed) = mpsc::unbounded_channel::<Result<(String, u64), ()>>();
    let renew_at =
        |life: u64| tokio::time::Instant::now() + Duration::from_secs((life * 4 / 5).max(5));
    let renew = tokio::time::sleep_until(renew_at(lifetime));
    tokio::pin!(renew);
    let mut ping = tokio::time::interval(PING_EVERY);
    ping.tick().await;
    let mut last_frame = Instant::now();
    let ending = loop {
        tokio::select! {
            line = rx.recv() => match line {
                Some(line) => {
                    let text = line.trim_end();
                    if text.len() > MAX_PLAINTEXT {
                        too_big(r, text);
                        continue;
                    }
                    let body = channel.seal(text);
                    if let Err(e) = send(&mut socket, json!({ "t": "data", "body": body })).await {
                        break e;
                    }
                }
                // Reconnect or forget closed the outbox.
                None => break Ending::Retry { why: "It was asked to reconnect.".into(), away: false, uptime: uptime() },
            },
            frame = next_frame(&mut socket) => {
                last_frame = Instant::now();
                let frame = match frame {
                    Ok(frame) => frame,
                    Err((code, reason)) => break close_ending(code, &reason, uptime()),
                };
                match frame["t"].as_str() {
                    Some("data") => {
                        let text = match channel.open(frame["body"].as_str().unwrap_or("")) {
                            Ok(text) => text,
                            Err(_) => break Ending::Retry { why: "A sealed message didn't check out.".into(), away: false, uptime: uptime() },
                        };
                        received(r, app, &text);
                    }
                    Some("close") => {
                        // The socket's close follows; keep the engine's reason.
                        let reason = frame["reason"].as_str().unwrap_or("").to_string();
                        break close_ending(1000, &reason, uptime());
                    }
                    _ => {}
                }
            }
            _ = &mut renew => {
                let cloud = cloud.clone();
                let id = r.id.clone();
                let tx = renewed_tx.clone();
                tauri::async_runtime::spawn(async move {
                    let got = cloud
                        .request("POST", &format!("/v1/machines/{id}/token"), Some(json!({})))
                        .await;
                    let _ = tx.send(match got {
                        Ok(t) => t["token"].as_str().map(|s| (s.to_string(), t["expires_in"].as_u64().unwrap_or(600))).ok_or(()),
                        Err(_) => Err(()),
                    });
                });
                // Asked; the next try (if this fails) is set when the answer comes.
                renew.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(3600));
            }
            got = renewed.recv() => match got {
                Some(Ok((token, life))) => {
                    let body = channel.seal(&json!({ "t": "renew", "token": token }).to_string());
                    if let Err(e) = send(&mut socket, json!({ "t": "data", "body": body })).await {
                        break e;
                    }
                    renew.as_mut().reset(renew_at(life));
                }
                _ => renew.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(30)),
            },
            _ = ping.tick() => {
                if last_frame.elapsed() > SILENCE {
                    break Ending::Retry { why: "The connection went quiet.".into(), away: false, uptime: uptime() };
                }
                if r.idle() {
                    break Ending::Idle;
                }
                if let Err(e) = send(&mut socket, json!({ "t": "ping" })).await {
                    break e;
                }
            }
            _ = r.stop.notified() => break Ending::Gone,
        }
    };
    r.outbox.lock().unwrap().take();
    // Best effort: a socket that's already closed just says no.
    let _ = socket
        .send(Message::text(json!({ "t": "close" }).to_string()))
        .await;
    let _ = socket.close(None).await;
    ending
}

/// One opened message: the session's own hello reply, a control message, or a line for
/// the window.
fn received(r: &Arc<Remote>, app: Option<&AppHandle>, text: &str) {
    if text.starts_with("{\"t\":") {
        return; // `renewed`, and control messages a newer engine adds.
    }
    if let Ok(message) = serde_json::from_str::<Value>(text)
        && message["id"].as_u64() == Some(HELLO_ID)
        && message.get("method").is_none()
    {
        let engine = message["result"]["version"].as_str().unwrap_or("");
        let state = match compatible(env!("CARGO_PKG_VERSION"), engine) {
            Compat::Ok => ConnState::Connected,
            _ => ConnState::UpdateNeeded,
        };
        r.set_state(state, app);
        return;
    }
    r.receive(text);
}

/// A request too big for Raptr Cloud: it fails at once rather than never.
fn too_big(r: &Arc<Remote>, line: &str) {
    if let Some(id) = serde_json::from_str::<Value>(line)
        .ok()
        .and_then(|m| m["id"].as_u64())
    {
        let reply = json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32000, "message": "That's too big to send through Raptr Cloud at once." },
        });
        r.receive(&reply.to_string());
    }
}

// The window's commands --------------------------------------------------------------

/// One call to Raptr Cloud's HTTP API, signed in as this computer.
#[tauri::command]
pub async fn cloud_request(
    cloud: State<'_, Arc<Cloud>>,
    method: String,
    path: String,
    body: Option<Value>,
) -> Result<Value, CloudFailure> {
    cloud.request(&method, &path, body).await
}

/// Uploads raw bytes to Raptr Cloud's HTTP API (a profile picture), signed in as this
/// computer. The body is the bytes themselves (no JSON); the headers say where and what:
/// `Raptr-Method` (PUT unless given), `Raptr-Path` and `Raptr-Content-Type`.
#[tauri::command]
pub async fn cloud_upload(
    cloud: State<'_, Arc<Cloud>>,
    request: tauri::ipc::Request<'_>,
) -> Result<Value, CloudFailure> {
    let header = |name: &str| {
        request
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let method = header("raptr-method").unwrap_or_else(|| "PUT".into());
    let path = header("raptr-path").unwrap_or_default();
    let content_type = header("raptr-content-type").unwrap_or_default();
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(CloudFailure::new(
            400,
            "bad_request",
            "Send the picture's bytes.",
        ));
    };
    let bytes = bytes.clone();
    cloud.upload(&method, &path, &content_type, bytes).await
}

#[tauri::command]
pub fn cloud_url(cloud: State<'_, Arc<Cloud>>) -> String {
    cloud.url()
}

/// Changes the Cloud URL (self-hosting). A different Cloud means signing in again there.
#[tauri::command]
pub fn cloud_set_url(
    cloud: State<'_, Arc<Cloud>>,
    remotes: State<'_, Remotes>,
    url: String,
) -> Result<(), RpcFailure> {
    let url = checked_url(&url)?;
    if url == cloud.url() {
        return Ok(());
    }
    // A sign-in in progress was with the old Cloud: it stops.
    if let Some(task) = cloud.sign_in.lock().unwrap().take() {
        task.abort();
    }
    remotes.forget_cloud();
    cloud
        .update(|s| {
            s.url = (url != DEFAULT_URL).then_some(url);
            s.token = None;
            s.device_id = None;
            s.pins.clear();
        })
        .map_err(RpcFailure::failed)
}

/// A Cloud URL the desktop may use: https, or plain http only for this computer itself
/// (a Cloud under `wrangler dev`), as the engine allows.
fn checked_url(given: &str) -> Result<String, RpcFailure> {
    let given = given.trim();
    if given.is_empty() {
        return Ok(DEFAULT_URL.to_string());
    }
    if given.contains(char::is_whitespace) {
        return Err(RpcFailure::failed(
            "That doesn't look like a web address (https://…).".into(),
        ));
    }
    raptr_core::integrations::link::cloud_url(given).map_err(|_| {
        RpcFailure::failed(
            "Raptr Cloud's address must start with https:// (plain http only for this computer)."
                .into(),
        )
    })
}

#[derive(Serialize)]
pub struct SignInCode {
    user_code: String,
    verification_uri_complete: String,
    expires_in: u64,
}

/// Starts signing in through the system browser: asks Cloud for a code, opens the page
/// that approves it, and polls until it's approved, declined or expired (then tells the
/// window with `cloud-changed`).
#[tauri::command]
pub async fn cloud_sign_in_start(
    app: AppHandle,
    cloud: State<'_, Arc<Cloud>>,
) -> Result<SignInCode, CloudFailure> {
    let key = cloud
        .device_key()
        .map_err(|e| CloudFailure::new(0, "internal", e))?;
    let host = raptr_core::integrations::machines::this_machine().name;
    // The Cloud this sign-in is with, kept even if the address changes meanwhile.
    let base = cloud.url();
    let code = cloud
        .request_to(
            Some(&base),
            "POST",
            "/v1/device/code",
            Body::Json(json!({
                "name": format!("Raptr on {host}"),
                "public_key": e2e::p256_raw(&key.public_key()),
            })),
        )
        .await?;
    let device_code = code["device_code"].as_str().unwrap_or("").to_string();
    let uri = code["verification_uri_complete"]
        .as_str()
        .unwrap_or("")
        .to_string();
    let out = SignInCode {
        user_code: code["user_code"].as_str().unwrap_or("").to_string(),
        verification_uri_complete: uri.clone(),
        expires_in: code["expires_in"].as_u64().unwrap_or(600),
    };
    if uri.starts_with("https://") || uri.starts_with("http://") {
        open_browser(&uri);
    }
    let interval = code["interval"].as_u64().unwrap_or(5).max(1);
    let poller = cloud.inner().clone();
    let task = tauri::async_runtime::spawn(async move {
        let result = poll_sign_in(&poller, &base, &device_code, interval, out_expiry(&code)).await;
        let payload = match &result {
            Ok(()) => json!({ "signed_in": true }),
            Err(e) => json!({ "signed_in": false, "error": e }),
        };
        if result.is_ok() {
            // Machines that stopped for want of a sign-in try again.
            app.state::<Remotes>().wake_cloud();
        }
        let _ = app.emit("cloud-changed", payload);
    });
    if let Some(old) = cloud.sign_in.lock().unwrap().replace(task) {
        old.abort();
    }
    Ok(out)
}

fn out_expiry(code: &Value) -> Instant {
    Instant::now() + Duration::from_secs(code["expires_in"].as_u64().unwrap_or(600))
}

async fn poll_sign_in(
    cloud: &Cloud,
    base: &str,
    device_code: &str,
    mut interval: u64,
    until: Instant,
) -> Result<(), String> {
    loop {
        tokio::time::sleep(Duration::from_secs(interval)).await;
        if Instant::now() > until {
            return Err("The code expired. Start signing in again.".into());
        }
        match cloud
            .request_to(
                Some(base),
                "POST",
                "/v1/device/token",
                Body::Json(json!({ "device_code": device_code })),
            )
            .await
        {
            Ok(r) => {
                let token = r["token"].as_str().unwrap_or("").to_string();
                let device = r["device_id"].as_str().unwrap_or("").to_string();
                if token.is_empty() {
                    return Err("Raptr Cloud didn't give a token.".into());
                }
                // A token for another Cloud than the one now set is never kept.
                if cloud.url() != base {
                    return Err("Raptr Cloud's address changed while signing in.".into());
                }
                return cloud.update(|s| {
                    s.token = Some(token);
                    s.device_id = Some(device);
                });
            }
            Err(e) => match e.code.as_str() {
                "authorization_pending" => {}
                "slow_down" => interval += 5,
                "access_denied" => return Err("Signing in was declined.".into()),
                "expired_token" => return Err("The code expired. Start signing in again.".into()),
                // Offline for a moment: keep polling until the code expires.
                "network" | "rate_limited" | "internal" => interval = (interval * 2).min(30),
                _ => return Err(e.message),
            },
        }
    }
}

#[tauri::command]
pub fn cloud_sign_in_cancel(cloud: State<'_, Arc<Cloud>>) {
    if let Some(task) = cloud.sign_in.lock().unwrap().take() {
        task.abort();
    }
}

/// Signs out: Cloud revokes this computer as a device, and the token and key go.
#[tauri::command]
pub async fn cloud_sign_out(
    cloud: State<'_, Arc<Cloud>>,
    remotes: State<'_, Remotes>,
) -> Result<(), CloudFailure> {
    if cloud.signed_in() {
        match cloud
            .request("POST", "/v1/auth/logout", Some(json!({})))
            .await
        {
            Ok(_) => {}
            // Already signed out there; carry on here.
            Err(e) if e.status == 401 => {}
            Err(e) => return Err(e),
        }
    }
    remotes.forget_cloud();
    cloud
        .update(|s| {
            s.token = None;
            s.device_id = None;
            s.device_key = None;
            s.pins.clear();
        })
        .map_err(|e| CloudFailure::new(0, "internal", e))
}

/// Opens a web page in the system browser.
fn open_browser(url: &str) {
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(url).spawn();
    if let Err(e) = result {
        tracing::warn!("couldn't open the browser: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_urls() {
        assert_eq!(
            session_url("https://cloud.raptr.dev", "mch_abc").unwrap(),
            "wss://cloud.raptr.dev/v1/machines/mch_abc/session"
        );
        assert_eq!(
            session_url("http://localhost:8787", "mch_x/../y").unwrap(),
            "ws://localhost:8787/v1/machines/mch_xy/session"
        );
        assert!(session_url("ftp://x", "m").is_err());
    }

    #[test]
    fn cloud_urls_are_https_or_this_computer() {
        assert_eq!(checked_url("").unwrap(), DEFAULT_URL);
        assert_eq!(
            checked_url(" https://cloud.example.com/ ").unwrap(),
            "https://cloud.example.com"
        );
        assert_eq!(
            checked_url("http://127.0.0.1:8787").unwrap(),
            "http://127.0.0.1:8787"
        );
        assert!(
            checked_url("http://cloud.example.com").is_err(),
            "plain http"
        );
        assert!(checked_url("ftp://x").is_err());
        assert!(checked_url("https://a b").is_err());
    }

    #[test]
    fn closes_read_as_the_web_app_reads_them() {
        assert!(matches!(
            close_ending(4003, "", Duration::ZERO),
            Ending::Stop(_)
        ));
        assert!(matches!(
            close_ending(4004, "", Duration::ZERO),
            Ending::Stop(_)
        ));
        assert!(matches!(
            close_ending(4010, "", Duration::ZERO),
            Ending::Retry { away: true, .. }
        ));
        assert!(matches!(
            close_ending(1000, "idle", Duration::ZERO),
            Ending::Idle
        ));
        assert!(matches!(
            close_ending(1006, "", Duration::ZERO),
            Ending::Retry { away: false, .. }
        ));
    }

    /// One HTTP request, read whole (head and body), answered with `answer`.
    async fn one_request(
        answer: &'static str,
    ) -> (String, tokio::sync::oneshot::Receiver<(String, Vec<u8>)>) {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (tx, rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 8192];
            let (head, body) = loop {
                let n = stream.read(&mut chunk).await.unwrap();
                buf.extend_from_slice(&chunk[..n]);
                if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&buf[..end]).to_string();
                    let length = head
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            k.eq_ignore_ascii_case("content-length")
                                .then(|| v.trim().parse::<usize>().ok())?
                        })
                        .unwrap_or(0);
                    while buf.len() < end + 4 + length {
                        let n = stream.read(&mut chunk).await.unwrap();
                        buf.extend_from_slice(&chunk[..n]);
                    }
                    break (head, buf[end + 4..end + 4 + length].to_vec());
                }
            };
            let reply = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                answer.len()
            );
            stream.write_all(reply.as_bytes()).await.unwrap();
            let _ = tx.send((head, body));
        });
        (url, rx)
    }

    #[tokio::test]
    async fn a_picture_is_uploaded_as_raw_bytes_with_the_token() {
        let dir = tempfile::tempdir().unwrap();
        let cloud = Cloud::new(Paths::at(dir.path().to_path_buf()));
        let (url, got) = one_request(r#"{"avatar_url":"https://x/v1/avatars/usr_1?v=1"}"#).await;
        cloud
            .update(|s| {
                s.url = Some(url);
                s.token = Some("rdt_test".into());
            })
            .unwrap();
        let bytes = b"RIFF\0\0\0\0WEBPVP8 picture".to_vec();
        let r = cloud
            .upload("PUT", "/v1/me/avatar", "image/webp", bytes.clone())
            .await
            .unwrap();
        assert_eq!(r["avatar_url"], "https://x/v1/avatars/usr_1?v=1");
        let (head, body) = got.await.unwrap();
        let head = head.to_ascii_lowercase();
        assert!(head.starts_with("put /v1/me/avatar "), "{head}");
        assert!(head.contains("content-type: image/webp"), "{head}");
        assert!(head.contains("authorization: bearer rdt_test"), "{head}");
        assert!(head.contains("x-raptr: 1"), "{head}");
        assert_eq!(body, bytes);
    }

    #[tokio::test]
    async fn only_small_pictures_are_uploaded() {
        let dir = tempfile::tempdir().unwrap();
        let cloud = Cloud::new(Paths::at(dir.path().to_path_buf()));
        let e = cloud
            .upload("PUT", "/v1/me/avatar", "image/gif", vec![1])
            .await
            .unwrap_err();
        assert_eq!(e.code, "unsupported_media_type");
        let e = cloud
            .upload("PUT", "/v1/me/avatar", "image/png", vec![0; MAX_UPLOAD + 1])
            .await
            .unwrap_err();
        assert_eq!(e.code, "payload_too_large");
        let e = cloud
            .upload(
                "PUT",
                "https://elsewhere/v1/me/avatar",
                "image/png",
                vec![1],
            )
            .await
            .unwrap_err();
        assert_eq!(e.code, "bad_request");
    }

    #[test]
    fn the_sign_in_is_kept_private_in_the_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        let cloud = Cloud::new(paths.clone());
        let key = cloud.device_key().unwrap();
        cloud
            .update(|s| {
                s.token = Some("rdt_secret".into());
                s.device_id = Some("dev_1".into());
            })
            .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let file = dir.path().join(FILE);
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        // Read back by a new app: the same key and token.
        let again = Cloud::new(paths);
        assert!(again.signed_in());
        assert_eq!(again.device_key().unwrap().to_bytes(), key.to_bytes());
        assert_eq!(again.url(), DEFAULT_URL);
    }

    // A session end to end, against an in-process Cloud: HTTP for the token and the
    // machines list, and the relay socket with an engine behind it that runs the real
    // handshake (raptr-core's engine side) and answers JSON-RPC.

    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    const MACHINE: &str = "mch_test";

    /// Serves the fake Cloud on a free port; returns its URL.
    async fn fake_cloud(machine_key: ed25519_dalek::SigningKey, device_pub: String) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let key = machine_key.clone();
                let device = device_pub.clone();
                tokio::spawn(async move { answer(stream, key, device).await });
            }
        });
        url
    }

    async fn answer(
        mut stream: tokio::net::TcpStream,
        key: ed25519_dalek::SigningKey,
        device_pub: String,
    ) {
        let mut buf = vec![0u8; 8192];
        let head = loop {
            let n = stream.peek(&mut buf).await.unwrap();
            let text = String::from_utf8_lossy(&buf[..n]).to_string();
            if text.contains("\r\n\r\n") {
                break text;
            }
            tokio::task::yield_now().await;
        };
        let lower = head.to_ascii_lowercase();
        if lower.contains("upgrade: websocket") {
            assert!(
                lower.contains("authorization: bearer rdt_test"),
                "the token rides along"
            );
            let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            return engine(ws, key, device_pub).await;
        }
        let end = head.find("\r\n\r\n").unwrap() + 4;
        let length: usize = lower
            .lines()
            .find_map(|l| l.strip_prefix("content-length:"))
            .map(|v| v.trim().parse().unwrap())
            .unwrap_or(0);
        let mut request = vec![0u8; end + length];
        stream.read_exact(&mut request).await.unwrap();
        let line = head.lines().next().unwrap_or("");
        let body = if line.starts_with(&format!("POST /v1/machines/{MACHINE}/token")) {
            json!({ "token": "link-token", "expires_in": 600 })
        } else if line.starts_with("POST /v1/device/token") {
            json!({ "token": "rdt_new", "device_id": "dev_new" })
        } else if line.starts_with("GET /v1/machines ") {
            json!([{ "id": MACHINE, "public_key": b64e(key.verifying_key().as_bytes()) }])
        } else {
            json!({ "error": "not_found" })
        };
        let text = body.to_string();
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
            text.len()
        );
        stream.write_all(reply.as_bytes()).await.unwrap();
    }

    /// The relay and the engine in one: opens the session, answers the hello, then
    /// JSON-RPC (sealed).
    async fn engine(
        mut ws: tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
        key: ed25519_dalek::SigningKey,
        device_pub: String,
    ) {
        let mut channel: Option<Channel> = None;
        while let Some(Ok(Message::Text(text))) = ws.next().await {
            let frame: Value = serde_json::from_str(&text).unwrap();
            let reply = match frame["t"].as_str() {
                Some("open") => {
                    assert_eq!(frame["token"], "link-token");
                    json!({ "t": "opened", "session": "ses_1" })
                }
                Some("data") if channel.is_none() => {
                    let hello: Value =
                        serde_json::from_str(frame["body"].as_str().unwrap()).unwrap();
                    let accepted = e2e::engine_accept(
                        hello["epk"].as_str().unwrap(),
                        &device_pub,
                        MACHINE,
                        "ses_1",
                        &key,
                        None,
                    )
                    .unwrap();
                    channel = Some(accepted.channel);
                    json!({ "t": "data", "body": accepted.reply.to_string() })
                }
                Some("data") => {
                    let ch = channel.as_mut().unwrap();
                    let line = ch.open(frame["body"].as_str().unwrap()).unwrap();
                    let call: Value = serde_json::from_str(&line).unwrap();
                    let result = match call["method"].as_str() {
                        Some("hello") => json!({ "version": env!("CARGO_PKG_VERSION") }),
                        Some("list_servers") => json!([{ "id": "smp" }]),
                        _ => json!({}),
                    };
                    let out = json!({ "jsonrpc": "2.0", "id": call["id"], "result": result });
                    json!({ "t": "data", "body": ch.seal(&out.to_string()) })
                }
                Some("ping") => json!({ "t": "pong" }),
                _ => continue,
            };
            if ws.send(Message::text(reply.to_string())).await.is_err() {
                return;
            }
        }
    }

    async fn signed_in(
        dir: &std::path::Path,
        machine_key: &ed25519_dalek::SigningKey,
    ) -> Arc<Cloud> {
        let cloud = Arc::new(Cloud::new(Paths::at(dir.to_path_buf())));
        let device = cloud.device_key().unwrap();
        let url = fake_cloud(machine_key.clone(), e2e::p256_raw(&device.public_key())).await;
        cloud
            .update(|s| {
                s.url = Some(url);
                s.token = Some("rdt_test".into());
            })
            .unwrap();
        cloud
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_session_runs_end_to_end_encrypted() {
        let dir = tempfile::tempdir().unwrap();
        let machine_key = ed25519_dalek::SigningKey::from_bytes(&[7u8; 32]);
        let cloud = signed_in(dir.path(), &machine_key).await;
        let remotes = Remotes::new(Paths::at(dir.path().to_path_buf()), cloud.clone());
        let servers = remotes
            .call(MACHINE, "list_servers", json!({}))
            .await
            .unwrap();
        assert_eq!(servers, json!([{ "id": "smp" }]));
        // The machine's key is pinned now.
        assert!(cloud.stored.lock().unwrap().pins.contains_key(MACHINE));
        remotes.forget(MACHINE);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_machine_whose_key_changed_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let machine_key = ed25519_dalek::SigningKey::from_bytes(&[7u8; 32]);
        let cloud = signed_in(dir.path(), &machine_key).await;
        // Pinned to another key earlier: Cloud now hands out a different one.
        let other = ed25519_dalek::SigningKey::from_bytes(&[9u8; 32]);
        cloud
            .update(|s| {
                s.pins
                    .insert(MACHINE.into(), b64e(other.verifying_key().as_bytes()));
            })
            .unwrap();
        let remotes = Remotes::new(Paths::at(dir.path().to_path_buf()), cloud);
        let err = remotes
            .call(MACHINE, "list_servers", json!({}))
            .await
            .unwrap_err();
        assert!(err.message.contains("key changed"), "{}", err.message);
        remotes.forget(MACHINE);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_sign_in_keeps_its_cloud_and_drops_a_token_for_another() {
        let dir = tempfile::tempdir().unwrap();
        let machine_key = ed25519_dalek::SigningKey::from_bytes(&[7u8; 32]);
        let cloud = signed_in(dir.path(), &machine_key).await;
        cloud.update(|s| s.token = None).unwrap();
        let base = cloud.url();
        let until = Instant::now() + Duration::from_secs(30);
        // Signed in at the Cloud the sign-in started with.
        poll_sign_in(&cloud, &base, "rdc_x", 1, until)
            .await
            .unwrap();
        assert_eq!(
            cloud.stored.lock().unwrap().token.as_deref(),
            Some("rdt_new")
        );
        // The address changed meanwhile: that Cloud's token isn't kept.
        cloud
            .update(|s| {
                s.token = None;
                s.url = Some("https://elsewhere.example".into());
            })
            .unwrap();
        let err = poll_sign_in(&cloud, &base, "rdc_x", 1, until)
            .await
            .unwrap_err();
        assert!(err.contains("changed"), "{err}");
        assert!(cloud.stored.lock().unwrap().token.is_none());
    }
}

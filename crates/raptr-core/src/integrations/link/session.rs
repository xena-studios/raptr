//! A client's session with a machine through Raptr Cloud, signed in with an API token
//! (`rat_<id>.<secret>.<key>`, a service account's): what `raptr mcp --cloud` uses.
//!
//! It goes as docs/link-protocol.md says for any client: find the machine
//! (`GET /v1/machines`), get a link token (`POST /v1/machines/:id/token`), open the
//! session socket with the token's `Authorization: Bearer rat_<id>.<secret>`, `open`, then
//! the end-to-end handshake with the token's own key (`<key>`, the private half of the
//! device key Cloud registered for it), checking the engine's hello against the machine's
//! `public_key`. After that every message is sealed, and the link token is renewed at 80%
//! of its life.
//!
//! [`BlockingSession`] wraps it for blocking callers (the control [`Client`]), on a thread
//! of its own.
//!
//! [`Client`]: crate::integrations::control::Client

use std::time::Duration;

use ed25519_dalek::VerifyingKey;
use futures_util::{SinkExt as _, StreamExt as _};
use p256::SecretKey;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use super::client::{MAX_FRAME, MAX_PLAINTEXT, tls};
use super::e2e::{Channel, ClientHandshake, E2eError};
use super::{CloudError, b64d, http};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// How long Cloud and the engine get to answer `open` and the hello.
const OPEN_TIMEOUT: Duration = Duration::from_secs(40);
const PING_EVERY: Duration = Duration::from_secs(30);
/// Nothing at all for this long (pongs included): the session is dead.
const SILENCE: Duration = Duration::from_secs(75);

/// What to say when Cloud no longer takes the token.
const TOKEN_REFUSED: &str = "Raptr Cloud didn't accept this API token: it may have been \
    revoked or have expired. Make a new one in Raptr Cloud (Organisations, Service accounts).";

// The token ------------------------------------------------------------------------------

/// An API token: `rat_<id>.<secret>.<key>`. Only `rat_<id>.<secret>` is ever sent; the
/// key (a P-256 private scalar) stays here, for the end-to-end handshake.
pub struct ApiToken {
    id: String,
    secret: String,
    key: SecretKey,
}

impl std::fmt::Debug for ApiToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ApiToken({})", self.id)
    }
}

impl ApiToken {
    pub fn parse(text: &str) -> Result<ApiToken, String> {
        let bad = || {
            "That isn't a Raptr API token (rat_…, three parts with dots). Copy it again from \
             Raptr Cloud (Organisations, Service accounts)."
                .to_string()
        };
        let text = text.trim();
        let rest = text.strip_prefix("rat_").ok_or_else(bad)?;
        let mut parts = rest.split('.');
        let (Some(id), Some(secret), Some(key), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(bad());
        };
        if id.is_empty() || secret.is_empty() || b64d(secret).is_none() {
            return Err(bad());
        }
        let key = b64d(key)
            .filter(|k| k.len() == 32)
            .and_then(|k| SecretKey::from_slice(&k).ok())
            .ok_or_else(bad)?;
        Ok(ApiToken {
            id: id.to_string(),
            secret: secret.to_string(),
            key,
        })
    }

    /// The token's id (`apt_…`).
    pub fn id(&self) -> &str {
        &self.id
    }

    /// What goes in `Authorization: Bearer`: the id and secret, never the key.
    pub fn bearer(&self) -> String {
        format!("rat_{}.{}", self.id, self.secret)
    }
}

// Cloud's HTTP API -----------------------------------------------------------------------

/// A machine the token can reach, from `GET /v1/machines`.
#[derive(Debug, Clone)]
pub struct Machine {
    pub id: String,
    pub name: String,
    /// Its Ed25519 key (base64url), which signs its end-to-end hello.
    pub public_key: String,
    pub online: bool,
}

async fn api(base: &str, post: bool, path: &str, token: &ApiToken) -> Result<Value, CloudError> {
    let url = format!("{base}{path}");
    let request = if post {
        http().post(url).header("X-Raptr", "1").json(&json!({}))
    } else {
        http().get(url)
    };
    let response = request
        .bearer_auth(token.bearer())
        .send()
        .await
        .map_err(|e| CloudError::Network(e.without_url().to_string()))?;
    let status = response.status();
    let body: Value = response.json().await.unwrap_or(Value::Null);
    if status.is_success() {
        return Ok(body);
    }
    Err(CloudError::Api {
        status: status.as_u16(),
        code: body["error"].as_str().unwrap_or("").to_string(),
        message: body["message"].as_str().unwrap_or("").to_string(),
        retry_after: None,
    })
}

/// The machines in the token's organisation.
pub async fn machines(base: &str, token: &ApiToken) -> Result<Vec<Machine>, String> {
    let list = api(base, false, "/v1/machines", token)
        .await
        .map_err(|e| match e {
            CloudError::Api { status: 401, .. } => TOKEN_REFUSED.to_string(),
            e => e.to_string(),
        })?;
    Ok(list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            Some(Machine {
                id: m["id"].as_str()?.to_string(),
                name: m["name"].as_str().unwrap_or("").to_string(),
                public_key: m["public_key"].as_str().unwrap_or("").to_string(),
                online: m["online"].as_bool().unwrap_or(false),
            })
        })
        .collect())
}

/// The machine `wanted` names: its id, or its name (any case) when only one has it.
pub fn find(machines: &[Machine], wanted: &str) -> Result<Machine, String> {
    let wanted = wanted.trim();
    if let Some(m) = machines.iter().find(|m| m.id == wanted) {
        return Ok(m.clone());
    }
    let named: Vec<&Machine> = machines
        .iter()
        .filter(|m| m.name.eq_ignore_ascii_case(wanted))
        .collect();
    match named.as_slice() {
        [one] => Ok((*one).clone()),
        [] if machines.is_empty() => Err(format!(
            "No machine called {wanted:?}: this API token's organisation has no machines."
        )),
        [] => Err(format!(
            "No machine called {wanted:?} in this API token's organisation. Its machines: {}.",
            machines
                .iter()
                .map(|m| format!("{} ({})", m.name, m.id))
                .collect::<Vec<_>>()
                .join(", ")
        )),
        _ => Err(format!(
            "Several machines are called {wanted:?}; use its id instead: {}.",
            named
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

fn offline(machine: &Machine) -> String {
    format!(
        "{} isn't connected to Raptr Cloud right now. Is it on, with Raptr running?",
        machine.name
    )
}

/// A link token for `machine` and its lifetime in seconds.
async fn link_token(
    base: &str,
    token: &ApiToken,
    machine: &Machine,
) -> Result<(String, u64), String> {
    let path = format!("/v1/machines/{}/token", machine.id);
    match api(base, true, &path, token).await {
        Ok(t) => {
            let text = t["token"]
                .as_str()
                .ok_or("Raptr Cloud didn't give a token.")?;
            Ok((text.to_string(), t["expires_in"].as_u64().unwrap_or(600)))
        }
        Err(CloudError::Api { status: 401, .. }) => Err(TOKEN_REFUSED.into()),
        Err(CloudError::Api { status: 403, .. }) => Err(format!(
            "This API token isn't allowed to use {}.",
            machine.name
        )),
        Err(CloudError::Api { status: 404, .. }) => Err(format!(
            "{} isn't in this API token's organisation any more.",
            machine.name
        )),
        Err(CloudError::Api { code, .. }) if code == "device_key_missing" => {
            Err("This API token has no encryption key with Raptr Cloud. Make a new one.".into())
        }
        Err(e) => Err(e.to_string()),
    }
}

/// `wss://<cloud>/v1/machines/<id>/session`.
fn session_url(base: &str, machine: &str) -> Result<String, String> {
    let rest = base
        .strip_prefix("https://")
        .map(|r| format!("wss://{r}"))
        .or_else(|| base.strip_prefix("http://").map(|r| format!("ws://{r}")))
        .ok_or_else(|| format!("{base:?} isn't a Raptr Cloud address"))?;
    let machine: String = machine
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    Ok(format!("{rest}/v1/machines/{machine}/session"))
}

// The session ----------------------------------------------------------------------------

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// The next JSON frame, or why the socket ended.
async fn next_frame(socket: &mut Socket) -> Result<Value, String> {
    loop {
        match socket.next().await {
            Some(Ok(Message::Text(text))) => {
                if let Ok(frame) = serde_json::from_str(&text) {
                    return Ok(frame);
                }
            }
            Some(Ok(Message::Close(frame))) => {
                let (code, reason) = frame
                    .map(|f| (u16::from(f.code), f.reason.to_string()))
                    .unwrap_or((1005, String::new()));
                return Err(ended(code, &reason));
            }
            Some(Ok(_)) => {}
            Some(Err(e)) => return Err(format!("the Raptr Cloud connection dropped ({e})")),
            None => return Err("Raptr Cloud closed the connection".into()),
        }
    }
}

/// A close code or reason from the relay or the engine, in words.
fn ended(code: u16, reason: &str) -> String {
    match (code, reason) {
        (4003, _) | (_, "revoked") => "This API token was revoked.".into(),
        (4014, _) | (_, "access_changed") => {
            "This API token's access changed; start it again for its new rights.".into()
        }
        (4004, _) => "The machine was unlinked from Raptr Cloud.".into(),
        (_, "forbidden") => "This API token isn't allowed to use this machine.".into(),
        (4010, _) | (_, "offline") => {
            "The machine isn't connected to Raptr Cloud right now.".into()
        }
        (_, "token_expired") => "The session ran out.".into(),
        (_, "") => format!("Raptr Cloud closed the session ({code})"),
        (_, reason) => format!("the session ended ({reason})"),
    }
}

async fn expect_frame(socket: &mut Socket) -> Result<Value, String> {
    tokio::time::timeout(OPEN_TIMEOUT, next_frame(socket))
        .await
        .map_err(|_| "The machine didn't answer through Raptr Cloud in time.".to_string())?
}

async fn send(socket: &mut Socket, frame: Value) -> Result<(), String> {
    socket
        .send(Message::text(frame.to_string()))
        .await
        .map_err(|e| format!("the Raptr Cloud connection dropped ({e})"))
}

/// An open, end-to-end encrypted session with a machine.
pub struct Session {
    socket: Socket,
    channel: Channel,
    base: String,
    token: ApiToken,
    machine: Machine,
    /// The link token's lifetime, in seconds.
    lifetime: u64,
}

impl Session {
    /// Finds `machine` (an id or a name) and opens a session with it.
    pub async fn open(base: &str, token: ApiToken, machine: &str) -> Result<Session, String> {
        let base = super::cloud_url(base).map_err(|e| e.to_string())?;
        let machine = find(&machines(&base, &token).await?, machine)?;
        if !machine.online {
            return Err(offline(&machine));
        }
        let machine_key: VerifyingKey = b64d(&machine.public_key)
            .and_then(|k| <[u8; 32]>::try_from(k).ok())
            .and_then(|k| VerifyingKey::from_bytes(&k).ok())
            .ok_or("Raptr Cloud gave a damaged machine key.")?;
        let (link_token, lifetime) = link_token(&base, &token, &machine).await?;

        let mut request = session_url(&base, &machine.id)?
            .into_client_request()
            .map_err(|_| "Raptr Cloud's address doesn't look right.".to_string())?;
        if let Ok(value) = format!("Bearer {}", token.bearer()).parse() {
            request.headers_mut().insert("Authorization", value);
        }
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_FRAME + 64 * 1024))
            .max_frame_size(Some(MAX_FRAME + 64 * 1024));
        let connecting = tokio_tungstenite::connect_async_tls_with_config(
            request,
            Some(config),
            true,
            Some(tokio_tungstenite::Connector::Rustls(tls())),
        );
        let mut socket = match tokio::time::timeout(CONNECT_TIMEOUT, connecting).await {
            Ok(Ok((socket, _))) => socket,
            Ok(Err(tokio_tungstenite::tungstenite::Error::Http(res))) => {
                return Err(match res.status().as_u16() {
                    401 => TOKEN_REFUSED.into(),
                    403 => format!("This API token isn't allowed to use {}.", machine.name),
                    404 => format!(
                        "{} isn't in this API token's organisation any more.",
                        machine.name
                    ),
                    status => format!("Raptr Cloud refused the session ({status})."),
                });
            }
            Ok(Err(e)) => return Err(format!("couldn't reach Raptr Cloud: {e}")),
            Err(_) => return Err("Connecting to Raptr Cloud timed out.".into()),
        };

        send(&mut socket, json!({ "t": "open", "token": link_token })).await?;
        let session = loop {
            let f = expect_frame(&mut socket).await?;
            match f["t"].as_str() {
                Some("opened") => break f["session"].as_str().unwrap_or("").to_string(),
                Some("refused") => {
                    return Err(match f["reason"].as_str().unwrap_or("") {
                        "offline" => offline(&machine),
                        reason => ended(4011, reason),
                    });
                }
                _ => {}
            }
        };

        let handshake = ClientHandshake::new();
        send(
            &mut socket,
            json!({ "t": "data", "body": handshake.hello().to_string() }),
        )
        .await?;
        let channel = loop {
            let f = expect_frame(&mut socket).await?;
            match f["t"].as_str() {
                Some("data") => {
                    let reply: Value = serde_json::from_str(f["body"].as_str().unwrap_or(""))
                        .unwrap_or(Value::Null);
                    break handshake
                        .finish(&reply, &token.key, &machine.id, &machine_key, &session)
                        .map_err(|e| match e {
                            E2eError::BadEngineSignature => format!(
                                "{}'s identity didn't check out (its hello wasn't signed by \
                                 its key), so Raptr didn't connect.",
                                machine.name
                            ),
                            e => format!("The encrypted session didn't start ({e})."),
                        })?;
                }
                Some("close") => return Err(ended(1000, f["reason"].as_str().unwrap_or(""))),
                _ => {}
            }
        };
        Ok(Session {
            socket,
            channel,
            base,
            token,
            machine,
            lifetime,
        })
    }

    /// The machine it's with.
    pub fn machine(&self) -> &Machine {
        &self.machine
    }

    /// Sends each line from `requests` and hands each line from the engine to `replies`
    /// (control messages like `renewed` aside), renewing the link token as it goes. Ends
    /// when `requests` closes (`Ok`) or the session does (why). `requests` is borrowed so
    /// the caller can pass on why before senders see it closed.
    pub async fn run(
        mut self,
        requests: &mut mpsc::UnboundedReceiver<String>,
        mut replies: impl FnMut(String) -> bool,
    ) -> Result<(), String> {
        let renew_at =
            |life: u64| tokio::time::Instant::now() + Duration::from_secs((life * 4 / 5).max(5));
        let renew = tokio::time::sleep_until(renew_at(self.lifetime));
        tokio::pin!(renew);
        let mut ping = tokio::time::interval(PING_EVERY);
        ping.tick().await;
        let mut heard = tokio::time::Instant::now();
        let ending = loop {
            tokio::select! {
                line = requests.recv() => match line {
                    Some(line) => {
                        let text = line.trim_end();
                        if text.len() > MAX_PLAINTEXT {
                            break Err("a request too big to send through Raptr Cloud".into());
                        }
                        let body = self.channel.seal(text);
                        if let Err(e) = send(&mut self.socket, json!({ "t": "data", "body": body })).await {
                            break Err(e);
                        }
                    }
                    None => break Ok(()),
                },
                frame = next_frame(&mut self.socket) => {
                    heard = tokio::time::Instant::now();
                    let frame = match frame {
                        Ok(frame) => frame,
                        Err(e) => break Err(e),
                    };
                    match frame["t"].as_str() {
                        Some("data") => match self.channel.open(frame["body"].as_str().unwrap_or("")) {
                            // `renewed`, and control messages a newer engine adds.
                            Ok(text) if text.starts_with("{\"t\":") => {}
                            Ok(text) => {
                                if !replies(text) {
                                    break Ok(());
                                }
                            }
                            Err(e) => break Err(format!("a sealed message didn't check out ({e})")),
                        },
                        Some("close") => break Err(ended(1000, frame["reason"].as_str().unwrap_or(""))),
                        _ => {}
                    }
                }
                _ = &mut renew => match link_token(&self.base, &self.token, &self.machine).await {
                    Ok((token, life)) => {
                        let body = self.channel.seal(&json!({ "t": "renew", "token": token }).to_string());
                        if let Err(e) = send(&mut self.socket, json!({ "t": "data", "body": body })).await {
                            break Err(e);
                        }
                        renew.as_mut().reset(renew_at(life));
                    }
                    // A revoked token ends at expiry; a passing failure tries again soon.
                    Err(_) => renew.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(30)),
                },
                _ = ping.tick() => {
                    if heard.elapsed() > SILENCE {
                        break Err("the Raptr Cloud connection went quiet".into());
                    }
                    if let Err(e) = send(&mut self.socket, json!({ "t": "ping" })).await {
                        break Err(e);
                    }
                }
            }
        };
        let _ = send(&mut self.socket, json!({ "t": "close" })).await;
        let _ = self.socket.close(None).await;
        ending
    }
}

// Blocking -------------------------------------------------------------------------------

/// Why [`BlockingSession::recv`] got no line.
#[derive(Debug)]
pub enum SessionRecv {
    Timeout,
    /// The session ended, and why.
    Closed(String),
}

/// A [`Session`] for blocking code, run on a thread of its own: send lines, receive
/// lines. Dropping it closes the session.
pub struct BlockingSession {
    requests: mpsc::UnboundedSender<String>,
    replies: std::sync::mpsc::Receiver<Result<String, String>>,
    machine: Machine,
    /// Why the session ended, once known.
    ended: std::sync::Mutex<Option<String>>,
}

impl BlockingSession {
    /// Opens a session with `machine` (an id or a name) through the Cloud at `base`.
    pub fn open(base: &str, token: ApiToken, machine: &str) -> Result<BlockingSession, String> {
        let (ready_tx, ready) = std::sync::mpsc::channel();
        let (requests, requests_rx) = mpsc::unbounded_channel();
        let (replies_tx, replies) = std::sync::mpsc::channel();
        let (base, machine) = (base.to_string(), machine.to_string());
        std::thread::Builder::new()
            .name("raptr-cloud-session".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e.to_string()));
                        return;
                    }
                };
                rt.block_on(async move {
                    let session = match Session::open(&base, token, &machine).await {
                        Ok(session) => session,
                        Err(e) => {
                            let _ = ready_tx.send(Err(e));
                            return;
                        }
                    };
                    let _ = ready_tx.send(Ok(session.machine().clone()));
                    let mut requests_rx = requests_rx;
                    let tx = replies_tx.clone();
                    let ended = session
                        .run(&mut requests_rx, move |line| tx.send(Ok(line)).is_ok())
                        .await;
                    // Why it ended goes out before `requests_rx` drops: a send that finds
                    // the session closed always finds the reason waiting.
                    if let Err(why) = ended {
                        let _ = replies_tx.send(Err(why));
                    }
                    drop(requests_rx);
                });
            })
            .map_err(|e| e.to_string())?;
        let machine = ready
            .recv_timeout(CONNECT_TIMEOUT + OPEN_TIMEOUT * 2 + Duration::from_secs(45))
            .map_err(|_| "Raptr Cloud didn't answer in time.".to_string())??;
        Ok(BlockingSession {
            requests,
            replies,
            machine,
            ended: Default::default(),
        })
    }

    pub fn machine(&self) -> &Machine {
        &self.machine
    }

    /// Sends one line (a JSON-RPC request). Once the session has ended, says why.
    pub fn send(&self, line: &str) -> Result<(), String> {
        if let Some(why) = self.why() {
            return Err(why);
        }
        self.requests.send(line.to_string()).map_err(|_| {
            // The session thread queues its reason before it stops taking requests, so
            // it's there to read: replies still unread are moot now.
            while let Ok(reply) = self.replies.try_recv() {
                if let Err(why) = reply {
                    self.remember(&why);
                }
            }
            self.why().unwrap_or_else(|| SESSION_ENDED.into())
        })
    }

    /// The next line from the engine, within `timeout`.
    pub fn recv(&self, timeout: Duration) -> Result<String, SessionRecv> {
        if let Some(why) = self.why() {
            return Err(SessionRecv::Closed(why));
        }
        match self.replies.recv_timeout(timeout) {
            Ok(Ok(line)) => Ok(line),
            Ok(Err(why)) => {
                self.remember(&why);
                Err(SessionRecv::Closed(why))
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(SessionRecv::Timeout),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                Err(SessionRecv::Closed(SESSION_ENDED.into()))
            }
        }
    }

    fn why(&self) -> Option<String> {
        self.ended.lock().ok()?.clone()
    }

    fn remember(&self, why: &str) {
        if let Ok(mut ended) = self.ended.lock() {
            ended.get_or_insert_with(|| why.to_string());
        }
    }
}

/// A session that ended without saying why (its thread went away).
const SESSION_ENDED: &str = "the Raptr Cloud session has ended";

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> String {
        super::super::b64e(&super::super::e2e::p256_generate().to_bytes())
    }

    #[test]
    fn api_tokens_parse_and_only_send_their_id_and_secret() {
        let text = format!("rat_apt_abc.c2VjcmV0.{}", key());
        let token = ApiToken::parse(&format!("  {text}\n")).unwrap();
        assert_eq!(token.id(), "apt_abc");
        assert_eq!(token.bearer(), "rat_apt_abc.c2VjcmV0");
        assert!(!format!("{token:?}").contains("c2VjcmV0"));
        for bad in [
            "",
            "apt_abc.c2VjcmV0.x",
            "rat_apt_abc.c2VjcmV0",
            "rat_apt_abc.c2VjcmV0.short",
            "rat_.c2VjcmV0.AAAA",
            &format!("rat_apt_abc.c2VjcmV0.{}.extra", key()),
            &format!("rat_apt_abc.c2Vj+mV0.{}", key()),
        ] {
            let err = ApiToken::parse(bad).unwrap_err();
            assert!(err.contains("isn't a Raptr API token"), "{bad}: {err}");
        }
    }

    /// A session that ends (a revoked token, say) between two requests: the next send
    /// says why, not just that it's over, and so does everything after.
    #[test]
    fn a_closed_session_says_why_on_the_next_send() {
        let (requests, requests_rx) = mpsc::unbounded_channel();
        let (replies_tx, replies) = std::sync::mpsc::channel();
        let session = BlockingSession {
            requests,
            replies,
            machine: Machine {
                id: "mch_1".into(),
                name: "Box".into(),
                public_key: String::new(),
                online: true,
            },
            ended: Default::default(),
        };
        // What the session thread does as it ends: a late reply, the reason, then it
        // stops taking requests.
        replies_tx.send(Ok("{\"id\":1}".into())).unwrap();
        replies_tx.send(Err(ended(4014, ""))).unwrap();
        drop(requests_rx);
        drop(replies_tx);
        let why = session.send("{}").unwrap_err();
        assert!(why.contains("access changed"), "{why}");
        assert!(session.send("{}").unwrap_err().contains("access changed"));
        match session.recv(Duration::from_millis(10)) {
            Err(SessionRecv::Closed(why)) => assert!(why.contains("access changed"), "{why}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn machines_are_found_by_id_or_name() {
        let m = |id: &str, name: &str| Machine {
            id: id.into(),
            name: name.into(),
            public_key: String::new(),
            online: true,
        };
        let list = [
            m("mch_a", "Box"),
            m("mch_b", "Other"),
            m("mch_c", "twin"),
            m("mch_d", "Twin"),
        ];
        assert_eq!(find(&list, "mch_b").unwrap().id, "mch_b");
        assert_eq!(find(&list, "box").unwrap().id, "mch_a");
        let err = find(&list, "twin").unwrap_err();
        assert!(err.contains("mch_c") && err.contains("mch_d"), "{err}");
        let err = find(&list, "nope").unwrap_err();
        assert!(err.contains("Box (mch_a)"), "{err}");
        assert!(find(&[], "x").unwrap_err().contains("no machines"));
    }

    #[test]
    fn session_urls_and_endings_read_well() {
        assert_eq!(
            session_url("https://cloud.raptr.dev", "mch_1").unwrap(),
            "wss://cloud.raptr.dev/v1/machines/mch_1/session"
        );
        assert_eq!(
            session_url("http://127.0.0.1:8787", "mch/../x").unwrap(),
            "ws://127.0.0.1:8787/v1/machines/mchx/session"
        );
        assert!(ended(4003, "").contains("revoked"));
        assert!(ended(1000, "revoked").contains("revoked"));
        assert!(ended(4014, "").contains("access changed"));
        assert!(ended(4011, "forbidden").contains("isn't allowed"));
        assert!(ended(4010, "").contains("isn't connected"));
    }
}

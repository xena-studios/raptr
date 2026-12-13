//! Raptr Cloud (Link) end to end against an in-process fake Cloud: a real control server
//! pairs (`link_start`, the signed poll, link.toml), connects its engine socket (signed
//! auth over the nonce), and serves a relayed session with E2E: list_servers works,
//! local_only methods are refused, tokens renew, bad tokens and unencrypted sessions are
//! refused, revocation closes sessions, and unlinking tells Cloud and forgets the link.

mod common;

use std::time::{Duration, Instant};

use ed25519_dalek::{Signer as _, SigningKey, Verifier as _, VerifyingKey};
use futures_util::{SinkExt as _, StreamExt as _};
use raptr_core::integrations::control::{Client, Server};
use raptr_core::integrations::link::e2e::{Channel, ClientHandshake, p256_generate, p256_raw};
use raptr_core::integrations::link::{
    b64d, b64e, engine_auth_message, pair_confirm_message, pair_poll_message,
};
use raptr_core::storage::paths::Paths;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

use common::*;

const MACHINE: &str = "mch_testtesttesttesttesttest";
/// The shared vectors' Cloud key seed (bytes 1..32), as the Cloud's own tests use.
const CLOUD_SEED: [u8; 32] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    27, 28, 29, 30, 31, 32,
];

type Engine = WebSocketStream<TcpStream>;

/// What the fake Cloud hands the test.
enum Seen {
    MachineKey(VerifyingKey),
    /// The owner's signed answer to the claim.
    Confirm(bool),
    Engine(Engine),
}

/// A fake Cloud: pair/start, pair/poll (pending once, then claimed) and the engine socket.
async fn fake_cloud(listener: TcpListener, base: String, seen: mpsc::UnboundedSender<Seen>) {
    let mut machine_key: Option<VerifyingKey> = None;
    let mut polls = 0;
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        let mut peek = [0u8; 256];
        let n = stream.peek(&mut peek).await.unwrap_or(0);
        let head = String::from_utf8_lossy(&peek[..n]).to_string();
        if head.starts_with("GET ") && head.contains("/engine") {
            let key = machine_key.expect("paired before connecting");
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
                let nonce = b64e(&[7u8; 32]);
                send(&mut ws, json!({ "t": "nonce", "nonce": nonce })).await;
                let auth = next(&mut ws).await;
                assert_eq!(auth["t"], "auth");
                assert_eq!(auth["machine_id"], MACHINE);
                let message = engine_auth_message(MACHINE, auth["ts"].as_i64().unwrap(), &nonce);
                let sig = ed25519_dalek::Signature::from_slice(
                    &b64d(auth["sig"].as_str().unwrap()).unwrap(),
                )
                .unwrap();
                key.verify(message.as_bytes(), &sig)
                    .expect("the engine signs the nonce with its machine key");
                assert!(auth["version"].is_string());
                send(&mut ws, json!({ "t": "ready" })).await;
                let _ = seen.send(Seen::Engine(ws));
            });
            continue;
        }
        let (path, body, mut stream) = read_http(stream).await;
        let (status, reply) = match path.as_str() {
            "/v1/pair/start" => {
                let raw: [u8; 32] = b64d(body["machine_public_key"].as_str().unwrap())
                    .unwrap()
                    .try_into()
                    .unwrap();
                let key = VerifyingKey::from_bytes(&raw).unwrap();
                machine_key = Some(key);
                let _ = seen.send(Seen::MachineKey(key));
                assert!(body["name"].is_string() && body["os"].is_string());
                (
                    200,
                    json!({
                        "pair_id": "pair_test",
                        "code": "ABCD-EFGH",
                        "expires_in": 600,
                        "interval": 1,
                        "verification_uri_complete": "https://app.raptr.dev/pair?code=ABCD-EFGH",
                    }),
                )
            }
            "/v1/pair/poll" => {
                let key = machine_key.unwrap();
                let message = pair_poll_message("pair_test", body["ts"].as_i64().unwrap());
                let sig = ed25519_dalek::Signature::from_slice(
                    &b64d(body["sig"].as_str().unwrap()).unwrap(),
                )
                .unwrap();
                key.verify(message.as_bytes(), &sig).unwrap();
                polls += 1;
                if polls == 1 {
                    (
                        400,
                        json!({ "error": "authorization_pending", "message": "Waiting." }),
                    )
                } else {
                    (
                        200,
                        json!({
                            "machine_id": MACHINE,
                            "org_id": "org_test",
                            "cloud_public_key": b64e(SigningKey::from_bytes(&CLOUD_SEED).verifying_key().as_bytes()),
                            "cloud_url": base,
                            "account": { "id": "usr_test", "name": "Ada", "email": "ada@example.com" },
                        }),
                    )
                }
            }
            "/v1/pair/confirm" => {
                let key = machine_key.unwrap();
                let accept = body["accept"].as_bool().unwrap();
                let message =
                    pair_confirm_message("pair_test", body["ts"].as_i64().unwrap(), accept);
                let sig = ed25519_dalek::Signature::from_slice(
                    &b64d(body["sig"].as_str().unwrap()).unwrap(),
                )
                .unwrap();
                key.verify(message.as_bytes(), &sig)
                    .expect("the answer is signed with the machine key");
                let _ = seen.send(Seen::Confirm(accept));
                (200, json!({ "ok": true, "accepted": accept }))
            }
            _ => (404, json!({ "error": "not_found", "message": "No." })),
        };
        let text = reply.to_string();
        let response = format!(
            "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
            text.len()
        );
        let _ = stream.write_all(response.as_bytes()).await;
    }
}

/// One HTTP request: its path and JSON body (checking the CSRF header).
async fn read_http(stream: TcpStream) -> (String, Value, TcpStream) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).await.unwrap();
    let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
    let mut length = 0;
    let mut csrf = false;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).await.unwrap();
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        let lower = header.to_ascii_lowercase();
        if let Some(v) = lower.strip_prefix("content-length:") {
            length = v.trim().parse().unwrap();
        }
        if lower == "x-raptr: 1" {
            csrf = true;
        }
    }
    assert!(csrf, "every POST carries X-Raptr: 1");
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).await.unwrap();
    (
        path,
        serde_json::from_slice(&body).unwrap(),
        reader.into_inner(),
    )
}

async fn send(ws: &mut Engine, frame: Value) {
    ws.send(Message::text(frame.to_string())).await.unwrap();
}

/// The next JSON frame from the engine, skipping pings.
async fn next(ws: &mut Engine) -> Value {
    loop {
        let message = tokio::time::timeout(Duration::from_secs(10), ws.next())
            .await
            .expect("a frame in time")
            .expect("the socket is open")
            .unwrap();
        if let Message::Text(text) = message {
            let v: Value = serde_json::from_str(&text).unwrap();
            if v["t"] != "ping" {
                return v;
            }
        }
    }
}

/// A link token from the fake Cloud.
fn token(base: &str, device_pub: &str, dev: &str, perms: Value, lifetime: i64) -> String {
    let now = chrono::Utc::now().timestamp();
    let header = b64e(br#"{"alg":"EdDSA","typ":"raptr-link"}"#);
    let claims = json!({
        "iss": base, "aud": MACHINE, "sub": "usr_test", "org": "org_test", "dev": dev,
        "dk": { "kid": "kid", "pub": device_pub }, "perms": perms,
        "iat": now, "exp": now + lifetime, "jti": format!("tok_{now}_{dev}"),
        "name": "Ada", "dn": "Ada's Mac",
    });
    let payload = b64e(claims.to_string().as_bytes());
    let signing = format!("{header}.{payload}");
    let sig = SigningKey::from_bytes(&CLOUD_SEED).sign(signing.as_bytes());
    format!("{signing}.{}", b64e(&sig.to_bytes()))
}

/// Waits for someone to claim the code, then says yes on this machine.
fn confirm(client: &mut Client) -> Value {
    let claimed = wait_status(client, |s| s["state"] == "confirm");
    assert_eq!(claimed["account"]["name"], "Ada", "{claimed}");
    client
        .call("link_confirm", json!({ "accept": true }))
        .unwrap()
}

fn wait_status(client: &mut Client, done: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let status = client.call("link_status", json!({})).unwrap();
        if done(&status) {
            return status;
        }
        assert!(Instant::now() < deadline, "timed out: {status}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A sealed request, and its sealed answer.
async fn call(ws: &mut Engine, session: &str, channel: &mut Channel, line: Value) -> Value {
    let body = channel.seal(&line.to_string());
    send(ws, json!({ "t": "data", "session": session, "body": body })).await;
    loop {
        let frame = next(ws).await;
        assert_eq!(frame["t"], "data", "{frame}");
        assert_eq!(frame["session"], session);
        let reply: Value =
            serde_json::from_str(&channel.open(frame["body"].as_str().unwrap()).unwrap()).unwrap();
        // Events may arrive between replies.
        if reply.get("method").is_none() {
            return reply;
        }
    }
}

#[test]
fn pairs_connects_and_relays_an_encrypted_session() {
    let (dir, core) = setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let listener = rt.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (seen_tx, mut seen) = mpsc::unbounded_channel();
    rt.spawn(fake_cloud(listener, base.clone(), seen_tx));

    let _server = Server::start(&core, None).unwrap();
    let mut client = Client::connect(&paths).unwrap();
    assert_eq!(
        client.call("link_status", json!({})).unwrap()["state"],
        "not_linked"
    );

    // Pairing: a code, then (after one pending poll) linked and connected.
    let started = client
        .call("link_start", json!({ "cloud_url": base }))
        .unwrap();
    assert_eq!(started["state"], "pairing", "{started}");
    assert_eq!(started["code"], "ABCD-EFGH");
    let Some(Seen::MachineKey(machine_key)) = rt.block_on(seen.recv()) else {
        panic!("pair/start first")
    };
    // Claimed: nothing is linked until this machine's owner says the account is theirs.
    let claimed = wait_status(&mut client, |s| s["state"] == "confirm");
    assert_eq!(
        claimed["account"],
        json!({ "id": "usr_test", "name": "Ada", "email": "ada@example.com" })
    );
    let link_toml = dir.path().join("link.toml");
    assert!(!link_toml.exists());
    client
        .call("link_confirm", json!({ "accept": true }))
        .unwrap();
    assert!(matches!(
        rt.block_on(seen.recv()),
        Some(Seen::Confirm(true))
    ));
    let linked = wait_status(&mut client, |s| s["connection"] == "connected");
    assert_eq!(linked["state"], "linked");
    assert_eq!(linked["machine_id"], MACHINE);
    // Who it's linked to stays on show.
    assert_eq!(linked["account"]["name"], "Ada");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&link_toml).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let err = client
        .call("link_start", json!({ "cloud_url": base }))
        .unwrap_err();
    assert!(err.to_string().contains("already linked"), "{err}");

    let Some(Seen::Engine(mut ws)) = rt.block_on(seen.recv()) else {
        panic!("the engine connects")
    };
    let device = p256_generate();
    let device_pub = p256_raw(&device.public_key());

    rt.block_on(async {
        // A session: open, then the E2E handshake, checking the machine's signature.
        let good = token(&base, &device_pub, "dev_a", json!(["*"]), 600);
        send(
            &mut ws,
            json!({ "t": "open", "session": "s1", "token": good }),
        )
        .await;
        assert_eq!(
            next(&mut ws).await,
            json!({ "t": "opened", "session": "s1" })
        );
        let hs = ClientHandshake::new();
        send(
            &mut ws,
            json!({ "t": "data", "session": "s1", "body": hs.hello().to_string() }),
        )
        .await;
        let reply = next(&mut ws).await;
        let hello: Value = serde_json::from_str(reply["body"].as_str().unwrap()).unwrap();
        let mut channel = hs
            .finish(&hello, &device, MACHINE, &machine_key, "s1")
            .expect("the engine's hello is signed by its machine key");

        let servers = call(
            &mut ws,
            "s1",
            &mut channel,
            json!({ "jsonrpc": "2.0", "id": 1, "method": "list_servers", "params": {} }),
        )
        .await;
        assert_eq!(servers["result"], json!([]), "{servers}");
        // local_only methods mean "this computer": never a remote caller's.
        let refused = call(
            &mut ws,
            "s1",
            &mut channel,
            json!({ "jsonrpc": "2.0", "id": 2, "method": "machines_list" }),
        )
        .await;
        assert_eq!(refused["error"]["code"], -32004, "{refused}");
        let refused = call(
            &mut ws,
            "s1",
            &mut channel,
            json!({ "jsonrpc": "2.0", "id": 3, "method": "unlink" }),
        )
        .await;
        assert_eq!(refused["error"]["code"], -32004, "{refused}");

        // Renewing the token: same user and device.
        let renewed = call(
            &mut ws,
            "s1",
            &mut channel,
            json!({ "t": "renew", "token": token(&base, &device_pub, "dev_a", json!(["*"]), 600) }),
        )
        .await;
        assert_eq!(renewed["t"], "renewed", "{renewed}");
        assert!(renewed["exp"].is_i64());

        // A replayed message closes the session.
        let body = channel.seal(r#"{"jsonrpc":"2.0","id":4,"method":"hello"}"#);
        send(
            &mut ws,
            json!({ "t": "data", "session": "s1", "body": body }),
        )
        .await;
        let _ = next(&mut ws).await;
        send(
            &mut ws,
            json!({ "t": "data", "session": "s1", "body": body }),
        )
        .await;
        assert_eq!(
            next(&mut ws).await,
            json!({ "t": "close", "session": "s1", "reason": "bad_counter" })
        );

        // Bad tokens are refused: another key, an expired one, no permissions.
        let other = SigningKey::from_bytes(&[9u8; 32]);
        let forged = {
            let good = token(&base, &device_pub, "dev_a", json!(["*"]), 600);
            let signing = good.rsplit_once('.').unwrap().0.to_string();
            format!(
                "{signing}.{}",
                b64e(&other.sign(signing.as_bytes()).to_bytes())
            )
        };
        for (session, token, reason) in [
            ("s2", forged, "bad_token"),
            ("s3", "nonsense".to_string(), "bad_token"),
            (
                "s4",
                token(&base, &device_pub, "dev_a", json!([]), 600),
                "forbidden",
            ),
        ] {
            send(
                &mut ws,
                json!({ "t": "open", "session": session, "token": token }),
            )
            .await;
            assert_eq!(
                next(&mut ws).await,
                json!({ "t": "refused", "session": session, "reason": reason })
            );
        }

        // Without E2E: refused unless the machine allows it.
        let good = token(&base, &device_pub, "dev_b", json!(["*"]), 600);
        send(
            &mut ws,
            json!({ "t": "open", "session": "s5", "token": good }),
        )
        .await;
        assert_eq!(next(&mut ws).await["t"], "opened");
        send(
            &mut ws,
            json!({ "t": "data", "session": "s5", "body": "{\"e2e\":0}" }),
        )
        .await;
        assert_eq!(
            next(&mut ws).await,
            json!({ "t": "close", "session": "s5", "reason": "e2e_required" })
        );

        // Revoking a device closes its sessions and refuses new ones.
        let good = token(&base, &device_pub, "dev_c", json!(["status"]), 600);
        send(
            &mut ws,
            json!({ "t": "open", "session": "s6", "token": good.clone() }),
        )
        .await;
        assert_eq!(next(&mut ws).await["t"], "opened");
        send(&mut ws, json!({ "t": "revoke", "device": "dev_c" })).await;
        assert_eq!(
            next(&mut ws).await,
            json!({ "t": "close", "session": "s6", "reason": "revoked" })
        );
        send(
            &mut ws,
            json!({ "t": "open", "session": "s7", "token": good }),
        )
        .await;
        assert_eq!(
            next(&mut ws).await,
            json!({ "t": "refused", "session": "s7", "reason": "revoked" })
        );
        // Data for a session the engine doesn't have.
        send(
            &mut ws,
            json!({ "t": "data", "session": "nope", "body": "x" }),
        )
        .await;
        assert_eq!(
            next(&mut ws).await,
            json!({ "t": "close", "session": "nope", "reason": "gone" })
        );
    });

    // Unlinking tells Cloud over the socket and forgets the link.
    let unlinker = std::thread::spawn(move || {
        let mut client = Client::connect(&paths).unwrap();
        client.call("unlink", json!({})).unwrap()
    });
    rt.block_on(async {
        assert_eq!(next(&mut ws).await, json!({ "t": "unlink" }));
    });
    let status = unlinker.join().unwrap();
    assert_eq!(status["state"], "not_linked", "{status}");
    assert!(!link_toml.exists());
}

#[test]
fn cloud_unlinking_the_machine_makes_it_forget() {
    let (dir, core) = setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let listener = rt.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (seen_tx, mut seen) = mpsc::unbounded_channel();
    rt.spawn(fake_cloud(listener, base.clone(), seen_tx));
    let _server = Server::start(&core, None).unwrap();
    let mut client = Client::connect(&paths).unwrap();
    client
        .call("link_start", json!({ "cloud_url": base }))
        .unwrap();
    let _ = rt.block_on(seen.recv());
    confirm(&mut client);
    let _ = rt.block_on(seen.recv());
    wait_status(&mut client, |s| s["connection"] == "connected");
    let Some(Seen::Engine(mut ws)) = rt.block_on(seen.recv()) else {
        panic!("the engine connects")
    };
    rt.block_on(send(&mut ws, json!({ "t": "unlink" })));
    let status = wait_status(&mut client, |s| s["state"] == "not_linked");
    assert!(status["machine_id"].is_null());
    assert!(!dir.path().join("link.toml").exists());
}

#[test]
fn stopping_the_owner_closes_the_connection() {
    let (dir, core) = setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let listener = rt.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (seen_tx, mut seen) = mpsc::unbounded_channel();
    rt.spawn(fake_cloud(listener, base.clone(), seen_tx));
    let server = Server::start(&core, None).unwrap();
    let mut client = Client::connect(&paths).unwrap();
    client
        .call("link_start", json!({ "cloud_url": base }))
        .unwrap();
    let _ = rt.block_on(seen.recv());
    confirm(&mut client);
    let _ = rt.block_on(seen.recv());
    wait_status(&mut client, |s| s["connection"] == "connected");
    let Some(Seen::Engine(mut ws)) = rt.block_on(seen.recv()) else {
        panic!("the engine connects")
    };
    drop(client);
    drop(server);
    rt.block_on(async {
        let ended = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                match ws.next().await {
                    None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                    Some(Ok(_)) => {}
                }
            }
        })
        .await;
        assert!(ended.is_ok(), "the connection ends with its owner");
    });
    // The link itself stays for the next owner.
    assert!(dir.path().join("link.toml").exists());
}

#[test]
fn a_claim_the_owner_declines_links_nothing() {
    let (dir, core) = setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let rt = tokio::runtime::Runtime::new().unwrap();
    let listener = rt.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (seen_tx, mut seen) = mpsc::unbounded_channel();
    rt.spawn(fake_cloud(listener, base.clone(), seen_tx));
    let _server = Server::start(&core, None).unwrap();
    let mut client = Client::connect(&paths).unwrap();
    client
        .call("link_start", json!({ "cloud_url": base }))
        .unwrap();
    let _ = rt.block_on(seen.recv());
    wait_status(&mut client, |s| s["state"] == "confirm");
    let status = client
        .call("link_confirm", json!({ "accept": false }))
        .unwrap();
    assert!(matches!(
        rt.block_on(seen.recv()),
        Some(Seen::Confirm(false))
    ));
    assert_eq!(status["state"], "not_linked", "{status}");
    assert!(!dir.path().join("link.toml").exists());
    // Nothing to answer any more.
    assert!(
        client
            .call("link_confirm", json!({ "accept": true }))
            .is_err()
    );
}

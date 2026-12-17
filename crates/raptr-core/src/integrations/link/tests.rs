//! Link against the shared test vectors (web/apps/cloud/test/vectors/e2e.json), which the
//! Cloud's own tests check too: tokens, the E2E handshake and messages, and the engine's
//! signatures must match the reference implementation exactly.

use ed25519_dalek::{SigningKey, VerifyingKey};
use p256::SecretKey;
use serde_json::Value;

use super::e2e::{self, ClientHandshake, Role};
use super::token::{self, Expect};
use super::*;
use crate::integrations::control::Perms;

fn vectors() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../web/apps/cloud/test/vectors/e2e.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).expect("the shared vectors")).unwrap()
}

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} in the vectors"))
}

fn ed25519(seed: &str) -> SigningKey {
    SigningKey::from_bytes(&b64d(seed).unwrap().try_into().unwrap())
}

fn ed25519_public(raw: &str) -> VerifyingKey {
    VerifyingKey::from_bytes(&b64d(raw).unwrap().try_into().unwrap()).unwrap()
}

fn p256(jwk: &Value) -> SecretKey {
    SecretKey::from_slice(&b64d(s(jwk, "d")).unwrap()).unwrap()
}

#[test]
fn every_token_case_matches() {
    let v = vectors();
    let t = &v["tokens"];
    let key = ed25519_public(s(&t["cloud_key"], "public"));
    // The seed gives the published key.
    assert_eq!(
        b64e(
            ed25519(s(&t["cloud_key"], "seed"))
                .verifying_key()
                .as_bytes()
        ),
        s(&t["cloud_key"], "public")
    );
    let cases = t["cases"].as_array().unwrap();
    assert!(cases.len() >= 10);
    for case in cases {
        let result = token::verify(
            s(case, "token"),
            &Expect {
                key: &key,
                iss: s(t, "cloud_url"),
                aud: s(t, "machine_id"),
                now: case["now"].as_i64().unwrap(),
            },
        );
        let name = s(case, "name");
        if case["expect"]["ok"] == true {
            let claims = result.unwrap_or_else(|e| panic!("{name}: {e}"));
            let want = &t["claims"];
            assert_eq!(claims.sub, s(want, "sub"), "{name}");
            assert_eq!(claims.dev, s(want, "dev"), "{name}");
            assert_eq!(claims.dk_pub, s(&want["dk"], "pub"), "{name}");
            // What the token itself grants (the array or the object form).
            let payload: Value =
                serde_json::from_slice(&b64d(s(case, "token").split('.').nth(1).unwrap()).unwrap())
                    .unwrap();
            assert_eq!(
                Some(claims.perms.clone()),
                Perms::from_claim(&payload["perms"]),
                "{name}"
            );
            assert_eq!(claims.name, "Ada");
            assert_eq!(claims.dn, "Ada's Mac");
        } else {
            assert_eq!(
                result.map(|_| ()).unwrap_err().code(),
                s(&case["expect"], "error"),
                "{name}"
            );
        }
    }
}

/// A team member's token: the object form of `perms`, and a role.
#[test]
fn the_object_perms_token_matches() {
    let v = vectors();
    let t = &v["tokens"];
    let Some(case) = t.get("object_perms") else {
        return;
    };
    let claims = token::verify(
        s(case, "token"),
        &Expect {
            key: &ed25519_public(s(&t["cloud_key"], "public")),
            iss: s(t, "cloud_url"),
            aud: s(t, "machine_id"),
            now: case["now"].as_i64().unwrap(),
        },
    )
    .unwrap();
    let want = &case["claims"];
    assert_eq!(
        Some(claims.perms.clone()),
        Perms::from_claim(&want["perms"])
    );
    assert_eq!(claims.role.as_deref(), want["role"].as_str());
    use crate::protocol::Permission as P;
    assert_eq!(claims.perms.machine, [P::Status].into_iter().collect());
    assert!(claims.perms.allows_on(P::Power, "smp-1", None));
    assert!(
        claims
            .perms
            .allows_on(P::ConsoleRead, "other", Some("prod"))
    );
    assert!(!claims.perms.allows_on(P::Power, "other", Some("prod")));
    assert!(!claims.perms.protected);
}

#[test]
fn the_e2e_handshake_matches() {
    let v = vectors();
    let e = &v["e2e"];
    let machine_id = s(e, "machine_id");
    let session = s(e, "session");
    let machine_key = ed25519(s(&e["machine_key"], "seed"));
    assert_eq!(
        b64e(machine_key.verifying_key().as_bytes()),
        s(&e["machine_key"], "public")
    );
    let device = p256(&e["device"]);
    assert_eq!(e2e::p256_raw(&device.public_key()), s(&e["device"], "pub"));

    // The engine's side, with the vectors' ephemeral key.
    let accepted = e2e::engine_accept(
        s(&e["client_hello"], "epk"),
        s(&e["device"], "pub"),
        machine_id,
        session,
        &machine_key,
        Some(p256(&e["engine_ephemeral"])),
    )
    .unwrap();
    assert_eq!(accepted.reply, e["engine_hello"]);
    assert_eq!(
        e2e::engine_hello_message(
            machine_id,
            session,
            s(&e["client_hello"], "epk"),
            s(&e["engine_hello"], "epk")
        ),
        s(e, "engine_hello_signed")
    );
    // The salt is the session id's own text (UTF-8).
    assert_eq!(s(&e["hkdf"], "salt"), session);
    assert_eq!(s(&e["hkdf"], "info"), format!("{}{machine_id}", e2e::INFO));
    let z1: [u8; 32] = b64d(s(e, "z1")).unwrap().try_into().unwrap();
    let z2: [u8; 32] = b64d(s(e, "z2")).unwrap().try_into().unwrap();
    assert_eq!(
        b64e(&e2e::derive_key(&z1, &z2, session, machine_id)),
        s(e, "key")
    );

    // The client's side finishes to the same key, checking the engine's signature.
    let client = ClientHandshake::with_ephemeral(p256(&e["client_ephemeral"]));
    assert_eq!(client.hello(), e["client_hello"]);
    let mut channel = client
        .finish(
            &e["engine_hello"],
            &device,
            machine_id,
            &machine_key.verifying_key(),
            session,
        )
        .unwrap();
    // A hello signed for another session is refused.
    assert_eq!(
        client
            .finish(
                &e["engine_hello"],
                &device,
                machine_id,
                &machine_key.verifying_key(),
                "another"
            )
            .err(),
        Some(e2e::E2eError::BadEngineSignature)
    );
    let mut engine = accepted.channel;
    for m in e["messages"].as_array().unwrap() {
        let (body, plaintext) = (s(m, "body"), s(m, "plaintext"));
        if m["dir"] == "client_to_engine" {
            assert_eq!(channel.seal(plaintext), body, "sealing {plaintext}");
            assert_eq!(engine.open(body).unwrap(), plaintext);
        } else {
            assert_eq!(engine.seal(plaintext), body, "sealing {plaintext}");
            assert_eq!(channel.open(body).unwrap(), plaintext);
        }
    }
}

#[test]
fn bad_messages_are_refused_as_the_vectors_say() {
    let v = vectors();
    let e = &v["e2e"];
    let key: [u8; 32] = b64d(s(e, "key")).unwrap().try_into().unwrap();
    let messages = e["messages"].as_array().unwrap();
    for reject in e["rejects"].as_array().unwrap() {
        let receiver = s(reject, "receiver");
        let (role, from) = if receiver == "engine" {
            (Role::Engine, "client_to_engine")
        } else {
            (Role::Client, "engine_to_client")
        };
        let mut channel = e2e::Channel::new(&key, role);
        let expect = reject["expect_counter"].as_u64().unwrap() as usize;
        for m in messages.iter().filter(|m| m["dir"] == from).take(expect) {
            channel.open(s(m, "body")).unwrap();
        }
        assert_eq!(
            channel.open(s(reject, "body")).err().map(|e| e.code()),
            Some(s(reject, "error")),
            "{}",
            s(reject, "why")
        );
    }
}

#[test]
fn bad_hellos_and_keys_are_refused_as_the_vectors_say() {
    let v = vectors();
    let e = &v["e2e"];
    let machine_key = ed25519(s(&e["machine_key"], "seed"));
    let device = p256(&e["device"]);
    let client = ClientHandshake::with_ephemeral(p256(&e["client_ephemeral"]));
    for r in e["hello_rejects"].as_array().unwrap() {
        assert_eq!(
            client
                .finish(
                    &r["hello"],
                    &device,
                    s(e, "machine_id"),
                    &machine_key.verifying_key(),
                    s(e, "session"),
                )
                .err()
                .map(|e| e.code()),
            Some(s(r, "error")),
            "{}",
            s(r, "why")
        );
    }
    let keys = e["bad_keys"].as_array().unwrap();
    assert!(keys.len() >= 4);
    for k in keys {
        let epk = s(k, "epk");
        let why = s(k, "why");
        assert!(
            e2e::engine_accept(epk, s(&e["device"], "pub"), "m", "s", &machine_key, None).is_err(),
            "{why} as the client's key"
        );
        assert!(
            e2e::engine_accept(
                s(&e["client_hello"], "epk"),
                epk,
                "m",
                "s",
                &machine_key,
                None
            )
            .is_err(),
            "{why} as the device key"
        );
        assert!(e2e::p256_public(epk).is_err(), "{why}");
    }
}

#[test]
fn duplicate_keys_are_spotted() {
    use super::token::has_duplicate_keys;
    assert!(!has_duplicate_keys(
        r#"{"a":1,"b":{"a":2},"c":[{"a":3},{"a":4}]}"#
    ));
    assert!(has_duplicate_keys(r#"{"a":1,"a":2}"#));
    assert!(has_duplicate_keys(r#"{"x":{"k":"v","k":"w"}}"#));
    assert!(
        has_duplicate_keys(r#"{"\u0061":1,"a":2}"#),
        "escapes decoded"
    );
    assert!(
        !has_duplicate_keys(r#"{"a":"\"a\":","b":1}"#),
        "quotes inside strings"
    );
}

#[test]
fn engine_signatures_match() {
    let v = vectors();
    let key = ed25519(s(&v["e2e"]["machine_key"], "seed"));
    let auth = &v["engine_auth"];
    let message = engine_auth_message(
        s(auth, "machine_id"),
        auth["ts"].as_i64().unwrap(),
        s(auth, "nonce"),
    );
    assert_eq!(message, s(auth, "message"));
    assert_eq!(sign(&key, &message), s(auth, "sig"));
    let poll = &v["pair_poll"];
    let message = pair_poll_message(s(poll, "pair_id"), poll["ts"].as_i64().unwrap());
    assert_eq!(message, s(poll, "message"));
    assert_eq!(sign(&key, &message), s(poll, "sig"));
}

#[test]
fn base64url_is_strict() {
    assert_eq!(b64d("AQID"), Some(vec![1, 2, 3]));
    assert_eq!(b64d("AQI"), Some(vec![1, 2]));
    assert_eq!(b64d("AQI="), None, "padding");
    assert_eq!(b64d("A+/A"), None, "standard alphabet");
    assert_eq!(b64d("AQJ"), None, "non-zero trailing bits");
    assert_eq!(b64e(&[0xfb, 0xff]), "-_8");
}

#[test]
fn cloud_urls() {
    assert_eq!(
        cloud_url(" https://cloud.raptr.dev/ ").unwrap(),
        "https://cloud.raptr.dev"
    );
    assert_eq!(
        cloud_url("http://127.0.0.1:8787").unwrap(),
        "http://127.0.0.1:8787"
    );
    assert_eq!(cloud_url("http://[::1]:8787").unwrap(), "http://[::1]:8787");
    assert!(cloud_url("http://cloud.raptr.dev").is_err(), "plain http");
    assert!(cloud_url("cloud.raptr.dev").is_err());
}

#[test]
fn only_a_cloud_on_this_computer_is_loopback() {
    assert!(is_loopback("http://127.0.0.1:8787"));
    assert!(is_loopback("http://localhost:8787"));
    assert!(is_loopback("http://[::1]:8787"));
    assert!(!is_loopback("https://cloud.raptr.dev"));
    assert!(!is_loopback("https://localhost.example.com"));
    assert!(!is_loopback("https://127.0.0.1.nip.io"));
}

#[test]
fn link_toml_is_private_and_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    assert!(file::load(&paths).unwrap().is_none());
    let key = file::new_machine_key();
    let link = file::LinkFile {
        cloud_url: "https://cloud.raptr.dev".into(),
        issuer: "https://cloud.raptr.dev".into(),
        machine_id: "mch_1".into(),
        org_id: "org_1".into(),
        cloud_public_key: b64e(file::new_machine_key().verifying_key().as_bytes()),
        machine_key: file::key_text(&key),
        linked_at: 1,
        account: Some(crate::protocol::LinkAccount {
            id: "usr_1".into(),
            name: "Ada".into(),
            email: None,
        }),
    };
    // Debug output (logs, panics) never shows the machine's private key.
    let shown = format!("{link:?}");
    assert!(
        shown.contains("mch_1") && !shown.contains(&link.machine_key),
        "{shown}"
    );
    file::save(&paths, &link).unwrap();
    let loaded = file::load(&paths).unwrap().unwrap();
    assert_eq!(loaded, link);
    assert_eq!(loaded.machine_key().unwrap().to_bytes(), key.to_bytes());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(dir.path().join(file::FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    // A damaged file is an error, never "not linked".
    std::fs::write(dir.path().join(file::FILE), "machine_id = 1").unwrap();
    assert!(file::load(&paths).is_err());
    file::remove(&paths).unwrap();
    file::remove(&paths).unwrap();
    assert!(file::load(&paths).unwrap().is_none());
}

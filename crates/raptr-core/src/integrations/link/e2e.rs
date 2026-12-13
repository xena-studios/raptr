//! End-to-end encryption for Raptr Cloud sessions (docs/link-protocol.md, "End-to-end
//! encryption"): the relay forwards only sealed messages.
//!
//! The handshake is ECDH-ES with two P-256 shared secrets: `Z1` between the two ephemeral
//! keys and `Z2` between the engine's ephemeral key and the device's static key (from the
//! link token), so only the token's device can finish it. The session key is
//! HKDF-SHA256(Z1 || Z2, salt = session id, info = "raptr-link-e2e-v1" + machine id), and
//! messages are AES-256-GCM with a direction byte and a strict per-direction counter as
//! the nonce. The engine signs its hello with the machine key, so clients know they
//! reached the machine.
//!
//! Both sides are here: the engine uses [`engine_accept`]; [`ClientHandshake`] is the
//! client's half (tests, and Rust clients such as the desktop app).

use aes_gcm::aead::{Aead as _, KeyInit as _};
use aes_gcm::{Aes256Gcm, Nonce};
use ed25519_dalek::{Signer as _, SigningKey, Verifier as _, VerifyingKey};
use hkdf::Hkdf;
use p256::{PublicKey, SecretKey};
use sha2::Sha256;

use super::{b64d, b64e};

/// The protocol label: in the HKDF info and the engine's signed hello.
pub const INFO: &str = "raptr-link-e2e-v1";
const DIR_CLIENT_TO_ENGINE: u8 = 0x01;
const DIR_ENGINE_TO_CLIENT: u8 = 0x02;
const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;

/// Why a sealed message (or a handshake) was refused. The names are the protocol's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum E2eError {
    Malformed,
    BadDirection,
    BadCounter,
    BadTag,
    /// A public key that isn't an uncompressed P-256 point.
    BadKey,
    /// The engine's hello isn't signed by the machine's key.
    BadEngineSignature,
}

impl E2eError {
    pub fn code(self) -> &'static str {
        match self {
            E2eError::Malformed => "malformed",
            E2eError::BadDirection => "bad_direction",
            E2eError::BadCounter => "bad_counter",
            E2eError::BadTag => "bad_tag",
            E2eError::BadKey => "bad_key",
            E2eError::BadEngineSignature => "bad_engine_signature",
        }
    }
}

impl std::fmt::Display for E2eError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for E2eError {}

// Keys -------------------------------------------------------------------------------

/// A P-256 public key from its 65-byte uncompressed point, base64url.
pub fn p256_public(raw: &str) -> Result<PublicKey, E2eError> {
    let bytes = b64d(raw).ok_or(E2eError::BadKey)?;
    if bytes.len() != 65 || bytes[0] != 0x04 {
        return Err(E2eError::BadKey);
    }
    PublicKey::from_sec1_bytes(&bytes).map_err(|_| E2eError::BadKey)
}

/// The 65-byte uncompressed point of a P-256 public key, base64url.
pub fn p256_raw(key: &PublicKey) -> String {
    b64e(&key.to_sec1_bytes())
}

/// A fresh P-256 key.
pub fn p256_generate() -> SecretKey {
    loop {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).expect("the system has randomness");
        // Only fails for zero or values past the group order (about 2^-128).
        if let Ok(key) = SecretKey::from_slice(&bytes) {
            return key;
        }
    }
}

/// The x-coordinate of `ours * theirs`.
fn ecdh(ours: &SecretKey, theirs: &PublicKey) -> [u8; 32] {
    let shared = p256::ecdh::diffie_hellman(ours.to_nonzero_scalar(), theirs.as_affine());
    let mut out = [0u8; 32];
    out.copy_from_slice(shared.raw_secret_bytes());
    out
}

/// The session key from the two shared secrets.
pub fn derive_key(z1: &[u8; 32], z2: &[u8; 32], session: &str, machine_id: &str) -> [u8; 32] {
    let mut ikm = [0u8; 64];
    ikm[..32].copy_from_slice(z1);
    ikm[32..].copy_from_slice(z2);
    let hk = Hkdf::<Sha256>::new(Some(session.as_bytes()), &ikm);
    let mut key = [0u8; 32];
    hk.expand(format!("{INFO}{machine_id}").as_bytes(), &mut key)
        .expect("32 bytes is a valid HKDF-SHA256 length");
    key
}

/// What the engine signs in its hello.
pub fn engine_hello_message(
    machine_id: &str,
    session: &str,
    client_epk: &str,
    engine_epk: &str,
) -> String {
    format!("{INFO}\n{machine_id}\n{session}\n{client_epk}\n{engine_epk}")
}

// Handshake --------------------------------------------------------------------------

/// The engine's answer to a client hello: the hello to send back, and the channel.
pub struct Accepted {
    /// `{"e2e":1,"epk":…,"sig":…}`.
    pub reply: serde_json::Value,
    pub channel: Channel,
}

/// Engine: answers a client hello's `epk` for the device whose key (`dk.pub`) is in the
/// session's token. `ephemeral` is for tests; normally a fresh key is made.
pub fn engine_accept(
    client_epk: &str,
    device_pub: &str,
    machine_id: &str,
    session: &str,
    machine_key: &SigningKey,
    ephemeral: Option<SecretKey>,
) -> Result<Accepted, E2eError> {
    let client = p256_public(client_epk)?;
    let device = p256_public(device_pub)?;
    let eph = ephemeral.unwrap_or_else(p256_generate);
    let epk = p256_raw(&eph.public_key());
    let z1 = ecdh(&eph, &client);
    let z2 = ecdh(&eph, &device);
    let key = derive_key(&z1, &z2, session, machine_id);
    let signed = engine_hello_message(machine_id, session, client_epk, &epk);
    let sig = b64e(&machine_key.sign(signed.as_bytes()).to_bytes());
    Ok(Accepted {
        reply: serde_json::json!({ "e2e": 1, "epk": epk, "sig": sig }),
        channel: Channel::new(&key, Role::Engine),
    })
}

/// The client's half of a handshake: send [`ClientHandshake::hello`], then finish with
/// the engine's reply.
pub struct ClientHandshake {
    ephemeral: SecretKey,
}

impl ClientHandshake {
    pub fn new() -> Self {
        Self {
            ephemeral: p256_generate(),
        }
    }

    /// With a given ephemeral key (tests).
    pub fn with_ephemeral(ephemeral: SecretKey) -> Self {
        Self { ephemeral }
    }

    pub fn epk(&self) -> String {
        p256_raw(&self.ephemeral.public_key())
    }

    /// `{"e2e":1,"epk":…}`.
    pub fn hello(&self) -> serde_json::Value {
        serde_json::json!({ "e2e": 1, "epk": self.epk() })
    }

    /// Checks the engine's hello against the machine's key and derives the channel.
    pub fn finish(
        &self,
        reply: &serde_json::Value,
        device: &SecretKey,
        machine_id: &str,
        machine_public_key: &VerifyingKey,
        session: &str,
    ) -> Result<Channel, E2eError> {
        let engine_epk = reply["epk"].as_str().ok_or(E2eError::Malformed)?;
        let sig = reply["sig"]
            .as_str()
            .and_then(b64d)
            .and_then(|s| ed25519_dalek::Signature::from_slice(&s).ok())
            .ok_or(E2eError::BadEngineSignature)?;
        let signed = engine_hello_message(machine_id, session, &self.epk(), engine_epk);
        machine_public_key
            .verify(signed.as_bytes(), &sig)
            .map_err(|_| E2eError::BadEngineSignature)?;
        let engine = p256_public(engine_epk)?;
        let z1 = ecdh(&self.ephemeral, &engine);
        let z2 = ecdh(device, &engine);
        Ok(Channel::new(
            &derive_key(&z1, &z2, session, machine_id),
            Role::Client,
        ))
    }
}

impl Default for ClientHandshake {
    fn default() -> Self {
        Self::new()
    }
}

// Messages ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Client,
    Engine,
}

fn nonce(direction: u8, counter: u64) -> [u8; NONCE_LEN] {
    let mut n = [0u8; NONCE_LEN];
    n[0] = direction;
    n[4..].copy_from_slice(&counter.to_be_bytes());
    n
}

/// Seals outgoing messages, numbering them 0, 1, 2, …
pub struct Sealer {
    cipher: Aes256Gcm,
    direction: u8,
    counter: u64,
}

impl Sealer {
    /// One plaintext message (a JSON-RPC line or a control message) as a `data` body.
    pub fn seal(&mut self, plaintext: &str) -> String {
        let iv = nonce(self.direction, self.counter);
        self.counter += 1;
        let sealed = self
            .cipher
            .encrypt(&Nonce::from(iv), plaintext.as_bytes())
            .expect("AES-GCM seals any message under 64 GiB");
        let mut out = Vec::with_capacity(NONCE_LEN + sealed.len());
        out.extend_from_slice(&iv);
        out.extend_from_slice(&sealed);
        b64e(&out)
    }
}

/// Opens the peer's messages, accepting only the next counter it expects, so replays
/// and reordering fail.
pub struct Opener {
    cipher: Aes256Gcm,
    direction: u8,
    counter: u64,
}

impl Opener {
    pub fn open(&mut self, body: &str) -> Result<String, E2eError> {
        let bytes = b64d(body).ok_or(E2eError::Malformed)?;
        if bytes.len() < NONCE_LEN + TAG_LEN {
            return Err(E2eError::Malformed);
        }
        let (iv, sealed) = bytes.split_at(NONCE_LEN);
        if iv[0] != self.direction {
            return Err(E2eError::BadDirection);
        }
        let counter = u64::from_be_bytes(iv[4..].try_into().expect("8 bytes"));
        if iv[1..4] != [0, 0, 0] || counter != self.counter {
            return Err(E2eError::BadCounter);
        }
        let iv: [u8; NONCE_LEN] = iv.try_into().expect("12 bytes");
        let plain = self
            .cipher
            .decrypt(&Nonce::from(iv), sealed)
            .map_err(|_| E2eError::BadTag)?;
        self.counter += 1;
        String::from_utf8(plain).map_err(|_| E2eError::Malformed)
    }
}

/// Both directions of a session.
pub struct Channel {
    pub sealer: Sealer,
    pub opener: Opener,
}

impl Channel {
    pub fn new(key: &[u8; 32], role: Role) -> Self {
        let cipher = Aes256Gcm::new_from_slice(key).expect("a 32-byte key");
        let (send, recv) = match role {
            Role::Client => (DIR_CLIENT_TO_ENGINE, DIR_ENGINE_TO_CLIENT),
            Role::Engine => (DIR_ENGINE_TO_CLIENT, DIR_CLIENT_TO_ENGINE),
        };
        Self {
            sealer: Sealer {
                cipher: cipher.clone(),
                direction: send,
                counter: 0,
            },
            opener: Opener {
                cipher,
                direction: recv,
                counter: 0,
            },
        }
    }

    pub fn seal(&mut self, plaintext: &str) -> String {
        self.sealer.seal(plaintext)
    }

    pub fn open(&mut self, body: &str) -> Result<String, E2eError> {
        self.opener.open(body)
    }
}

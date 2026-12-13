//! Link tokens: compact JWS (EdDSA) signed with the Cloud key the engine pinned at
//! pairing. The engine is the authority: it checks every token itself, in the order
//! docs/link-protocol.md ("Link tokens") gives, and the first failure is the answer.

use ed25519_dalek::{Signature, Verifier as _, VerifyingKey};
use serde_json::{Map, Value};

use super::b64d;
use crate::integrations::control::Perms;

/// The longest a token may live (`exp - iat`), in seconds.
pub const MAX_LIFETIME: i64 = 600;
/// Allowed clock difference between Cloud and this machine, in seconds.
pub const LEEWAY: i64 = 60;
/// Longer tokens are refused before anything else.
const MAX_LEN: usize = 8192;
const TYP: &str = "raptr-link";

/// Why a token was refused. The names are the protocol's (and the shared vectors').
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenError {
    Malformed,
    BadAlg,
    BadTyp,
    BadSignature,
    BadClaims,
    BadIss,
    BadAud,
    LifetimeTooLong,
    NotYetValid,
    Expired,
}

impl TokenError {
    pub fn code(self) -> &'static str {
        match self {
            TokenError::Malformed => "malformed",
            TokenError::BadAlg => "bad_alg",
            TokenError::BadTyp => "bad_typ",
            TokenError::BadSignature => "bad_signature",
            TokenError::BadClaims => "bad_claims",
            TokenError::BadIss => "bad_iss",
            TokenError::BadAud => "bad_aud",
            TokenError::LifetimeTooLong => "lifetime_too_long",
            TokenError::NotYetValid => "not_yet_valid",
            TokenError::Expired => "expired",
        }
    }
}

impl std::fmt::Display for TokenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for TokenError {}

/// A verified token's claims.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claims {
    pub iss: String,
    pub aud: String,
    /// The user id.
    pub sub: String,
    pub org: String,
    /// The device id.
    pub dev: String,
    /// The device's P-256 key: its RFC 7638 thumbprint and raw point (base64url).
    pub dk_kid: String,
    pub dk_pub: String,
    /// What it may do: the array form (`["*"]` for the owner) or the object form with
    /// per-server and per-group grants.
    pub perms: Perms,
    pub iat: i64,
    pub exp: i64,
    pub jti: String,
    /// The user's display name, for the activity log.
    pub name: String,
    /// The device's name, for the activity log.
    pub dn: String,
    /// The team role, for the activity log (optional).
    pub role: Option<String>,
}

/// What a token is checked against.
pub struct Expect<'a> {
    /// The pinned Cloud key.
    pub key: &'a VerifyingKey,
    /// The pinned Cloud URL (`iss`).
    pub iss: &'a str,
    /// This machine's id (`aud`).
    pub aud: &'a str,
    /// Unix seconds.
    pub now: i64,
}

fn object(part: &str) -> Option<Map<String, Value>> {
    let bytes = b64d(part)?;
    let map = match serde_json::from_slice(&bytes).ok()? {
        Value::Object(map) => map,
        _ => return None,
    };
    // A key twice would read one way here and maybe another elsewhere: refused.
    if has_duplicate_keys(std::str::from_utf8(&bytes).ok()?) {
        return None;
    }
    Some(map)
}

/// Whether any object in a JSON text (already known to parse) names a key twice.
pub(crate) fn has_duplicate_keys(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut stack: Vec<Option<std::collections::HashSet<String>>> = Vec::new();
    let mut expect_key = false;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                let mut j = i + 1;
                while j < bytes.len() && bytes[j] != b'"' {
                    j += if bytes[j] == b'\\' { 2 } else { 1 };
                }
                if expect_key {
                    let Some(raw) = text.get(i..=j) else {
                        return true;
                    };
                    let Ok(key) = serde_json::from_str::<String>(raw) else {
                        return true;
                    };
                    if let Some(Some(keys)) = stack.last_mut()
                        && !keys.insert(key)
                    {
                        return true;
                    }
                    expect_key = false;
                }
                i = j;
            }
            b'{' => {
                stack.push(Some(Default::default()));
                expect_key = true;
            }
            b'[' => {
                stack.push(None);
                expect_key = false;
            }
            b'}' | b']' => {
                stack.pop();
                expect_key = false;
            }
            b',' => expect_key = matches!(stack.last(), Some(Some(_))),
            _ => {}
        }
        i += 1;
    }
    false
}

/// Checks `token` and returns its claims.
pub fn verify(token: &str, expect: &Expect) -> Result<Claims, TokenError> {
    // 1. Shape.
    if token.len() > MAX_LEN {
        return Err(TokenError::Malformed);
    }
    let mut parts = token.split('.');
    let (Some(h), Some(p), Some(s), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(TokenError::Malformed);
    };
    let (Some(header), Some(payload), Some(sig)) = (object(h), object(p), b64d(s)) else {
        return Err(TokenError::Malformed);
    };
    if header.contains_key("crit") {
        return Err(TokenError::Malformed);
    }
    // 2, 3. Algorithm and type, never trusted to pick a key.
    if header.get("alg").and_then(Value::as_str) != Some("EdDSA") {
        return Err(TokenError::BadAlg);
    }
    if header.get("typ").and_then(Value::as_str) != Some(TYP) {
        return Err(TokenError::BadTyp);
    }
    // 4. The signature, with the pinned key.
    let signature = Signature::from_slice(&sig).map_err(|_| TokenError::BadSignature)?;
    let signing_input = &token[..h.len() + 1 + p.len()];
    expect
        .key
        .verify(signing_input.as_bytes(), &signature)
        .map_err(|_| TokenError::BadSignature)?;
    // 5. Every claim, with its type.
    let claims = claims(&payload).ok_or(TokenError::BadClaims)?;
    // 6..10. Issuer, audience and times.
    if claims.iss != expect.iss {
        return Err(TokenError::BadIss);
    }
    if claims.aud != expect.aud {
        return Err(TokenError::BadAud);
    }
    if claims.exp <= claims.iat || claims.exp - claims.iat > MAX_LIFETIME {
        return Err(TokenError::LifetimeTooLong);
    }
    if claims.iat > expect.now + LEEWAY {
        return Err(TokenError::NotYetValid);
    }
    if expect.now >= claims.exp + LEEWAY {
        return Err(TokenError::Expired);
    }
    Ok(claims)
}

/// The claims, when every one is there with its type (ids non-empty; names may be).
fn claims(c: &Map<String, Value>) -> Option<Claims> {
    let id = |name: &str| {
        c.get(name)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let text = |name: &str| c.get(name).and_then(Value::as_str).map(str::to_string);
    let int = |name: &str| {
        c.get(name)
            .and_then(Value::as_i64)
            // JavaScript's safe integers.
            .filter(|n| n.unsigned_abs() < (1 << 53))
    };
    let dk = c.get("dk")?.as_object()?;
    let dk_part = |name: &str| {
        dk.get(name)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let perms = Perms::from_claim(c.get("perms")?)?;
    let role = match c.get("role") {
        None | Some(Value::Null) => None,
        Some(role) => Some(role.as_str()?.to_string()).filter(|r| !r.trim().is_empty()),
    };
    Some(Claims {
        iss: id("iss")?,
        aud: id("aud")?,
        sub: id("sub")?,
        org: id("org")?,
        dev: id("dev")?,
        dk_kid: dk_part("kid")?,
        dk_pub: dk_part("pub")?,
        perms,
        iat: int("iat")?,
        exp: int("exp")?,
        jti: id("jti")?,
        name: text("name")?,
        dn: text("dn")?,
        role,
    })
}

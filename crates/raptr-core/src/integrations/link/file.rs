//! `<data>/link.toml` (0600): this machine's link to Raptr Cloud. The machine's own
//! Ed25519 key and the Cloud key pinned at pairing; deleting the file unlinks.

use ed25519_dalek::{SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};

use crate::storage::paths::Paths;
use crate::{Error, Result};

use super::{b64d, b64e};

pub const FILE: &str = "link.toml";

/// Its `Debug` leaves the machine's private key out.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkFile {
    /// The Cloud this machine dials (`https://cloud.raptr.dev`, or a self-hosted one).
    pub cloud_url: String,
    /// The Cloud's own name for itself, which link tokens carry as `iss` (usually the
    /// same as `cloud_url`).
    pub issuer: String,
    pub machine_id: String,
    pub org_id: String,
    /// The Cloud's Ed25519 public key (base64url), pinned: tokens signed by any other key
    /// are refused until the machine is linked again.
    pub cloud_public_key: String,
    /// This machine's Ed25519 private key (the 32-byte seed, base64url).
    pub machine_key: String,
    /// When it was linked (unix seconds).
    pub linked_at: i64,
    /// The account its owner confirmed linking to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<crate::protocol::LinkAccount>,
}

impl std::fmt::Debug for LinkFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkFile")
            .field("cloud_url", &self.cloud_url)
            .field("issuer", &self.issuer)
            .field("machine_id", &self.machine_id)
            .field("org_id", &self.org_id)
            .field("cloud_public_key", &self.cloud_public_key)
            .field("machine_key", &"‹hidden›")
            .field("linked_at", &self.linked_at)
            .field("account", &self.account)
            .finish()
    }
}

impl LinkFile {
    pub fn machine_key(&self) -> Option<SigningKey> {
        let seed: [u8; 32] = b64d(&self.machine_key)?.try_into().ok()?;
        Some(SigningKey::from_bytes(&seed))
    }

    pub fn cloud_key(&self) -> Option<VerifyingKey> {
        let raw: [u8; 32] = b64d(&self.cloud_public_key)?.try_into().ok()?;
        VerifyingKey::from_bytes(&raw).ok()
    }
}

/// A new machine key.
pub fn new_machine_key() -> SigningKey {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).expect("the system has randomness");
    SigningKey::from_bytes(&seed)
}

/// A machine key as it's stored.
pub fn key_text(key: &SigningKey) -> String {
    b64e(key.as_bytes())
}

fn path(paths: &Paths) -> std::path::PathBuf {
    paths.root().join(FILE)
}

/// The link, if this machine has one. A file that can't be read or whose keys are broken
/// is an error, not "not linked", so it's never silently replaced.
pub fn load(paths: &Paths) -> Result<Option<LinkFile>> {
    let path = path(paths);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(Error::io("reading", path)(e)),
    };
    let file: LinkFile =
        toml::from_str(&text).map_err(|e| Error::Other(format!("{FILE} is damaged: {e}")))?;
    if file.machine_key().is_none() || file.cloud_key().is_none() {
        return Err(Error::Other(format!("{FILE} has a damaged key")));
    }
    Ok(Some(file))
}

pub fn save(paths: &Paths, file: &LinkFile) -> Result<()> {
    std::fs::create_dir_all(paths.root()).map_err(Error::io("creating", paths.root()))?;
    let text = toml::to_string_pretty(file).map_err(|e| Error::Other(e.to_string()))?;
    crate::storage::store::write_atomic_private(&path(paths), text.as_bytes())
}

/// Forgets the link. Not being linked already is fine.
pub fn remove(paths: &Paths) -> Result<()> {
    let path = path(paths);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Error::io("deleting", path)(e)),
    }
}

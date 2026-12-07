//! `latest.json`: what a release offers each platform, signed by the release workflow
//! with the minisign key in the `RAPTR_UPDATE_KEY` secret.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// The public half of Raptr's update key (the base64 line of the `.pub` file that
/// `scripts/update-key.sh` prints). Empty until the project has a key: then the app
/// never installs updates itself and links to the download page instead.
pub const PUBLIC_KEY: &str = "";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    /// `stable` or `beta`.
    pub channel: String,
    pub pub_date: String,
    /// The release page (notes and every download).
    pub notes: String,
    /// One file per platform: see [`platform_key`].
    pub platforms: BTreeMap<String, Asset>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Asset {
    pub url: String,
    /// Lowercase hex.
    pub sha256: String,
}

impl Asset {
    /// The file's name, from the end of its URL; only plain names are accepted.
    pub fn file_name(&self) -> Option<&str> {
        let name = self.url.rsplit('/').next()?;
        let plain = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
            && !name.starts_with('.');
        plain.then_some(name)
    }
}

/// Checks `signature` (a `.minisig` file's text) over `text` with `public_key`, then
/// parses it. Any mismatch is an error: never trust a manifest that doesn't verify.
pub fn verify(text: &str, signature: &str, public_key: &str) -> Result<Manifest> {
    let bad = |what: &str| Error::Other(format!("the update's signature is {what}"));
    let key = minisign_verify::PublicKey::from_base64(public_key.trim())
        .map_err(|_| bad("checked with an unreadable key"))?;
    let signature = minisign_verify::Signature::decode(signature).map_err(|_| bad("unreadable"))?;
    key.verify(text.as_bytes(), &signature, false)
        .map_err(|_| bad("wrong"))?;
    parse(text)
}

pub fn parse(text: &str) -> Result<Manifest> {
    serde_json::from_str(text).map_err(|e| Error::Other(format!("unreadable update manifest: {e}")))
}

/// How this copy of Raptr was installed, as far as updating it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Package {
    Dmg,
    Nsis,
    AppImage,
    Deb,
}

/// The manifest key for a platform, matching the release asset names:
/// `macos-arm64`, `macos-x64`, `windows-x64`, `linux-x64-appimage`, `linux-x64-deb`.
pub fn platform_key(package: Package, arch: &str) -> Option<String> {
    let arch = match arch {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        _ => return None,
    };
    Some(match package {
        Package::Dmg => format!("macos-{arch}"),
        Package::Nsis => format!("windows-{arch}"),
        Package::AppImage => format!("linux-{arch}-appimage"),
        Package::Deb => format!("linux-{arch}-deb"),
    })
}

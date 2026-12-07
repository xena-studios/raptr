//! Mojang's version manifest: vanilla server jars, and the Java every version needs.

use serde::Deserialize;

use super::{GameVersion, Resolved, get_json};
use crate::runtime::download::Checksum;
use crate::{Error, Result};

const MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

#[derive(Deserialize)]
struct Manifest {
    versions: Vec<ManifestVersion>,
}

#[derive(Deserialize)]
struct ManifestVersion {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    url: String,
}

#[derive(Deserialize)]
struct VersionInfo {
    #[serde(default)]
    downloads: Downloads,
    #[serde(rename = "javaVersion")]
    java_version: Option<JavaVersion>,
}

#[derive(Deserialize, Default)]
struct Downloads {
    server: Option<Download>,
}

#[derive(Deserialize)]
struct Download {
    sha1: String,
    url: String,
}

#[derive(Deserialize)]
struct JavaVersion {
    #[serde(rename = "majorVersion")]
    major_version: u32,
}

/// Releases and snapshots, newest first. Old alphas and betas are left out.
pub async fn versions(http: &reqwest::Client) -> Result<Vec<GameVersion>> {
    let manifest: Manifest = get_json(http, MANIFEST).await?;
    Ok(manifest
        .versions
        .into_iter()
        .filter(|v| v.kind == "release" || v.kind == "snapshot")
        .map(|v| GameVersion {
            stable: v.kind == "release",
            id: v.id,
        })
        .collect())
}

async fn info(http: &reqwest::Client, version: &str) -> Result<VersionInfo> {
    let manifest: Manifest = get_json(http, MANIFEST).await?;
    let entry = manifest
        .versions
        .into_iter()
        .find(|v| v.id == version)
        .ok_or_else(|| {
            Error::Other(format!(
                "Minecraft {version} isn't in Mojang's version list"
            ))
        })?;
    get_json(http, &entry.url).await
}

/// The Java major version Minecraft `version` needs. Versions too old to say need 8.
pub async fn java_major(http: &reqwest::Client, version: &str) -> Result<u32> {
    Ok(info(http, version)
        .await?
        .java_version
        .map_or(8, |j| j.major_version))
}

pub async fn resolve(http: &reqwest::Client, version: &str) -> Result<Resolved> {
    let info = info(http, version).await?;
    let server = info
        .downloads
        .server
        .ok_or_else(|| Error::Other(format!("Minecraft {version} has no server download")))?;
    Ok(Resolved {
        build: None,
        url: server.url,
        checksum: Some(Checksum::Sha1(server.sha1)),
        java_major: Some(info.java_version.map_or(8, |j| j.major_version)),
        jvm_flags: Vec::new(),
        installer: false,
        extract: None,
    })
}

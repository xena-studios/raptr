//! Fabric's meta API. The server launcher jar downloads the vanilla server itself on
//! first start.

use serde::Deserialize;

use super::{GameVersion, Resolved, get_json, mojang};
use crate::{Error, Result};

const META: &str = "https://meta.fabricmc.net/v2/versions";

#[derive(Deserialize)]
struct Entry {
    version: String,
    stable: bool,
}

pub async fn versions(http: &reqwest::Client) -> Result<Vec<GameVersion>> {
    let games: Vec<Entry> = get_json(http, &format!("{META}/game")).await?;
    Ok(games
        .into_iter()
        .map(|g| GameVersion {
            id: g.version,
            stable: g.stable,
        })
        .collect())
}

async fn newest_stable(http: &reqwest::Client, what: &str) -> Result<String> {
    let entries: Vec<Entry> = get_json(http, &format!("{META}/{what}")).await?;
    first_stable(entries).ok_or_else(|| Error::Other(format!("Fabric lists no stable {what}")))
}

/// Fabric lists newest first.
fn first_stable(entries: Vec<Entry>) -> Option<String> {
    entries.into_iter().find(|e| e.stable).map(|e| e.version)
}

/// `loader` pins the Fabric loader version (a modpack's `fabric-loader`).
pub async fn resolve(
    http: &reqwest::Client,
    version: &str,
    loader: Option<&str>,
) -> Result<Resolved> {
    let loader = match loader.map(str::trim).filter(|l| !l.is_empty()) {
        Some(pinned) => pinned.to_string(),
        None => newest_stable(http, "loader").await?,
    };
    let installer = newest_stable(http, "installer").await?;
    Ok(Resolved {
        url: format!("{META}/loader/{version}/{loader}/{installer}/server/jar"),
        build: Some(format!("loader {loader}")),
        // Fabric doesn't publish a hash for the generated launcher jar.
        checksum: None,
        java_major: Some(mojang::java_major(http, version).await?),
        jvm_flags: Vec::new(),
        installer: false,
        extract: None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::newer_build;
    use super::*;

    #[test]
    fn newer_loaders_skip_betas() {
        let entries: Vec<Entry> =
            serde_json::from_str(include_str!("fixtures/fabric-loader.json")).unwrap();
        let latest = format!("loader {}", first_stable(entries).unwrap());
        assert_eq!(latest, "loader 0.17.12");
        assert!(newer_build("loader 0.17.9", &latest));
        assert!(newer_build("loader 0.16.14", &latest));
        assert!(!newer_build("loader 0.17.12", &latest));
    }
}

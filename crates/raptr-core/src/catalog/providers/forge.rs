//! Forge and NeoForge. Both ship an installer that builds the server in its folder
//! (`java -jar installer.jar --installServer`); the server then starts from an
//! arguments file the installer writes. Only Minecraft 1.17 and newer work this way,
//! so older versions aren't offered.

use std::collections::BTreeMap;

use super::{GameVersion, Resolved, get_json, maven_checksum, mojang, version_key};
use crate::{Error, Result};

const FORGE_PROMOS: &str =
    "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json";
const FORGE_MAVEN: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge";
const NEOFORGE_MAVEN: &str = "https://maven.neoforged.net/releases/net/neoforged/neoforge";

#[derive(serde::Deserialize)]
struct Promos {
    promos: BTreeMap<String, String>,
}

fn modern(mc: &str) -> bool {
    let key = version_key(mc);
    // 1.17+ or the year-based versions (26.1 and on).
    key.first().is_some_and(|major| *major >= 26)
        || (key.first() == Some(&1) && key.get(1).is_some_and(|m| *m >= 17))
}

fn newest_first(mut versions: Vec<String>) -> Vec<GameVersion> {
    versions.sort_by_key(|v| std::cmp::Reverse(version_key(v)));
    versions.dedup();
    versions
        .into_iter()
        .map(|id| GameVersion {
            stable: !id.contains('-'),
            id,
        })
        .collect()
}

async fn forge_promos(http: &reqwest::Client) -> Result<BTreeMap<String, String>> {
    Ok(get_json::<Promos>(http, FORGE_PROMOS).await?.promos)
}

pub async fn forge_versions(http: &reqwest::Client) -> Result<Vec<GameVersion>> {
    let promos = forge_promos(http).await?;
    let versions = promos
        .keys()
        .filter_map(|k| k.strip_suffix("-latest"))
        .filter(|mc| modern(mc))
        .map(str::to_string)
        .collect();
    Ok(newest_first(versions))
}

/// The Forge build part of a pinned version: "47.3.0" or "1.20.1-47.3.0" → "47.3.0".
fn forge_build(mc: &str, pinned: &str) -> String {
    pinned
        .strip_prefix(&format!("{mc}-"))
        .unwrap_or(pinned)
        .to_string()
}

/// The build Forge recommends for Minecraft `mc`, else its latest.
fn promoted(promos: &BTreeMap<String, String>, mc: &str) -> Option<String> {
    promos
        .get(&format!("{mc}-recommended"))
        .or_else(|| promos.get(&format!("{mc}-latest")))
        .cloned()
}

/// `build` pins the Forge build (a modpack's `forge` version, like "47.3.0").
pub async fn forge_resolve(
    http: &reqwest::Client,
    mc: &str,
    build: Option<&str>,
) -> Result<Resolved> {
    let forge = match build.map(str::trim).filter(|b| !b.is_empty()) {
        Some(pinned) => forge_build(mc, pinned),
        None => promoted(&forge_promos(http).await?, mc)
            .ok_or_else(|| Error::Other(format!("Forge has no build for Minecraft {mc}")))?,
    };
    let full = format!("{mc}-{forge}");
    let url = format!("{FORGE_MAVEN}/{full}/forge-{full}-installer.jar");
    Ok(Resolved {
        build: Some(format!("Forge {forge}")),
        checksum: Some(maven_checksum(http, &url).await?),
        url,
        java_major: Some(mojang::java_major(http, mc).await?),
        jvm_flags: Vec::new(),
        installer: true,
        extract: None,
    })
}

/// The Minecraft version a NeoForge version is for: 21.1.268 → 1.21.1, 21.0.5 → 1.21,
/// 26.3.0.119 → 26.3, 26.1.2.130 → 26.1.2.
pub(crate) fn neoforge_mc(version: &str) -> Option<String> {
    let base = version.split('-').next()?;
    let parts: Vec<&str> = base.split('.').collect();
    let major: u32 = parts.first()?.parse().ok()?;
    if major >= 26 {
        let (minor, patch) = (parts.get(1)?, parts.get(2)?);
        Some(if *patch == "0" {
            format!("{major}.{minor}")
        } else {
            format!("{major}.{minor}.{patch}")
        })
    } else {
        let minor = parts.get(1)?;
        Some(if *minor == "0" {
            format!("1.{major}")
        } else {
            format!("1.{major}.{minor}")
        })
    }
}

async fn neoforge_all(http: &reqwest::Client) -> Result<Vec<String>> {
    let xml = http
        .get(format!("{NEOFORGE_MAVEN}/maven-metadata.xml"))
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    Ok(maven_versions(&xml))
}

fn maven_versions(xml: &str) -> Vec<String> {
    xml.split("<version>")
        .skip(1)
        .filter_map(|chunk| chunk.split("</version>").next())
        .map(str::to_string)
        .collect()
}

/// The newest stable NeoForge for Minecraft `mc`.
fn neoforge_newest(all: Vec<String>, mc: &str) -> Option<String> {
    all.into_iter()
        .filter(|v| {
            !v.contains("beta") && !v.contains("alpha") && neoforge_mc(v).as_deref() == Some(mc)
        })
        .max_by_key(|v| version_key(v))
}

pub async fn neoforge_versions(http: &reqwest::Client) -> Result<Vec<GameVersion>> {
    let versions = neoforge_all(http)
        .await?
        .iter()
        .filter(|v| !v.contains("beta") && !v.contains("alpha"))
        .filter_map(|v| neoforge_mc(v))
        .collect();
    Ok(newest_first(versions))
}

/// `build` pins the exact NeoForge version (a modpack's `neoforge`, like "21.1.77").
pub async fn neoforge_resolve(
    http: &reqwest::Client,
    mc: &str,
    build: Option<&str>,
) -> Result<Resolved> {
    let version = match build.map(str::trim).filter(|b| !b.is_empty()) {
        Some(pinned) => pinned.to_string(),
        None => neoforge_newest(neoforge_all(http).await?, mc).ok_or_else(|| {
            Error::Other(format!("NeoForge has no stable build for Minecraft {mc}"))
        })?,
    };
    let mut resolved = neoforge_resolved(&version, mojang::java_major(http, mc).await?);
    resolved.checksum = Some(maven_checksum(http, &resolved.url).await?);
    Ok(resolved)
}

fn neoforge_resolved(version: &str, java_major: u32) -> Resolved {
    Resolved {
        build: Some(format!("NeoForge {version}")),
        url: format!("{NEOFORGE_MAVEN}/{version}/neoforge-{version}-installer.jar"),
        // Filled in from the Maven repository's hash file.
        checksum: None,
        java_major: Some(java_major),
        jvm_flags: Vec::new(),
        installer: true,
        extract: None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::newer_build;
    use super::*;

    #[test]
    fn neoforge_versions_map_to_minecraft() {
        assert_eq!(neoforge_mc("21.1.268").as_deref(), Some("1.21.1"));
        assert_eq!(neoforge_mc("21.0.5").as_deref(), Some("1.21"));
        assert_eq!(neoforge_mc("20.4.237").as_deref(), Some("1.20.4"));
        assert_eq!(neoforge_mc("26.3.0.119").as_deref(), Some("26.3"));
        assert_eq!(neoforge_mc("26.1.2.130").as_deref(), Some("26.1.2"));
    }

    #[test]
    fn pinned_forge_build() {
        assert_eq!(forge_build("1.20.1", "47.3.0"), "47.3.0");
        assert_eq!(forge_build("1.20.1", "1.20.1-47.3.0"), "47.3.0");
        let r = neoforge_resolved("21.1.77", 21);
        assert!(r.url.ends_with("/21.1.77/neoforge-21.1.77-installer.jar"));
    }

    #[test]
    fn newer_forge_and_neoforge_builds() {
        let promos: Promos =
            serde_json::from_str(include_str!("fixtures/forge-promotions.json")).unwrap();
        // The recommended build wins over a newer "latest" one.
        assert_eq!(
            promoted(&promos.promos, "1.20.1").as_deref(),
            Some("47.4.0")
        );
        let latest = format!("Forge {}", promoted(&promos.promos, "1.21.11").unwrap());
        assert!(newer_build("Forge 61.0.2", &latest));
        assert!(!newer_build("Forge 61.0.8", &latest));
        assert_eq!(promoted(&promos.promos, "1.19.2"), None);

        let all = maven_versions(include_str!("fixtures/neoforge-metadata.xml"));
        assert_eq!(all.len(), 6);
        let latest = format!(
            "NeoForge {}",
            neoforge_newest(all.clone(), "1.21.1").unwrap()
        );
        // 209 > 77 as numbers, and the beta is skipped.
        assert_eq!(latest, "NeoForge 21.1.209");
        assert!(newer_build("NeoForge 21.1.77", &latest));
        assert_eq!(neoforge_newest(all, "1.21.11"), None);
    }

    #[test]
    fn only_modern_forge() {
        assert!(modern("1.20.1"));
        assert!(modern("26.1"));
        assert!(!modern("1.16.5"));
    }
}

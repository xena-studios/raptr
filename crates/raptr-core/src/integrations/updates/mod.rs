//! "Is there a newer Raptr?", and installing it when the person says so.
//!
//! One unauthenticated request to the GitHub releases API picks the newest release for
//! the channel (stable: no prereleases; beta: everything). Its `latest.json` (see
//! [`manifest`]) says what to download for each platform and is signed with the
//! project's minisign key. The answer is cached in `<data>/cache/updates`, so a
//! relaunch doesn't ask again within the hour and an offline check still knows the last
//! answer. A release without a (valid) signed manifest is only ever offered as a link to
//! its page.

pub mod install;
pub mod manifest;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::storage::paths::Paths;
use crate::storage::settings::UpdateChannel;
use crate::{Error, Result};

pub use manifest::{Asset, Manifest};

/// Where releases are published.
pub const RELEASES_API: &str =
    "https://api.github.com/repos/xena-studios/raptr/releases?per_page=20";
/// Everything to download, for installs Raptr can't update itself.
pub const DOWNLOAD_PAGE: &str = "https://github.com/xena-studios/raptr/releases";

/// An automatic check reuses an answer this fresh instead of asking GitHub again.
const CACHE_FOR: chrono::TimeDelta = chrono::TimeDelta::hours(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: String,
    /// The release page: notes, and every download.
    pub url: String,
    /// A signed, checked download for this install. `None`: send the person to `url`.
    pub asset: Option<Asset>,
}

#[derive(Debug, Clone, Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
}

/// The last answer from GitHub, in `<data>/cache/updates/check.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Cached {
    channel: UpdateChannel,
    checked_at: chrono::DateTime<chrono::Utc>,
    tag: String,
    page: String,
    manifest: Option<String>,
    signature: Option<String>,
}

fn version_of(tag: &str) -> Option<semver::Version> {
    semver::Version::parse(tag.trim().trim_start_matches('v')).ok()
}

/// The release a channel offers: the highest version that isn't a draft, leaving out
/// prereleases on the stable channel.
fn pick(releases: &[Release], channel: UpdateChannel) -> Option<&Release> {
    releases
        .iter()
        .filter(|r| !r.draft)
        .filter(|r| channel == UpdateChannel::Beta || !r.prerelease)
        .filter_map(|r| Some((version_of(&r.tag_name)?, r)))
        .filter(|(v, _)| channel == UpdateChannel::Beta || v.pre.is_empty())
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, r)| r)
}

/// Whether `latest` is newer than `current` (semver, so 1.0.0-beta.2 < 1.0.0).
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (version_of(latest), version_of(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

/// Turns a cached answer into an update for this copy of Raptr, if it's newer.
/// `platform` is the manifest key for this install ([`install::platform`]), `None`
/// when Raptr can't update itself here. A manifest whose signature doesn't verify is
/// an error, never a quiet fallback.
fn evaluate(
    cached: &Cached,
    current: &str,
    platform: Option<&str>,
    public_key: &str,
) -> Result<Option<Update>> {
    let signed = match (&cached.manifest, &cached.signature) {
        (Some(text), Some(signature)) if !public_key.trim().is_empty() => {
            Some(manifest::verify(text, signature, public_key)?)
        }
        _ => None,
    };
    let version = match &signed {
        Some(m) => m.version.clone(),
        None => cached.tag.trim_start_matches('v').to_string(),
    };
    let Some(parsed) = version_of(&version) else {
        return Ok(None);
    };
    if cached.channel == UpdateChannel::Stable && !parsed.pre.is_empty() {
        return Ok(None);
    }
    if !is_newer(&version, current) {
        return Ok(None);
    }
    let asset = signed.as_ref().and_then(|m| {
        let asset = m.platforms.get(platform?)?;
        (asset.url.starts_with("https://") && asset.file_name().is_some()).then(|| asset.clone())
    });
    let url = signed
        .map(|m| m.notes)
        .filter(|n| n.starts_with("https://"))
        .unwrap_or_else(|| cached.page.clone());
    Ok(Some(Update {
        version: parsed.to_string(),
        url,
        asset,
    }))
}

pub fn cache_dir(paths: &Paths) -> PathBuf {
    paths.root().join("cache").join("updates")
}

fn read_cache(dir: &Path) -> Option<Cached> {
    let text = std::fs::read_to_string(dir.join("check.json")).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_cache(dir: &Path, cached: &Cached) {
    let _ = std::fs::create_dir_all(dir);
    if let Ok(text) = serde_json::to_vec_pretty(cached) {
        let _ = crate::storage::store::write_atomic(&dir.join("check.json"), &text);
    }
}

async fn get_text(http: &reqwest::Client, url: &str) -> Result<String> {
    let response = http
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?;
    if !response.status().is_success() {
        return Err(Error::Other(format!(
            "GitHub answered {}",
            response.status()
        )));
    }
    Ok(response.text().await?)
}

/// Asks GitHub for the newest release on the channel and remembers the answer.
async fn fetch(http: &reqwest::Client, channel: UpdateChannel) -> Result<Option<Cached>> {
    let releases: Vec<Release> = serde_json::from_str(&get_text(http, RELEASES_API).await?)
        .map_err(|e| Error::Other(format!("unexpected answer from GitHub: {e}")))?;
    let Some(release) = pick(&releases, channel) else {
        return Ok(None);
    };
    let asset = |name: &str| {
        release
            .assets
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.browser_download_url.clone())
    };
    let manifest = match asset("latest.json") {
        Some(url) => Some(get_text(http, &url).await?),
        None => None,
    };
    let signature = match asset("latest.json.minisig") {
        Some(url) => Some(get_text(http, &url).await?),
        None => None,
    };
    Ok(Some(Cached {
        channel,
        checked_at: chrono::Utc::now(),
        tag: release.tag_name.clone(),
        page: release.html_url.clone(),
        manifest,
        signature,
    }))
}

/// The newer release on `channel`, if there is one. `force` (the CHECK NOW button)
/// always asks GitHub; otherwise an answer from the last hour is reused. Offline, the
/// last answer stands in.
pub async fn check(
    http: &reqwest::Client,
    paths: &Paths,
    channel: UpdateChannel,
    force: bool,
) -> Result<Option<Update>> {
    let dir = cache_dir(paths);
    let cached = read_cache(&dir).filter(|c| c.channel == channel);
    let fresh = cached
        .as_ref()
        .is_some_and(|c| chrono::Utc::now() - c.checked_at < CACHE_FOR);
    let answer = if fresh && !force {
        cached
    } else {
        match fetch(http, channel).await {
            Ok(Some(answer)) => {
                write_cache(&dir, &answer);
                Some(answer)
            }
            Ok(None) => None,
            Err(e) if cached.is_some() && !force => {
                tracing::debug!("update check failed ({e}); using the last answer");
                cached
            }
            Err(e) => return Err(e),
        }
    };
    let Some(answer) = answer else {
        return Ok(None);
    };
    let platform = install::platform();
    evaluate(
        &answer,
        env!("CARGO_PKG_VERSION"),
        platform.as_deref(),
        manifest::PUBLIC_KEY,
    )
}

/// Servers to start again on the next launch: the ones an update stopped.
fn resume_file(paths: &Paths) -> PathBuf {
    cache_dir(paths).join("resume.json")
}

pub fn remember_running(paths: &Paths, ids: &[String]) -> Result<()> {
    let dir = cache_dir(paths);
    std::fs::create_dir_all(&dir).map_err(Error::io("create folder", &dir))?;
    let text = serde_json::to_vec(ids).map_err(|e| Error::Other(e.to_string()))?;
    crate::storage::store::write_atomic(&resume_file(paths), &text)
}

/// The servers an update stopped (once: the list is removed).
pub fn take_resume(paths: &Paths) -> Vec<String> {
    let path = resume_file(paths);
    let ids = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, prerelease: bool) -> Release {
        Release {
            tag_name: tag.into(),
            html_url: format!("https://github.com/xena-studios/raptr/releases/tag/{tag}"),
            draft: false,
            prerelease,
            assets: Vec::new(),
        }
    }

    fn cached(tag: &str, channel: UpdateChannel) -> Cached {
        Cached {
            channel,
            checked_at: chrono::Utc::now(),
            tag: tag.into(),
            page: "https://github.com/xena-studios/raptr/releases/tag/x".into(),
            manifest: None,
            signature: None,
        }
    }

    fn manifest_text(version: &str, channel: &str) -> String {
        serde_json::json!({
            "version": version,
            "channel": channel,
            "pub_date": "2026-12-07T00:00:00Z",
            "notes": format!("https://github.com/xena-studios/raptr/releases/tag/v{version}"),
            "platforms": {
                "macos-arm64": {"url": "https://github.com/xena-studios/raptr/releases/download/v1/raptr-macos-arm64.dmg", "sha256": "aa"},
                "macos-x64": {"url": "https://github.com/xena-studios/raptr/releases/download/v1/raptr-macos-x64.dmg", "sha256": "bb"},
                "windows-x64": {"url": "https://github.com/xena-studios/raptr/releases/download/v1/raptr-windows-x64-setup.exe", "sha256": "cc"},
                "linux-x64-appimage": {"url": "https://github.com/xena-studios/raptr/releases/download/v1/raptr-linux-x64.AppImage", "sha256": "dd"},
                "linux-x64-deb": {"url": "https://github.com/xena-studios/raptr/releases/download/v1/raptr-linux-x64.deb", "sha256": "ee"},
            }
        })
        .to_string()
    }

    /// A throwaway key pair, made for the test: (public key base64, signer).
    fn keypair() -> (String, impl Fn(&str) -> String) {
        let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let public = pair.pk.to_base64();
        let sign = move |text: &str| {
            minisign::sign(Some(&pair.pk), &pair.sk, text.as_bytes(), None, None)
                .unwrap()
                .into_string()
        };
        (public, sign)
    }

    #[test]
    fn versions_compare_as_semver() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("1.0.0", "1.0.0-beta.2"));
        assert!(is_newer("1.0.0-beta.10", "1.0.0-beta.2"));
        assert!(!is_newer("1.0.0-beta.1", "1.0.0"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("not-a-version", "0.1.0"));
    }

    #[test]
    fn channels_pick_their_release() {
        let mut draft = release("v9.0.0", false);
        draft.draft = true;
        let releases = vec![
            release("v1.1.0-beta.1", true),
            release("v1.0.1", false),
            release("v1.0.0", false),
            draft,
        ];
        assert_eq!(
            pick(&releases, UpdateChannel::Stable).unwrap().tag_name,
            "v1.0.1"
        );
        assert_eq!(
            pick(&releases, UpdateChannel::Beta).unwrap().tag_name,
            "v1.1.0-beta.1"
        );
        // A newer stable beats an older beta on the beta channel too.
        let releases = vec![release("v1.0.0-rc.1", true), release("v1.0.0", false)];
        assert_eq!(
            pick(&releases, UpdateChannel::Beta).unwrap().tag_name,
            "v1.0.0"
        );
        assert!(pick(&[], UpdateChannel::Stable).is_none());
    }

    #[test]
    fn manifest_picks_the_file_for_each_platform() {
        let (key, sign) = keypair();
        let text = manifest_text("1.0.1", "stable");
        let answer = Cached {
            manifest: Some(text.clone()),
            signature: Some(sign(&text)),
            ..cached("v1.0.1", UpdateChannel::Stable)
        };
        for (package, arch, file) in [
            (manifest::Package::Dmg, "aarch64", "raptr-macos-arm64.dmg"),
            (manifest::Package::Dmg, "x86_64", "raptr-macos-x64.dmg"),
            (
                manifest::Package::Nsis,
                "x86_64",
                "raptr-windows-x64-setup.exe",
            ),
            (
                manifest::Package::AppImage,
                "x86_64",
                "raptr-linux-x64.AppImage",
            ),
            (manifest::Package::Deb, "x86_64", "raptr-linux-x64.deb"),
        ] {
            let platform = manifest::platform_key(package, arch).unwrap();
            let update = evaluate(&answer, "1.0.0", Some(&platform), &key)
                .unwrap()
                .unwrap();
            assert_eq!(update.version, "1.0.1");
            assert_eq!(update.asset.unwrap().file_name(), Some(file));
            assert!(update.url.ends_with("/v1.0.1"));
        }
        // A platform the release doesn't build for gets the page.
        let update = evaluate(&answer, "1.0.0", Some("linux-arm64-appimage"), &key)
            .unwrap()
            .unwrap();
        assert!(update.asset.is_none());
        // Up to date: nothing.
        assert!(
            evaluate(&answer, "1.0.1", Some("macos-x64"), &key)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn signatures_are_checked() {
        let (key, sign) = keypair();
        let (other_key, _) = keypair();
        let text = manifest_text("1.0.1", "stable");
        let signature = sign(&text);
        assert!(manifest::verify(&text, &signature, &key).is_ok());
        // Another key, or a changed manifest, fails.
        assert!(manifest::verify(&text, &signature, &other_key).is_err());
        let tampered = text.replace("\"aa\"", "\"ff\"");
        assert!(manifest::verify(&tampered, &signature, &key).is_err());
        let answer = Cached {
            manifest: Some(tampered),
            signature: Some(signature),
            ..cached("v1.0.1", UpdateChannel::Stable)
        };
        assert!(evaluate(&answer, "1.0.0", Some("macos-x64"), &key).is_err());
    }

    #[test]
    fn unsigned_releases_only_link_to_the_page() {
        let text = manifest_text("1.0.1", "stable");
        // No signature, or no key built in: a link, never a download.
        let answer = Cached {
            manifest: Some(text.clone()),
            ..cached("v1.0.1", UpdateChannel::Stable)
        };
        let update = evaluate(&answer, "1.0.0", Some("macos-x64"), "x")
            .unwrap()
            .unwrap();
        assert!(update.asset.is_none());
        let (_, sign) = keypair();
        let answer = Cached {
            manifest: Some(text.clone()),
            signature: Some(sign(&text)),
            ..cached("v1.0.1", UpdateChannel::Stable)
        };
        let update = evaluate(&answer, "1.0.0", Some("macos-x64"), "")
            .unwrap()
            .unwrap();
        assert_eq!(update.version, "1.0.1");
        assert!(update.asset.is_none());
    }

    #[test]
    fn stable_never_offers_a_prerelease() {
        let answer = cached("v1.1.0-beta.1", UpdateChannel::Stable);
        assert!(evaluate(&answer, "1.0.0", None, "").unwrap().is_none());
        let answer = cached("v1.1.0-beta.1", UpdateChannel::Beta);
        let update = evaluate(&answer, "1.0.0", None, "").unwrap().unwrap();
        assert_eq!(update.version, "1.1.0-beta.1");
    }

    #[test]
    fn the_resume_list_is_read_once() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        assert!(take_resume(&paths).is_empty());
        remember_running(&paths, &["a".into(), "b".into()]).unwrap();
        assert_eq!(take_resume(&paths), vec!["a".to_string(), "b".to_string()]);
        assert!(take_resume(&paths).is_empty());
    }
}

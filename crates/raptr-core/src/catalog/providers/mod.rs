//! Built-in code behind recipes: which versions exist, where the server download is,
//! and which Java it needs.

pub mod bedrock;
pub mod fabric;
pub mod forge;
pub mod mojang;
pub mod paper;
pub mod purpur;
pub mod terraria;

use crate::catalog::recipe::ProviderKind;
use crate::runtime::download::Checksum;
use crate::{Error, Result};

#[derive(Debug, Clone)]
pub struct GameVersion {
    pub id: String,
    /// A full release, not a snapshot, pre-release or release candidate.
    pub stable: bool,
}

/// A version pinned down to one download.
#[derive(Debug, Clone)]
pub struct Resolved {
    /// "build 130", "loader 0.20.1": shown in the UI.
    pub build: Option<String>,
    pub url: String,
    pub checksum: Option<Checksum>,
    pub java_major: Option<u32>,
    pub jvm_flags: Vec<String>,
    /// The download is an installer to run with `--installServer`, not the server.
    pub installer: bool,
    /// The download is an archive; this folder inside it ("" for all of it) becomes the
    /// server's files.
    pub extract: Option<String>,
}

pub async fn versions(http: &reqwest::Client, kind: ProviderKind) -> Result<Vec<GameVersion>> {
    match kind {
        ProviderKind::None => Ok(Vec::new()),
        ProviderKind::Mojang => mojang::versions(http).await,
        ProviderKind::Papermc => paper::versions(http, "paper").await,
        ProviderKind::Folia => paper::versions(http, "folia").await,
        ProviderKind::Velocity => paper::versions(http, "velocity").await,
        ProviderKind::Purpur => purpur::versions(http).await,
        ProviderKind::Fabric => fabric::versions(http).await,
        ProviderKind::Forge => forge::forge_versions(http).await,
        ProviderKind::Neoforge => forge::neoforge_versions(http).await,
        ProviderKind::Bedrock => bedrock::versions(http).await,
        ProviderKind::Terraria => terraria::versions(http).await,
        ProviderKind::Steamcmd => Ok(Vec::new()),
    }
}

/// `loader` pins a loader version where the provider has one (Fabric loader,
/// Forge/NeoForge build); `None` takes the newest stable.
pub async fn resolve(
    http: &reqwest::Client,
    kind: ProviderKind,
    version: &str,
    loader: Option<&str>,
) -> Result<Resolved> {
    match kind {
        ProviderKind::None => Err(Error::Other("this recipe has nothing to download".into())),
        ProviderKind::Mojang => mojang::resolve(http, version).await,
        ProviderKind::Papermc => paper::resolve(http, "paper", version).await,
        ProviderKind::Folia => paper::resolve(http, "folia", version).await,
        ProviderKind::Velocity => paper::resolve(http, "velocity", version).await,
        ProviderKind::Purpur => purpur::resolve(http, version).await,
        ProviderKind::Fabric => fabric::resolve(http, version, loader).await,
        ProviderKind::Forge => forge::forge_resolve(http, version, loader).await,
        ProviderKind::Neoforge => forge::neoforge_resolve(http, version, loader).await,
        ProviderKind::Bedrock => bedrock::resolve(http, version).await,
        ProviderKind::Terraria => terraria::resolve(http, version).await,
        ProviderKind::Steamcmd => Err(Error::Other("SteamCMD installs these servers".into())),
    }
}

pub(crate) async fn get_json<T: serde::de::DeserializeOwned>(
    http: &reqwest::Client,
    url: &str,
) -> Result<T> {
    Ok(http
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}

/// The hash a Maven repository publishes next to `url` (`url.sha256`, else `url.sha1`).
/// One that publishes neither is an error, like a network failure: a download is never
/// left unchecked.
pub(crate) async fn maven_checksum(http: &reqwest::Client, url: &str) -> Result<Checksum> {
    for (ext, make, len) in [
        ("sha256", Checksum::Sha256 as fn(String) -> Checksum, 64),
        ("sha1", Checksum::Sha1 as fn(String) -> Checksum, 40),
    ] {
        let response = http.get(format!("{url}.{ext}")).send().await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            continue;
        }
        let body = response.error_for_status()?.text().await?;
        let hash = parse_hash_file(&body, len).ok_or_else(|| {
            Error::Other(format!(
                "{url}.{ext} isn't a {ext} hash; can't verify the download"
            ))
        })?;
        return Ok(make(hash));
    }
    Err(Error::Other(format!(
        "{url} has no published hash (.sha256 or .sha1), so Raptr can't check the \
         download. Try another version."
    )))
}

/// A `.sha1`/`.sha256` file: the hex hash, sometimes followed by the file name.
fn parse_hash_file(body: &str, len: usize) -> Option<String> {
    let hash = body.split_whitespace().next()?;
    (hash.len() == len && hash.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| hash.to_ascii_lowercase())
}

/// Sorts version ids numerically, newest first ("26.1" > "1.21.11" > "1.9").
pub(crate) fn version_key(v: &str) -> Vec<u32> {
    v.split(['.', '-'])
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

/// Whether `latest` is a newer build than `installed`, as [`Resolved::build`] names
/// them: "build 130" over "build 123", "loader 0.17.12" over "loader 0.17.9". Builds of
/// different kinds ("build 9" and "Forge 47.3.0") never compare as newer.
pub fn newer_build(installed: &str, latest: &str) -> bool {
    let split = |b: &str| {
        let b = b.trim();
        match b.rsplit_once(' ') {
            Some((kind, number)) => (kind.to_string(), number.to_string()),
            None => (String::new(), b.to_string()),
        }
    };
    let ((kind_a, a), (kind_b, b)) = (split(installed), split(latest));
    kind_a == kind_b && !b.is_empty() && version_key(&b) > version_key(&a)
}

/// The newest full release listed before `current` in `versions` (newest first), if
/// any. `None` when `current` isn't listed, so a list that only has the newest
/// (Bedrock) never offers a "newer version".
pub fn newer_version(current: &str, versions: &[GameVersion]) -> Option<String> {
    let at = versions.iter().position(|v| v.id == current)?;
    versions[..at]
        .iter()
        .find(|v| v.stable)
        .map(|v| v.id.clone())
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use super::*;

    #[test]
    fn builds_compare_as_numbers() {
        assert!(newer_build("build 99", "build 100"));
        assert!(!newer_build("build 100", "build 99"));
        assert!(newer_build("Bedrock 1.26.9.1", "Bedrock 1.26.10.0"));
        // Different kinds, or nothing to compare, never count.
        assert!(!newer_build("build 9", "Forge 47.3.0"));
        assert!(!newer_build("Steam", "Steam"));
        assert!(!newer_build("build 9", ""));
    }

    #[test]
    fn maven_hash_files_are_read() {
        let sha1 = "0deb8e547a9e3f098a4c9f082903499703c52f5d";
        assert_eq!(parse_hash_file(sha1, 40).as_deref(), Some(sha1));
        assert_eq!(
            parse_hash_file(&format!("{}  forge.jar\n", sha1.to_uppercase()), 40).as_deref(),
            Some(sha1)
        );
        assert_eq!(parse_hash_file("<html>not found</html>", 40), None);
        assert_eq!(parse_hash_file(sha1, 64), None);
        assert_eq!(parse_hash_file("", 40), None);
    }

    /// A Maven file without a published hash isn't downloaded unchecked.
    #[test]
    fn a_missing_maven_hash_is_an_error() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().take(2) {
                let mut stream = stream.unwrap();
                let mut request = [0u8; 1024];
                let _ = stream.read(&mut request);
                let _ = stream.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        });
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let http = reqwest::Client::new();
        let url = format!("http://{addr}/forge-installer.jar");
        let error = runtime
            .block_on(maven_checksum(&http, &url))
            .unwrap_err()
            .to_string();
        assert!(error.contains("no published hash"), "{error}");
    }

    /// Serves `body` once over HTTP on a local port.
    fn serve_once(body: &'static [u8]) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(body).unwrap();
        });
        format!("http://{addr}/server.jar")
    }

    #[test]
    fn downloads_are_verified_while_streaming() {
        use sha2::Digest;
        const BODY: &[u8] = b"pretend this is a server jar";
        let dir = tempfile::tempdir().unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let http = reqwest::Client::new();
        let fetch = |checksum: Checksum, name: &str| {
            let dest = dir.path().join(name);
            let url = serve_once(BODY);
            let result = runtime.block_on(crate::runtime::download::download(
                &http,
                &url,
                Some(&checksum),
                &dest,
                |_| {},
            ));
            (result, dest)
        };

        let good = Checksum::Sha256(hex::encode(sha2::Sha256::digest(BODY)));
        let (result, dest) = fetch(good, "good.jar");
        result.unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), BODY);

        let (result, _) = fetch(Checksum::Sha1("0".repeat(40)), "bad.jar");
        let error = result.unwrap_err();
        assert!(matches!(error, Error::Checksum(_)), "{error}");
        // Nothing is left behind: not the file, not a partial one.
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["good.jar"]);
    }
}

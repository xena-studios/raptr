//! Updating the `raptr` command on its own (`raptr update`), for headless machines:
//! the newest GitHub release, its `raptr-cli-<os>-<arch>.tar.gz` checked against the
//! release's `SHA256SUMS`, and the binary swapped in place. The desktop app updates
//! itself (Tauri's signed updater) and carries its own `raptr`.
//!
//! `SHA256SUMS` proves the download arrived whole and matches what the release lists:
//! integrity, not authorship. It comes from the same GitHub release as the archive,
//! so someone able to change the release could change both. Signing the CLI archives
//! with the updater key (minisign) would prove they're ours; that's a follow-up
//! (decision 0011).

use std::path::Path;
use std::time::Duration;

use sha2::{Digest as _, Sha256};

use crate::{Error, Result};

/// Where releases are published.
pub const REPO: &str = "xena-studios/raptr";

/// A release, from GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// Its tag, e.g. `v0.1.1`.
    pub tag: String,
    /// Its version, e.g. `0.1.1`.
    pub version: String,
}

/// An HTTP client for release downloads.
pub fn http() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .user_agent(crate::USER_AGENT)
        .https_only(true)
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .build()?)
}

/// The newest stable release (GitHub's `releases/latest`, which skips prereleases).
pub async fn latest(http: &reqwest::Client) -> Result<Release> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let body: serde_json::Value = http
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let tag = body["tag_name"]
        .as_str()
        .ok_or_else(|| Error::Other("GitHub's answer has no release tag".into()))?
        .to_string();
    Ok(Release {
        version: tag.trim_start_matches('v').to_string(),
        tag,
    })
}

/// The CLI archive for this computer, e.g. `raptr-cli-linux-x64.tar.gz`; none where
/// there isn't one (Windows: the app carries `raptr`).
pub fn asset_name() -> Option<String> {
    asset_for(std::env::consts::OS, std::env::consts::ARCH)
}

fn asset_for(os: &str, arch: &str) -> Option<String> {
    let os = match os {
        "linux" => "linux",
        "macos" => "macos",
        _ => return None,
    };
    let arch = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return None,
    };
    Some(format!("raptr-cli-{os}-{arch}.tar.gz"))
}

/// `asset`'s SHA-256 in a `SHA256SUMS` file (`<hex>  <name>`, or `*<name>`).
pub fn checksum_for(sums: &str, asset: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        (name == asset).then(|| hash.to_ascii_lowercase())
    })
}

/// The `raptr` binary inside a release archive.
pub fn extract_raptr(archive: &[u8]) -> Result<Vec<u8>> {
    use std::io::Read as _;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    let bad = |e: std::io::Error| Error::Other(format!("the download isn't a good archive: {e}"));
    for entry in tar.entries().map_err(bad)? {
        let mut entry = entry.map_err(bad)?;
        let path = entry.path().map_err(bad)?;
        if path.file_name().is_some_and(|n| n == "raptr") && entry.header().entry_type().is_file() {
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).map_err(bad)?;
            return Ok(bytes);
        }
    }
    Err(Error::Other("the archive has no raptr binary".into()))
}

/// Downloads `release`'s CLI archive for this computer, checks it against the release's
/// `SHA256SUMS`, and returns the `raptr` binary in it.
pub async fn download(http: &reqwest::Client, release: &Release) -> Result<Vec<u8>> {
    let asset = asset_name().ok_or_else(|| {
        Error::Other("There's no `raptr` download for this computer; update the Raptr app.".into())
    })?;
    let base = format!(
        "https://github.com/{REPO}/releases/download/{}",
        release.tag
    );
    let get = |url: String| async move {
        let response = http.get(url).send().await?.error_for_status()?;
        Ok::<_, Error>(response.bytes().await?)
    };
    let sums = get(format!("{base}/SHA256SUMS")).await?;
    let expected = checksum_for(&String::from_utf8_lossy(&sums), &asset)
        .ok_or_else(|| Error::Other(format!("SHA256SUMS has no entry for {asset}")))?;
    let archive = get(format!("{base}/{asset}")).await?;
    let actual = hex::encode(Sha256::digest(&archive));
    if actual != expected {
        return Err(Error::Checksum(asset));
    }
    extract_raptr(&archive)
}

/// Whether `exe` is the `raptr` inside the desktop app (which updates itself): in a
/// `.app`, or beside the app's own program. Names are compared exactly, as a Mac's
/// disk would find `Raptr` beside any `raptr`.
pub fn bundled_with_app(exe: &Path) -> bool {
    const APP: [&str; 3] = ["raptr-desktop", "raptr-desktop.exe", "Raptr"];
    exe.components()
        .any(|c| c.as_os_str().to_string_lossy().ends_with(".app"))
        || exe
            .parent()
            .and_then(|dir| std::fs::read_dir(dir).ok())
            .is_some_and(|entries| {
                entries
                    .flatten()
                    .any(|e| APP.iter().any(|name| e.file_name() == *name))
            })
}

/// Puts `bytes` in place of the program at `exe`: written beside it under a name of
/// its own, flushed to disk, made executable, then renamed over it, so neither a
/// running `raptr`, a power cut nor a second `raptr update` leaves it half-written.
pub fn replace_exe(exe: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write as _;
    let dir = exe
        .parent()
        .ok_or_else(|| Error::Other("can't tell where raptr is".into()))?;
    let mut tag = [0u8; 8];
    getrandom::fill(&mut tag).expect("the system has a random number source");
    let new = dir.join(format!(
        ".raptr.new-{}-{}",
        std::process::id(),
        hex::encode(tag)
    ));
    let written = (|| {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&new)?;
        file.write_all(bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            file.set_permissions(std::fs::Permissions::from_mode(0o755))?;
        }
        file.sync_all()
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&new);
        return Err(Error::io("write", &new)(e));
    }
    std::fs::rename(&new, exe).map_err(|e| {
        let _ = std::fs::remove_file(&new);
        Error::io("replace", exe)(e)
    })?;
    // The rename itself, on disk.
    #[cfg(unix)]
    if let Ok(folder) = std::fs::File::open(dir) {
        let _ = folder.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn archive_with(name: &str, bytes: &[u8]) -> Vec<u8> {
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append_data(&mut header, name, bytes).unwrap();
        tar.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn assets_are_named_like_the_release_workflow_names_them() {
        assert_eq!(
            asset_for("linux", "x86_64").as_deref(),
            Some("raptr-cli-linux-x64.tar.gz")
        );
        assert_eq!(
            asset_for("macos", "aarch64").as_deref(),
            Some("raptr-cli-macos-arm64.tar.gz")
        );
        assert_eq!(asset_for("windows", "x86_64"), None);
    }

    #[test]
    fn checksums_are_found_by_name() {
        let sums = "abc123  raptr-cli-linux-x64.tar.gz\nDEF456 *raptr-cli-macos-arm64.tar.gz\n";
        assert_eq!(
            checksum_for(sums, "raptr-cli-macos-arm64.tar.gz").as_deref(),
            Some("def456")
        );
        assert_eq!(checksum_for(sums, "raptr-cli-linux-arm64.tar.gz"), None);
    }

    #[test]
    fn the_binary_comes_out_of_the_archive_and_replaces_the_old_one() {
        let archive = archive_with("raptr", b"#!new");
        assert_eq!(extract_raptr(&archive).unwrap(), b"#!new");
        assert!(extract_raptr(&archive_with("other", b"x")).is_err());
        assert!(extract_raptr(b"not gzip").is_err());
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("raptr");
        std::fs::write(&exe, b"#!old").unwrap();
        replace_exe(&exe, b"#!new").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"#!new");
        let left: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(left, ["raptr"], "no temp file left behind");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&exe).unwrap().permissions().mode();
            assert_eq!(mode & 0o111, 0o111);
        }
    }

    #[test]
    fn the_apps_own_raptr_is_spotted() {
        assert!(bundled_with_app(Path::new(
            "/Applications/Raptr.app/Contents/MacOS/raptr"
        )));
        assert!(!bundled_with_app(Path::new("/home/me/.local/bin/raptr")));
        // Beside the app's program (Windows' install folder, Linux's /usr/bin).
        let dir = tempfile::tempdir().unwrap();
        let raptr = dir.path().join("raptr.exe");
        std::fs::write(&raptr, "").unwrap();
        assert!(!bundled_with_app(&raptr));
        std::fs::write(dir.path().join("raptr-desktop.exe"), "").unwrap();
        assert!(bundled_with_app(&raptr));
        // A `raptr` alone, on a disk that ignores case (macOS): not the app's.
        let alone = tempfile::tempdir().unwrap();
        let raptr = alone.path().join("raptr");
        std::fs::write(&raptr, "").unwrap();
        assert!(!bundled_with_app(&raptr));
    }
}

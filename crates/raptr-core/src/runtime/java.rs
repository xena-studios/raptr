//! Java runtimes from Eclipse Adoptium (Temurin), one per major version, shared by
//! every server that needs it.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::runtime::download::{self, Progress};
use crate::storage::paths::Paths;
use crate::{Error, Result};

const ADOPTIUM: &str = "https://api.adoptium.net/v3";

fn adoptium_os() -> Result<&'static str> {
    Ok(match std::env::consts::OS {
        "macos" => "mac",
        "linux" => "linux",
        "windows" => "windows",
        other => {
            return Err(Error::Other(format!(
                "Java downloads aren't available for {other}"
            )));
        }
    })
}

fn adoptium_arch() -> Result<&'static str> {
    Ok(match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "aarch64",
        other => {
            return Err(Error::Other(format!(
                "Java downloads aren't available for {other}"
            )));
        }
    })
}

fn java_binary_name() -> &'static str {
    if cfg!(windows) { "java.exe" } else { "java" }
}

/// The `java` executable for `major`, if it's already installed.
pub fn installed(paths: &Paths, major: u32) -> Option<PathBuf> {
    find_java(&paths.java_runtime(major))
}

/// Finds `bin/java` inside an extracted JDK/JRE. macOS builds nest it under
/// `Contents/Home`.
fn find_java(root: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let dir = entry.path();
        for candidate in [
            dir.join("bin").join(java_binary_name()),
            dir.join("Contents")
                .join("Home")
                .join("bin")
                .join(java_binary_name()),
        ] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[derive(Deserialize)]
struct Asset {
    binary: Binary,
}

#[derive(Deserialize)]
struct Binary {
    package: Package,
}

#[derive(Deserialize)]
struct Package {
    link: String,
    checksum: Option<String>,
    name: String,
}

async fn latest_package(
    http: &reqwest::Client,
    major: u32,
    arch: &str,
    image: &str,
) -> Result<Option<Package>> {
    let url = format!(
        "{ADOPTIUM}/assets/latest/{major}/hotspot?os={}&architecture={arch}&image_type={image}&vendor=eclipse",
        adoptium_os()?,
    );
    let assets: Vec<Asset> = http
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(assets.into_iter().next().map(|a| a.binary.package))
}

/// Returns the `java` executable for `major`, downloading it first if needed.
pub async fn ensure(
    http: &reqwest::Client,
    paths: &Paths,
    major: u32,
    on_progress: impl FnMut(Progress),
) -> Result<PathBuf> {
    if let Some(java) = installed(paths, major) {
        return Ok(java);
    }
    // One download per major at a time; whoever waits finds it installed.
    let lock = download::lock_for(&format!("java-{major}"));
    let _guard = lock.lock().await;
    if let Some(java) = installed(paths, major) {
        return Ok(java);
    }

    // Prefer the smaller JRE; some versions/platforms only ship a JDK. Java 8 has no
    // Apple Silicon build, so Macs fall back to the Intel one (it runs under Rosetta).
    let mut tries = vec![(adoptium_arch()?, "jre"), (adoptium_arch()?, "jdk")];
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        tries.extend([("x64", "jre"), ("x64", "jdk")]);
    }
    let mut found = None;
    for (arch, image) in tries {
        found = latest_package(http, major, arch, image).await?;
        if found.is_some() {
            break;
        }
    }
    let package = found
        .ok_or_else(|| Error::Other(format!("Java {major} isn't available for this computer")))?;

    let temp = paths.temp();
    // A name of our own: the one Adoptium gives comes from the internet.
    let archive = temp.join(archive_name(major, &package.name));
    let checksum = package.checksum.clone().map(download::Checksum::Sha256);
    download::download(
        http,
        &package.link,
        checksum.as_ref(),
        &archive,
        on_progress,
    )
    .await?;

    // Beside the runtimes, not in tmp/ (which may be on another disk, with the servers):
    // it moves in with a rename.
    let staging = paths.java_runtimes().join(format!(".java-{major}-extract"));
    let final_dir = paths.java_runtime(major);
    let archive_for_task = archive.clone();
    let staging_for_task = staging.clone();
    let moved = tokio::task::spawn_blocking(move || extract(&archive_for_task, &staging_for_task))
        .await
        .map_err(|e| Error::Other(format!("extracting Java failed: {e}")))
        .and_then(|extracted| extracted)
        .and_then(|()| {
            if let Some(parent) = final_dir.parent() {
                std::fs::create_dir_all(parent).map_err(Error::io("create folder", parent))?;
            }
            let _ = std::fs::remove_dir_all(&final_dir);
            std::fs::rename(&staging, &final_dir).map_err(Error::io("move", &final_dir))
        });
    let _ = std::fs::remove_file(&archive);
    if let Err(e) = moved {
        // Nothing half-unpacked is left behind.
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e);
    }

    installed(paths, major).ok_or_else(|| {
        Error::Other(format!(
            "Java {major} was downloaded but has no java executable"
        ))
    })
}

/// Extracts a `.tar.gz` or `.zip` into `dest` (replacing it).
/// Where Java `major`'s download goes in the temp folder: a fixed name, with `.zip`
/// when Adoptium's file is one (Windows) and `.tar.gz` otherwise, so [`extract`] knows
/// how to open it.
fn archive_name(major: u32, published: &str) -> String {
    let ext = if published.to_lowercase().ends_with(".zip") {
        "zip"
    } else {
        "tar.gz"
    };
    format!("java-{major}-download.{ext}")
}

pub(crate) fn extract(archive: &Path, dest: &Path) -> Result<()> {
    extract_with(archive, dest, true)
}

/// [`extract`], leaving out links (symbolic and hard): for archives from a person or
/// an egg's download, whose links could point anywhere once the files are moved.
pub(crate) fn extract_without_links(archive: &Path, dest: &Path) -> Result<()> {
    extract_with(archive, dest, false)
}

/// Unpacks with a limit on how much ([`files::unpack_budget`]) and how many entries
/// ([`files::MAX_ENTRIES`]), so a small archive can't fill the disk.
fn extract_with(archive: &Path, dest: &Path, links: bool) -> Result<()> {
    use crate::storage::files;
    let _ = std::fs::remove_dir_all(dest);
    std::fs::create_dir_all(dest).map_err(Error::io("create folder", dest))?;
    let budget = files::unpack_budget(dest);
    let file = std::fs::File::open(archive).map_err(Error::io("open", archive))?;
    let name = archive.to_string_lossy();
    if name.to_lowercase().ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(file)
            .map_err(|e| Error::Other(format!("couldn't open {name}: {e}")))?;
        if zip.len() as u64 > files::MAX_ENTRIES {
            return Err(Error::Other(format!(
                "{name} holds more than {} files",
                files::MAX_ENTRIES
            )));
        }
        let options = zip::read::ExtractOptions::default()
            .with_size_limit(budget)
            .symlink_action(if links {
                zip::read::SymlinkExtractAction::default()
            } else {
                zip::read::SymlinkExtractAction::NoExtract
            });
        zip.extract_with_options(dest, options)
            .map_err(|e| Error::Other(format!("couldn't extract {name}: {e}")))?;
    } else {
        let reader = files::Budget::new(flate2::read::GzDecoder::new(file), budget);
        let mut tar = tar::Archive::new(reader);
        tar.set_preserve_permissions(true);
        let mut seen = 0;
        for entry in tar.entries().map_err(Error::io("extract", dest))? {
            let mut entry = entry.map_err(Error::io("extract", dest))?;
            files::count_entry(&mut seen)?;
            let kind = entry.header().entry_type();
            if !links && (kind.is_symlink() || kind.is_hard_link()) {
                continue;
            }
            // Skips entries that would land outside `dest`.
            entry.unpack_in(dest).map_err(Error::io("extract", dest))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    #[test]
    fn downloads_get_a_name_of_our_own() {
        assert_eq!(
            super::archive_name(21, "../../evil/OpenJDK21U-jre_x64_windows.ZIP"),
            "java-21-download.zip"
        );
        assert_eq!(
            super::archive_name(17, "/etc/OpenJDK17U-jre_aarch64_mac.tar.gz"),
            "java-17-download.tar.gz"
        );
    }

    #[test]
    fn a_zip_is_a_zip_whatever_the_case_of_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("Server.ZIP");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        zip.start_file(
            "server.properties",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(b"motd=hi").unwrap();
        zip.finish().unwrap();
        let dest = dir.path().join("out");
        super::extract(&archive, &dest).unwrap();
        assert_eq!(
            std::fs::read_to_string(dest.join("server.properties")).unwrap(),
            "motd=hi"
        );
    }

    /// Archives from a person or an egg come out without their links; the Java
    /// runtime's keep theirs (macOS builds need them).
    #[cfg(unix)]
    #[test]
    fn links_come_out_only_when_wanted() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("a.tar.gz");
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(
            std::fs::File::create(&archive).unwrap(),
            flate2::Compression::default(),
        ));
        let mut header = tar::Header::new_gnu();
        header.set_size(2);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, "real.txt", &b"hi"[..])
            .unwrap();
        for (name, kind) in [
            ("sym", tar::EntryType::Symlink),
            ("hard", tar::EntryType::Link),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(kind);
            header.set_size(0);
            tar.append_link(&mut header, name, "real.txt").unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap();

        let plain = dir.path().join("plain");
        super::extract_without_links(&archive, &plain).unwrap();
        assert!(plain.join("real.txt").is_file());
        assert!(std::fs::symlink_metadata(plain.join("sym")).is_err());
        assert!(std::fs::symlink_metadata(plain.join("hard")).is_err());

        let java = dir.path().join("java");
        super::extract(&archive, &java).unwrap();
        assert!(java.join("sym").is_symlink());
        assert!(java.join("hard").is_file());
    }
}

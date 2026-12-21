//! Java runtimes, one per major version, shared by every server that needs it: Eclipse
//! Adoptium (Temurin) first, and Azul Zulu where Temurin has no build for this computer
//! (Java 8 on Apple Silicon). A runtime always matches the computer's CPU; an Intel one is
//! used on Apple Silicon only when nothing native exists and Rosetta is installed.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::runtime::download::{self, Progress};
use crate::storage::paths::Paths;
use crate::{Error, Result};

const ADOPTIUM: &str = "https://api.adoptium.net/v3";
const ZULU: &str = "https://api.azul.com/metadata/v1/zulu/packages";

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

/// The `java` executable for `major`, if it's already installed and can run here. An
/// Intel-only runtime on an Apple Silicon Mac without Rosetta counts as not installed, so
/// [`ensure`] replaces it with a native one (nothing can be running on it).
pub fn installed(paths: &Paths, major: u32) -> Option<PathBuf> {
    let java = find_java(&paths.java_runtime(major))?;
    runs_here(&java).then_some(java)
}

/// Whether this `java` can run on this computer. Only Apple Silicon can be wrong: an Intel
/// build there needs Rosetta.
fn runs_here(java: &Path) -> bool {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return true;
    }
    match macho_arches(java) {
        Some(arches)
            if !arches.contains(&MachArch::Arm64) && arches.contains(&MachArch::X86_64) =>
        {
            rosetta_installed()
        }
        _ => true,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MachArch {
    X86_64,
    Arm64,
    Other,
}

/// The CPU types in a Mach-O executable (thin or universal), or `None` if it isn't one.
fn macho_arches(path: &Path) -> Option<Vec<MachArch>> {
    use std::io::Read;
    let mut head = [0u8; 4096];
    let mut file = std::fs::File::open(path).ok()?;
    let n = file.read(&mut head).ok()?;
    parse_macho_arches(&head[..n])
}

fn parse_macho_arches(head: &[u8]) -> Option<Vec<MachArch>> {
    let u32_at = |at: usize, big: bool| -> Option<u32> {
        let b: [u8; 4] = head.get(at..at + 4)?.try_into().ok()?;
        Some(if big {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        })
    };
    let kind = |cpu: u32| match cpu {
        0x0100_0007 => MachArch::X86_64,
        0x0100_000C => MachArch::Arm64,
        _ => MachArch::Other,
    };
    match u32_at(0, true)? {
        // Thin 64-bit Mach-O, little-endian on disk.
        0xCFFA_EDFE => Some(vec![kind(u32_at(4, false)?)]),
        // Universal ("fat") binary: big-endian header, then one 20-byte entry per arch.
        0xCAFE_BABE => {
            let count = u32_at(4, true)?.min(16) as usize;
            (0..count)
                .map(|i| u32_at(8 + i * 20, true).map(kind))
                .collect()
        }
        _ => None,
    }
}

/// Whether Rosetta 2 is installed, so Intel programs can run on Apple Silicon.
fn rosetta_installed() -> bool {
    Path::new("/Library/Apple/usr/libexec/oah/libRosettaRuntime").exists()
}

/// Finds `bin/java` inside an extracted JDK/JRE. macOS builds nest it under
/// `Contents/Home`, and Zulu's one level further (`zulu-8.jre/Contents/Home`).
fn find_java(root: &Path) -> Option<PathBuf> {
    let home = |dir: &Path| {
        dir.join("Contents")
            .join("Home")
            .join("bin")
            .join(java_binary_name())
    };
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let dir = entry.path();
        for candidate in [dir.join("bin").join(java_binary_name()), home(&dir)] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        for inner in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let candidate = home(&inner.path());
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

/// Where to download Java `major` for this computer: a native Temurin build (the smaller
/// JRE first), else a native Zulu build, else, on an Apple Silicon Mac with Rosetta, an
/// Intel Temurin build.
async fn find_package(http: &reqwest::Client, major: u32) -> Result<Package> {
    let arch = adoptium_arch()?;
    for image in ["jre", "jdk"] {
        if let Some(found) = latest_package(http, major, arch, image).await? {
            return Ok(found);
        }
    }
    if let Some(found) = zulu_package(http, major).await? {
        return Ok(found);
    }
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) && rosetta_installed() {
        for image in ["jre", "jdk"] {
            if let Some(found) = latest_package(http, major, "x64", image).await? {
                tracing::warn!(
                    "no Apple Silicon build of Java {major}; using the Intel one under Rosetta"
                );
                return Ok(found);
            }
        }
    }
    Err(Error::Other(format!(
        "Java {major} isn't available for this computer"
    )))
}

#[derive(Deserialize)]
struct ZuluListing {
    package_uuid: String,
    download_url: String,
    name: String,
}

#[derive(Deserialize)]
struct ZuluDetails {
    sha256_hash: Option<String>,
}

fn zulu_os() -> Result<&'static str> {
    Ok(match adoptium_os()? {
        "mac" => "macos",
        other => other,
    })
}

/// The newest Azul Zulu build of Java `major` for this computer's OS and CPU (a JRE
/// first), with its SHA-256 from Azul's metadata.
async fn zulu_package(http: &reqwest::Client, major: u32) -> Result<Option<Package>> {
    let (os, arch) = (zulu_os()?, adoptium_arch()?);
    let archive = if cfg!(windows) { "zip" } else { "tar.gz" };
    for image in ["jre", "jdk"] {
        let url = format!(
            "{ZULU}/?java_version={major}&os={os}&arch={arch}&archive_type={archive}\
             &java_package_type={image}&javafx_bundled=false&latest=true\
             &release_status=ga&availability_types=CA&page_size=1"
        );
        let listed: Vec<ZuluListing> = http
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let Some(first) = listed.into_iter().next() else {
            continue;
        };
        let details: ZuluDetails = http
            .get(format!("{ZULU}/{}", first.package_uuid))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        // A download we can't check isn't used.
        let Some(checksum) = details.sha256_hash else {
            continue;
        };
        return Ok(Some(Package {
            link: first.download_url,
            checksum: Some(checksum),
            name: first.name,
        }));
    }
    Ok(None)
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

    let package = find_package(http, major).await?;

    let temp = paths.temp();
    // A name of our own: the one the provider gives comes from the internet.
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
/// when the provider's file is one (Windows) and `.tar.gz` otherwise, so [`extract`] knows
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

    use super::MachArch::{Arm64, Other, X86_64};

    fn thin(cpu: u32) -> Vec<u8> {
        let mut head = 0xFEED_FACF_u32.to_le_bytes().to_vec();
        head.extend(cpu.to_le_bytes());
        head
    }

    fn fat(cpus: &[u32]) -> Vec<u8> {
        let mut head = 0xCAFE_BABE_u32.to_be_bytes().to_vec();
        head.extend((cpus.len() as u32).to_be_bytes());
        for cpu in cpus {
            head.extend(cpu.to_be_bytes());
            head.extend([0u8; 16]);
        }
        head
    }

    #[test]
    fn reads_the_cpu_of_a_java_executable() {
        assert_eq!(
            super::parse_macho_arches(&thin(0x0100_000C)),
            Some(vec![Arm64])
        );
        assert_eq!(
            super::parse_macho_arches(&thin(0x0100_0007)),
            Some(vec![X86_64])
        );
        assert_eq!(
            super::parse_macho_arches(&fat(&[0x0100_0007, 0x0100_000C])),
            Some(vec![X86_64, Arm64])
        );
        assert_eq!(super::parse_macho_arches(&thin(7)), Some(vec![Other]));
        // ELF, PE and short files aren't Mach-O: no opinion, they run.
        assert_eq!(super::parse_macho_arches(b"\x7fELF\x02\x01"), None);
        assert_eq!(super::parse_macho_arches(b"MZ"), None);
        assert_eq!(super::parse_macho_arches(&[0xCF, 0xFA]), None);
    }

    /// Zulu's macOS archives put the runtime one folder deeper than Temurin's.
    #[test]
    fn finds_java_in_a_zulu_layout() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir
            .path()
            .join("zulu8.98.0.201-ca-jre8.0.514-macosx_aarch64/zulu-8.jre/Contents/Home/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(super::java_binary_name()), b"").unwrap();
        assert_eq!(
            super::find_java(dir.path()),
            Some(bin.join(super::java_binary_name()))
        );
    }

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

//! PaperMC's Fill API (v3): versions, builds, and the Java each version needs.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::{GameVersion, Resolved, version_key};
use crate::Result;
use crate::runtime::download::Checksum;

/// PaperMC's projects share one API: "paper", "folia", "velocity".
fn fill(project: &str) -> String {
    format!("https://fill.papermc.io/v3/projects/{project}")
}

#[derive(Deserialize)]
struct ProjectResponse {
    /// Version family ("1.21", "26.1") to versions, newest first.
    versions: BTreeMap<String, Vec<String>>,
}

/// Every Paper version, newest first.
pub async fn versions(http: &reqwest::Client, project: &str) -> Result<Vec<GameVersion>> {
    let project: ProjectResponse = http
        .get(fill(project))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(newest_first(project))
}

fn newest_first(project: ProjectResponse) -> Vec<GameVersion> {
    let mut families: Vec<(String, Vec<String>)> = project.versions.into_iter().collect();
    // Families sort as numbers ("1.9" < "1.21" < "26.1"), newest first.
    families.sort_by_key(|f| std::cmp::Reverse(version_key(&f.0)));
    families
        .into_iter()
        .flat_map(|(_, versions)| versions)
        .map(|id| GameVersion {
            stable: !id.contains('-'),
            id,
        })
        .collect()
}

#[derive(Deserialize)]
struct VersionResponse {
    version: VersionInfo,
}

#[derive(Deserialize)]
struct VersionInfo {
    java: JavaInfo,
}

#[derive(Deserialize)]
struct JavaInfo {
    version: JavaVersion,
    #[serde(default)]
    flags: JavaFlags,
}

#[derive(Deserialize)]
struct JavaVersion {
    minimum: u32,
}

#[derive(Deserialize, Default)]
struct JavaFlags {
    #[serde(default)]
    recommended: Vec<String>,
}

#[derive(Deserialize)]
struct BuildResponse {
    id: u32,
    downloads: BTreeMap<String, Download>,
}

#[derive(Deserialize)]
struct Download {
    url: String,
    checksums: Checksums,
}

#[derive(Deserialize)]
struct Checksums {
    sha256: String,
}

/// The newest build of `version`, and the Java it needs.
pub async fn resolve(http: &reqwest::Client, project: &str, version: &str) -> Result<Resolved> {
    let base = fill(project);
    let info: VersionResponse = http
        .get(format!("{base}/versions/{version}"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let build: BuildResponse = http
        .get(format!("{base}/versions/{version}/builds/latest"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let download = build
        .downloads
        .get("server:default")
        .or_else(|| build.downloads.values().next())
        .ok_or_else(|| crate::Error::Other(format!("Paper {version} has no server download")))?;
    Ok(Resolved {
        build: Some(format!("build {}", build.id)),
        url: download.url.clone(),
        checksum: Some(Checksum::Sha256(download.checksums.sha256.clone())),
        java_major: Some(info.version.java.version.minimum),
        jvm_flags: info.version.java.flags.recommended,
        installer: false,
        extract: None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::{newer_build, newer_version, version_key};
    use super::{BuildResponse, ProjectResponse, newest_first};

    #[test]
    fn newer_builds_from_fill() {
        let build: BuildResponse =
            serde_json::from_str(include_str!("fixtures/paper-build.json")).unwrap();
        let latest = format!("build {}", build.id);
        assert!(newer_build("build 123", &latest));
        assert!(!newer_build("build 130", &latest));
        assert!(!newer_build("build 131", &latest));
        assert!(build.downloads.contains_key("server:default"));

        let project: ProjectResponse =
            serde_json::from_str(include_str!("fixtures/paper-project.json")).unwrap();
        let versions = newest_first(project);
        assert_eq!(versions[0].id, "26.1-pre2");
        // A newer release is reported; pre-releases and older versions aren't.
        assert_eq!(
            newer_version("1.21.4", &versions).as_deref(),
            Some("1.21.11")
        );
        assert_eq!(newer_version("1.21.11", &versions), None);
        assert_eq!(newer_version("1.19", &versions), None);
    }

    #[test]
    fn families_sort_numerically() {
        let mut v = vec!["1.9", "1.21", "26.1", "1.8", "26.4"];
        v.sort_by_key(|x| std::cmp::Reverse(version_key(x)));
        assert_eq!(v, ["26.4", "26.1", "1.21", "1.9", "1.8"]);
    }
}

//! PurpurMC's API (v2).

use serde::Deserialize;

use super::{GameVersion, Resolved, get_json, mojang, version_key};
use crate::Result;
use crate::runtime::download::Checksum;

const API: &str = "https://api.purpurmc.org/v2/purpur";

#[derive(Deserialize)]
struct Project {
    versions: Vec<String>,
}

#[derive(Deserialize)]
struct Build {
    build: String,
    md5: Option<String>,
}

pub async fn versions(http: &reqwest::Client) -> Result<Vec<GameVersion>> {
    let project: Project = get_json(http, API).await?;
    let mut versions = project.versions;
    versions.sort_by_key(|v| std::cmp::Reverse(version_key(v)));
    Ok(versions
        .into_iter()
        .map(|id| GameVersion {
            stable: !id.contains('-'),
            id,
        })
        .collect())
}

pub async fn resolve(http: &reqwest::Client, version: &str) -> Result<Resolved> {
    let build: Build = get_json(http, &format!("{API}/{version}/latest")).await?;
    Ok(Resolved {
        url: format!("{API}/{version}/{}/download", build.build),
        build: Some(format!("build {}", build.build)),
        checksum: build.md5.map(Checksum::Md5),
        java_major: Some(mojang::java_major(http, version).await?),
        jvm_flags: Vec::new(),
        installer: false,
        extract: None,
    })
}

#[cfg(test)]
mod tests {
    use super::super::newer_build;
    use super::Build;

    #[test]
    fn newer_builds_from_purpur() {
        let build: Build =
            serde_json::from_str(include_str!("fixtures/purpur-build.json")).unwrap();
        let latest = format!("build {}", build.build);
        assert!(newer_build("build 2490", &latest));
        assert!(!newer_build("build 2512", &latest));
        assert!(build.md5.is_some());
    }
}

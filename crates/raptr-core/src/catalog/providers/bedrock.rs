//! Minecraft: Bedrock Edition's dedicated server, from Mojang's download links. Only
//! the current version is offered (Mojang doesn't list older ones). Windows and Linux.

use serde::Deserialize;

use super::{GameVersion, Resolved, get_json};
use crate::{Error, Result};

const LINKS: &str = "https://net-secondary.web.minecraft-services.net/api/v1.0/download/links";

#[derive(Deserialize)]
struct Links {
    result: LinkList,
}

#[derive(Deserialize)]
struct LinkList {
    links: Vec<Link>,
}

#[derive(Deserialize)]
struct Link {
    #[serde(rename = "downloadType")]
    kind: String,
    #[serde(rename = "downloadUrl")]
    url: String,
}

fn download_type() -> Result<&'static str> {
    match std::env::consts::OS {
        "windows" => Ok("serverBedrockWindows"),
        "linux" => Ok("serverBedrockLinux"),
        other => Err(Error::Other(format!(
            "Bedrock servers don't run on {other}"
        ))),
    }
}

/// "…/bedrock-server-1.26.66.1.zip" → "1.26.66.1".
fn version_of(url: &str) -> Option<String> {
    url.rsplit('/')
        .next()?
        .strip_prefix("bedrock-server-")?
        .strip_suffix(".zip")
        .map(str::to_string)
}

async fn current(http: &reqwest::Client) -> Result<(String, String)> {
    let kind = download_type()?;
    let links: Links = get_json(http, LINKS).await?;
    pick(links, kind)
}

/// This OS's server in Mojang's list: (version, download).
fn pick(links: Links, kind: &str) -> Result<(String, String)> {
    let url = links
        .result
        .links
        .into_iter()
        .find(|l| l.kind == kind)
        .map(|l| l.url)
        .ok_or_else(|| Error::Other("Mojang's download list has no Bedrock server".into()))?;
    // It comes from a list on the internet: only ever over https.
    if !url.starts_with("https://") {
        return Err(Error::Other(
            "Mojang's download list gave a Bedrock address that isn't https".into(),
        ));
    }
    let version = version_of(&url).unwrap_or_else(|| "latest".into());
    Ok((version, url))
}

pub async fn versions(http: &reqwest::Client) -> Result<Vec<GameVersion>> {
    let (version, _) = current(http).await?;
    Ok(vec![GameVersion {
        id: version,
        stable: true,
    }])
}

pub async fn resolve(http: &reqwest::Client, _version: &str) -> Result<Resolved> {
    // Older versions aren't downloadable; an update always gets the current one.
    let (version, url) = current(http).await?;
    Ok(Resolved {
        build: Some(format!("Bedrock {version}")),
        url,
        // Mojang publishes no hash for the Bedrock server.
        checksum: None,
        java_major: None,
        jvm_flags: Vec::new(),
        installer: false,
        extract: Some(String::new()),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn newer_bedrock_from_the_download_list() {
        let links: super::Links =
            serde_json::from_str(include_str!("fixtures/bedrock-links.json")).unwrap();
        let (version, url) = super::pick(links, "serverBedrockLinux").unwrap();
        assert_eq!(version, "1.26.70.2");
        assert!(url.contains("bin-linux/"));
        let latest = format!("Bedrock {version}");
        assert!(super::super::newer_build("Bedrock 1.26.66.1", &latest));
        assert!(!super::super::newer_build("Bedrock 1.26.70.2", &latest));
        // A list pointing at plain http is refused.
        let text = include_str!("fixtures/bedrock-links.json").replace("https://", "http://");
        let links: super::Links = serde_json::from_str(&text).unwrap();
        assert!(super::pick(links, "serverBedrockLinux").is_err());
    }

    #[test]
    fn version_from_url() {
        assert_eq!(
            super::version_of("https://www.minecraft.net/bedrockdedicatedserver/bin-linux/bedrock-server-1.26.66.1.zip").as_deref(),
            Some("1.26.66.1")
        );
    }
}

//! Terraria's dedicated server, from terraria.org. One zip holds the Windows, Linux and
//! Mac servers; the one for this OS is extracted.

use super::{GameVersion, Resolved, get_json};
use crate::{Error, Result};

const NAMES: &str = "https://terraria.org/api/get/dedicated-servers-names";
const DOWNLOAD: &str = "https://terraria.org/api/download/pc-dedicated-server";

/// "terraria-server-1462.zip" → "1462".
fn code_of(name: &str) -> Option<&str> {
    name.strip_prefix("terraria-server-")?.strip_suffix(".zip")
}

/// "1462" → "1.4.6.2", the way players know it.
fn pretty(code: &str) -> String {
    code.chars().map(String::from).collect::<Vec<_>>().join(".")
}

fn os_folder() -> &'static str {
    match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "Mac",
        _ => "Linux",
    }
}

pub async fn versions(http: &reqwest::Client) -> Result<Vec<GameVersion>> {
    let names: Vec<String> = get_json(http, NAMES).await?;
    let mut codes: Vec<String> = names
        .iter()
        .filter_map(|n| code_of(n))
        .map(pretty)
        .collect();
    codes.dedup();
    Ok(codes
        .into_iter()
        .map(|id| GameVersion { id, stable: true })
        .collect())
}

pub async fn resolve(_http: &reqwest::Client, version: &str) -> Result<Resolved> {
    let code: String = version.chars().filter(char::is_ascii_digit).collect();
    if code.is_empty() {
        return Err(Error::Other(format!("{version} isn't a Terraria version")));
    }
    Ok(Resolved {
        build: None,
        url: format!("{DOWNLOAD}/terraria-server-{code}.zip"),
        // terraria.org publishes no hash.
        checksum: None,
        java_major: None,
        jvm_flags: Vec::new(),
        installer: false,
        extract: Some(format!("{code}/{}", os_folder())),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_read_like_the_game() {
        assert_eq!(code_of("terraria-server-1462.zip"), Some("1462"));
        assert_eq!(pretty("1462"), "1.4.6.2");
    }
}

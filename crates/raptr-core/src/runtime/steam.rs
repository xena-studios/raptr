//! SteamCMD: Valve's command-line Steam client, downloaded once and shared, used to
//! install and update Steam dedicated servers (anonymous login only).

use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::io::{AsyncBufReadExt, BufReader};

use crate::catalog::recipe::SteamApp;
use crate::runtime::download::{self, ProgressGate};
use crate::storage::paths::Paths;
use crate::{Error, Result};

const CDN: &str = "https://steamcdn-a.akamaihd.net/client/installer";

fn package() -> Result<(&'static str, &'static str)> {
    Ok(match std::env::consts::OS {
        "windows" => ("steamcmd.zip", "steamcmd.exe"),
        "macos" => ("steamcmd_osx.tar.gz", "steamcmd.sh"),
        "linux" => ("steamcmd_linux.tar.gz", "steamcmd.sh"),
        other => return Err(Error::Other(format!("SteamCMD doesn't run on {other}"))),
    })
}

fn dir(paths: &Paths) -> PathBuf {
    paths.root().join("runtimes").join("steamcmd")
}

/// SteamCMD's launcher, downloading it first if needed.
pub async fn ensure(
    http: &reqwest::Client,
    paths: &Paths,
    mut say: impl FnMut(String),
) -> Result<PathBuf> {
    let (archive_name, binary) = package()?;
    let dir = dir(paths);
    let launcher = dir.join(binary);
    if launcher.is_file() {
        return Ok(launcher);
    }
    let lock = download::lock_for("steamcmd");
    let _guard = lock.lock().await;
    if launcher.is_file() {
        return Ok(launcher);
    }
    say("Downloading SteamCMD…".into());
    let archive = paths.temp().join(archive_name);
    let mut gate = ProgressGate::new();
    download::download(
        http,
        &format!("{CDN}/{archive_name}"),
        None,
        &archive,
        |p| {
            if let Some(msg) = gate.step("SteamCMD", p) {
                say(msg);
            }
        },
    )
    .await?;
    let (from, to) = (archive.clone(), dir.clone());
    tokio::task::spawn_blocking(move || crate::runtime::java::extract(&from, &to))
        .await
        .map_err(|e| Error::Other(e.to_string()))??;
    let _ = std::fs::remove_file(&archive);
    crate::runtime::archive::make_executable(&launcher);
    Ok(launcher)
}

/// Installs or updates `app` into `folder`. SteamCMD updates itself on its first run,
/// which sometimes ends that run early, so a run without "Success!" is tried once more.
pub async fn app_update(
    steamcmd: &Path,
    folder: &Path,
    app: &SteamApp,
    mut say: impl FnMut(String),
) -> Result<()> {
    for attempt in 0..2 {
        let mut args: Vec<String> = vec![
            "+force_install_dir".into(),
            folder.to_string_lossy().into_owned(),
            "+login".into(),
            "anonymous".into(),
            "+app_update".into(),
            app.app_id.to_string(),
        ];
        if let Some(beta) = &app.beta {
            args.extend(["-beta".into(), beta.clone()]);
        }
        args.extend(["validate".into(), "+quit".into()]);
        if attempt == 1 {
            say("SteamCMD updated itself; running it again…".into());
        }
        let mut child = crate::runtime::backend::helper_command(steamcmd)
            .args(&args)
            .current_dir(steamcmd.parent().unwrap_or(folder))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            // Never read, so a full pipe would stall SteamCMD: it prints to stdout anyway.
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| {
                Error::Other(format!(
                    "couldn't run SteamCMD ({e}). On Linux it needs 32-bit libraries (lib32gcc-s1)."
                ))
            })?;
        let stdout = child.stdout.take().expect("piped");
        let mut lines = BufReader::new(stdout).lines();
        let mut success = false;
        let mut last_percent = -10.0f32;
        while let Ok(Some(line)) = lines.next_line().await {
            let line = line.trim().to_string();
            if line.contains("Success! App") {
                success = true;
            }
            // "Update state (0x61) downloading, progress: 12.34 (…)": show every 5%.
            if let Some(rest) = line.split("progress: ").nth(1) {
                let percent: f32 = rest
                    .split_whitespace()
                    .next()
                    .and_then(|p| p.parse().ok())
                    .unwrap_or(0.0);
                if percent - last_percent >= 5.0 {
                    last_percent = percent;
                    say(format!("Downloading the server: {percent:.0}%"));
                }
                continue;
            }
            if !line.is_empty()
                && (line.contains("Success") || line.contains("ERROR") || line.contains("Error!"))
            {
                say(line);
            }
        }
        let status = child.wait().await.map_err(Error::io("run", steamcmd))?;
        if success {
            return Ok(());
        }
        if status.code() == Some(126) && cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            return Err(Error::Other(
                "SteamCMD is built for Intel Macs: install Rosetta by running \
                 `softwareupdate --install-rosetta` in Terminal, then install again."
                    .into(),
            ));
        }
        if attempt == 1 {
            return Err(Error::Other(format!(
                "SteamCMD didn't finish installing (exit code {})",
                status.code().unwrap_or(-1)
            )));
        }
    }
    unreachable!()
}

/// Asks a Source-engine (Steam) game server how many players it has, with Valve's
/// A2S_INFO query over UDP: `(online, max)`.
pub async fn query_players(host: &str, port: u16) -> Result<(u32, u32)> {
    let socket = tokio::net::UdpSocket::bind("0.0.0.0:0")
        .await
        .map_err(|e| Error::Other(e.to_string()))?;
    socket
        .connect((host, port))
        .await
        .map_err(|e| Error::Other(e.to_string()))?;
    let mut request = a2s_info_request(None);
    let mut buf = [0u8; 1400];
    // Newer servers answer the first request with a challenge to send back.
    for _ in 0..2 {
        socket
            .send(&request)
            .await
            .map_err(|e| Error::Other(e.to_string()))?;
        let len = tokio::time::timeout(std::time::Duration::from_secs(2), socket.recv(&mut buf))
            .await
            .map_err(|_| Error::Other("no answer to the player query".into()))?
            .map_err(|e| Error::Other(e.to_string()))?;
        match parse_a2s(&buf[..len])? {
            A2s::Challenge(challenge) => request = a2s_info_request(Some(challenge)),
            A2s::Players(online, max) => return Ok((online, max)),
        }
    }
    Err(Error::Other(
        "the server kept asking for a challenge".into(),
    ))
}

/// Who's on a Source-engine (Steam) game server, with Valve's A2S_PLAYER query: their
/// names (players still connecting, with no name yet, are left out).
pub async fn query_player_names(host: &str, port: u16) -> Result<Vec<String>> {
    let socket = tokio::net::UdpSocket::bind("0.0.0.0:0")
        .await
        .map_err(|e| Error::Other(e.to_string()))?;
    socket
        .connect((host, port))
        .await
        .map_err(|e| Error::Other(e.to_string()))?;
    // The first request asks for a challenge; the second sends it back.
    let mut challenge = [0xFF; 4];
    let mut buf = [0u8; 1400];
    for _ in 0..2 {
        let mut request = b"\xFF\xFF\xFF\xFFU".to_vec();
        request.extend(challenge);
        socket
            .send(&request)
            .await
            .map_err(|e| Error::Other(e.to_string()))?;
        let len = tokio::time::timeout(std::time::Duration::from_secs(2), socket.recv(&mut buf))
            .await
            .map_err(|_| Error::Other("no answer to the player query".into()))?
            .map_err(|e| Error::Other(e.to_string()))?;
        match parse_a2s_players(&buf[..len])? {
            A2sPlayers::Challenge(c) => challenge = c,
            A2sPlayers::Names(names) => return Ok(names),
        }
    }
    Err(Error::Other(
        "the server kept asking for a challenge".into(),
    ))
}

#[derive(Debug, PartialEq)]
enum A2sPlayers {
    Challenge([u8; 4]),
    Names(Vec<String>),
}

/// An A2S_PLAYER reply: header, `D`, the count, then for each player its index, name,
/// score (4 bytes) and time on (4 bytes).
fn parse_a2s_players(reply: &[u8]) -> Result<A2sPlayers> {
    let bad = || Error::Other("not a Source player reply".into());
    let body = reply.strip_prefix(b"\xFF\xFF\xFF\xFF").ok_or_else(bad)?;
    match body.split_first().ok_or_else(bad)? {
        (b'A', rest) => Ok(A2sPlayers::Challenge(
            rest.get(..4)
                .and_then(|c| c.try_into().ok())
                .ok_or_else(bad)?,
        )),
        (b'D', rest) => {
            let (count, mut rest) = rest.split_first().ok_or_else(bad)?;
            let mut names = Vec::new();
            for _ in 0..*count {
                rest = rest.get(1..).ok_or_else(bad)?; // index
                let end = rest.iter().position(|b| *b == 0).ok_or_else(bad)?;
                let name = String::from_utf8_lossy(&rest[..end]).trim().to_string();
                rest = rest.get(end + 1 + 8..).ok_or_else(bad)?; // score, time
                if !name.is_empty() {
                    names.push(name);
                }
            }
            Ok(A2sPlayers::Names(names))
        }
        _ => Err(bad()),
    }
}

fn a2s_info_request(challenge: Option<[u8; 4]>) -> Vec<u8> {
    let mut request = b"\xFF\xFF\xFF\xFFTSource Engine Query\0".to_vec();
    request.extend(challenge.iter().flatten());
    request
}

#[derive(Debug, PartialEq)]
enum A2s {
    Challenge([u8; 4]),
    Players(u32, u32),
}

/// An A2S_INFO reply: header, protocol, four strings (name, map, folder, game), the
/// app id, then the player count and the maximum.
fn parse_a2s(reply: &[u8]) -> Result<A2s> {
    let bad = || Error::Other("not a Source query reply".into());
    let body = reply.strip_prefix(b"\xFF\xFF\xFF\xFF").ok_or_else(bad)?;
    match body.split_first().ok_or_else(bad)? {
        (b'A', rest) => Ok(A2s::Challenge(
            rest.get(..4)
                .and_then(|c| c.try_into().ok())
                .ok_or_else(bad)?,
        )),
        (b'I', rest) => {
            let mut rest = rest.get(1..).ok_or_else(bad)?; // protocol
            for _ in 0..4 {
                let end = rest.iter().position(|b| *b == 0).ok_or_else(bad)?;
                rest = &rest[end + 1..];
            }
            match rest.get(2..4) {
                Some([online, max]) => Ok(A2s::Players(u32::from(*online), u32::from(*max))),
                _ => Err(bad()),
            }
        }
        _ => Err(bad()),
    }
}

#[cfg(test)]
mod query_tests {
    use super::*;

    #[test]
    fn player_queries_read_names() {
        let mut reply = b"\xFF\xFF\xFF\xFFD\x03".to_vec();
        for name in ["Ragnar", "", "Freydis"] {
            reply.push(0);
            reply.extend(name.as_bytes());
            reply.push(0);
            reply.extend([0u8; 8]);
        }
        assert_eq!(
            parse_a2s_players(&reply).unwrap(),
            A2sPlayers::Names(vec!["Ragnar".into(), "Freydis".into()])
        );
        assert_eq!(
            parse_a2s_players(b"\xFF\xFF\xFF\xFFA\x09\x08\x07\x06").unwrap(),
            A2sPlayers::Challenge([9, 8, 7, 6])
        );
        assert!(parse_a2s_players(b"\xFF\xFF\xFF\xFFD\x02\x00cut").is_err());
    }

    #[test]
    fn source_queries_read_players_and_challenges() {
        let mut reply =
            b"\xFF\xFF\xFF\xFFI\x11My Server\0de_dust2\0csgo\0Counter-Strike\0".to_vec();
        reply.extend([0xDA, 0x02, 3, 16, 0, b'd', b'l']);
        assert_eq!(parse_a2s(&reply).unwrap(), A2s::Players(3, 16));
        let challenge = b"\xFF\xFF\xFF\xFFA\x01\x02\x03\x04";
        assert_eq!(parse_a2s(challenge).unwrap(), A2s::Challenge([1, 2, 3, 4]));
        assert!(parse_a2s(b"\xFF\xFF\xFF\xFFI\x11cut").is_err());
        assert!(parse_a2s(b"junk").is_err());
        assert!(a2s_info_request(Some([1, 2, 3, 4])).ends_with(&[0, 1, 2, 3, 4]));
    }
}

/// The build of `app_id` installed in `folder`, from SteamCMD's manifest
/// (`steamapps/appmanifest_<id>.acf`).
pub fn installed_build(folder: &Path, app_id: u32) -> Option<u64> {
    let manifest = folder
        .join("steamapps")
        .join(format!("appmanifest_{app_id}.acf"));
    let text = std::fs::read_to_string(manifest).ok()?;
    manifest_build(&text)
}

/// `"buildid"  "12345"` in a manifest's text.
pub(crate) fn manifest_build(text: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let mut parts = line.split('"').filter(|p| !p.trim().is_empty());
        (parts.next()? == "buildid")
            .then(|| parts.next()?.trim().parse().ok())
            .flatten()
    })
}

/// Where the newest build of each Steam app is looked up: SteamCMD's app info, served
/// as JSON (what `app_info_print` says), so no SteamCMD has to run for a check.
const APP_INFO: &str = "https://api.steamcmd.net/v1/info/";

/// The newest build of `app_id` on `branch` (`public` when `None`).
pub async fn latest_build(
    http: &reqwest::Client,
    app_id: u32,
    branch: Option<&str>,
) -> Result<u64> {
    let url = format!("{APP_INFO}{app_id}");
    let body: serde_json::Value = http
        .get(&url)
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| Error::Other(format!("couldn't ask Steam for its newest build: {e}")))?
        .json()
        .await
        .map_err(|e| Error::Other(format!("Steam's build info didn't read: {e}")))?;
    app_info_build(&body, app_id, branch.unwrap_or("public"))
        .ok_or_else(|| Error::Other(format!("Steam lists no build of app {app_id}")))
}

/// The build of `branch` in an app-info answer.
pub(crate) fn app_info_build(body: &serde_json::Value, app_id: u32, branch: &str) -> Option<u64> {
    let build = &body["data"][app_id.to_string()]["depots"]["branches"][branch]["buildid"];
    build
        .as_str()
        .and_then(|b| b.parse().ok())
        .or_else(|| build.as_u64())
}

#[cfg(test)]
mod build_tests {
    use super::*;

    #[test]
    fn builds_come_from_the_manifest_and_steams_app_info() {
        let manifest =
            "\"AppState\"\n{\n\t\"appid\"\t\t\"896660\"\n\t\"buildid\"\t\t\"20221240\"\n}\n";
        assert_eq!(manifest_build(manifest), Some(20_221_240));
        assert_eq!(manifest_build("\"AppState\"\n{\n}\n"), None);
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("steamapps")).unwrap();
        std::fs::write(
            dir.path().join("steamapps/appmanifest_896660.acf"),
            manifest,
        )
        .unwrap();
        assert_eq!(installed_build(dir.path(), 896_660), Some(20_221_240));
        assert_eq!(installed_build(dir.path(), 1), None);

        let info = serde_json::json!({ "data": { "896660": { "depots": { "branches": {
            "public": { "buildid": "27032955" },
            "default_old": { "buildid": "26266951" },
        }}}}, "status": "success" });
        assert_eq!(app_info_build(&info, 896_660, "public"), Some(27_032_955));
        assert_eq!(
            app_info_build(&info, 896_660, "default_old"),
            Some(26_266_951)
        );
        assert_eq!(app_info_build(&info, 896_660, "nope"), None);
    }
}

#[cfg(test)]
mod player_query_tests {
    use super::*;

    /// A stand-in server that wants a challenge first, as newer games do.
    #[tokio::test]
    async fn names_come_back_after_the_challenge() {
        let server = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let port = server.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut buf = [0u8; 64];
            for _ in 0..2 {
                let (n, from) = server.recv_from(&mut buf).await.unwrap();
                let reply = if buf[..n] == *b"\xFF\xFF\xFF\xFFU\x01\x02\x03\x04" {
                    let mut r = b"\xFF\xFF\xFF\xFFD\x01\x00Ragnar\x00".to_vec();
                    r.extend([0u8; 8]);
                    r
                } else {
                    b"\xFF\xFF\xFF\xFFA\x01\x02\x03\x04".to_vec()
                };
                server.send_to(&reply, from).await.unwrap();
            }
        });
        let names = query_player_names("127.0.0.1", port).await.unwrap();
        assert_eq!(names, ["Ragnar"]);
    }
}

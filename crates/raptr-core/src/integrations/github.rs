//! This machine's GitHub sign-in: a token pasted once (in the app or with `raptr github
//! login`), so blueprints in private repos sync here. It's kept in `<data>/github.json`,
//! readable only by the user, and goes to github.com and GitHub's API only.

use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::storage::paths::Paths;
use crate::{Error, Result};

pub const HOST: &str = "https://github.com";
const API: &str = "https://api.github.com";

/// The saved sign-in. No `Debug`: the token never ends up in a log.
#[derive(Clone, Serialize, Deserialize)]
pub struct SignIn {
    pub token: String,
    /// Whose it is.
    pub login: String,
    #[serde(default)]
    pub expires: Option<DateTime<Utc>>,
    /// It can also change repos (a classic token with a write scope).
    #[serde(default)]
    pub can_write: bool,
}

impl SignIn {
    pub fn expired(&self) -> bool {
        self.expires.is_some_and(|at| at <= Utc::now())
    }
}

/// Where it's saved.
pub(crate) fn file(paths: &Paths) -> PathBuf {
    paths.root().join("github.json")
}

/// The sign-in saved here, expired or not.
pub fn load(paths: &Paths) -> Result<Option<SignIn>> {
    let path = file(paths);
    match std::fs::read(&path) {
        // The parse error isn't passed on: it could quote the file.
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| Error::Config {
                path,
                message: "It's damaged. Connect GitHub again.".into(),
            }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::io("read", path)(e)),
    }
}

/// Forgets the sign-in; whether there was one.
pub fn disconnect(paths: &Paths) -> Result<bool> {
    let path = file(paths);
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(Error::io("delete", path)(e)),
    }
}

/// The token to use for GitHub here: `RAPTR_GITHUB_TOKEN`, else the saved sign-in, else
/// one from the environment or the `gh` command.
pub fn token(paths: &Paths) -> Option<String> {
    if let Ok(t) = std::env::var("RAPTR_GITHUB_TOKEN")
        && !t.trim().is_empty()
    {
        return Some(t.trim().to_string());
    }
    match load(paths) {
        Ok(Some(s)) if !s.expired() => return Some(s.token),
        Ok(_) => {}
        Err(e) => tracing::warn!("the GitHub sign-in: {e}"),
    }
    crate::blueprint::lock::github_token()
}

/// Checks a token with GitHub and saves it in place of the one before.
pub async fn connect(paths: &Paths, http: &reqwest::Client, token: &str) -> Result<SignIn> {
    connect_at(paths, http, API, token).await
}

async fn connect_at(
    paths: &Paths,
    http: &reqwest::Client,
    api: &str,
    token: &str,
) -> Result<SignIn> {
    let token = token.trim();
    if token.is_empty()
        || !token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err(Error::InvalidState(
            "That isn't a GitHub token. Copy the whole token: it starts with github_pat_ or ghp_."
                .into(),
        ));
    }
    let response = http
        .get(format!("{api}/user"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .bearer_auth(token)
        .send()
        .await
        .map_err(|_| Error::InvalidState("Couldn't reach GitHub to check the token.".into()))?;
    match response.status().as_u16() {
        200 => {}
        401 => {
            return Err(Error::InvalidState(
                "GitHub doesn't accept that token. It may have expired or been deleted; make a new one."
                    .into(),
            ));
        }
        code => {
            return Err(Error::InvalidState(format!(
                "GitHub couldn't check that token (it answered {code}). Use a personal access token, or try again later."
            )));
        }
    }
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string()
    };
    let expires = parse_expiry(&header("github-authentication-token-expiration"));
    let can_write = header("x-oauth-scopes").split(',').any(|scope| {
        let scope = scope.trim();
        !scope.is_empty() && !scope.starts_with("read:") && scope != "user:email"
    });
    #[derive(Deserialize)]
    struct User {
        login: String,
    }
    let user: User = response.json().await?;
    let sign_in = SignIn {
        token: token.to_string(),
        login: user.login,
        expires,
        can_write,
    };
    let text = serde_json::to_vec_pretty(&sign_in).map_err(|e| Error::Other(e.to_string()))?;
    crate::storage::store::write_atomic_private(&file(paths), &text)?;
    Ok(sign_in)
}

/// GitHub writes `2026-12-31 23:59:59 UTC`, or with an offset like `+0200`.
fn parse_expiry(text: &str) -> Option<DateTime<Utc>> {
    let text = text.trim().replace(" UTC", " +0000");
    DateTime::parse_from_str(&text, "%Y-%m-%d %H:%M:%S %z")
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read as _, Write as _};

    /// Answers one request with `response` and gives back what was asked.
    fn answer(response: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let asked = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut got = Vec::new();
            let mut buf = [0u8; 1024];
            while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..n]);
            }
            stream.write_all(response.as_bytes()).unwrap();
            String::from_utf8_lossy(&got).into_owned()
        });
        (url, asked)
    }

    fn block<T>(f: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(f)
    }

    #[test]
    fn a_good_token_is_kept_privately_and_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        let (api, asked) = answer(
            "HTTP/1.1 200 OK\r\ncontent-length: 15\r\nx-oauth-scopes: repo, read:org\r\n\
             github-authentication-token-expiration: 2020-01-02 03:04:05 UTC\r\n\r\n{\"login\":\"ada\"}",
        );
        let http = reqwest::Client::new();
        let s = block(connect_at(&paths, &http, &api, " ghp_abc \n")).unwrap();
        assert_eq!(s.login, "ada");
        assert!(s.can_write && s.expired());
        assert!(asked.join().unwrap().contains("Bearer ghp_abc"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(file(&paths)).unwrap().permissions();
            assert_eq!(mode.mode() & 0o777, 0o600);
        }
        assert_eq!(load(&paths).unwrap().unwrap().token, "ghp_abc");
        assert!(disconnect(&paths).unwrap());
        assert!(!disconnect(&paths).unwrap());
        assert!(load(&paths).unwrap().is_none());
    }

    #[test]
    fn a_refused_token_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        let http = reqwest::Client::new();
        let (api, _asked) = answer("HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\n\r\n");
        assert!(block(connect_at(&paths, &http, &api, "ghp_abc")).is_err());
        assert!(block(connect_at(&paths, &http, "http://127.0.0.1:9", "two words")).is_err());
        assert!(load(&paths).unwrap().is_none());
    }

    #[test]
    fn a_damaged_file_never_shows_its_text() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        std::fs::write(file(&paths), "ghp_secret").unwrap();
        let err = load(&paths).err().unwrap().to_string();
        assert!(!err.contains("ghp_secret"), "{err}");
    }

    #[test]
    fn expiry_is_read_both_ways() {
        assert!(parse_expiry("2026-12-31 23:59:59 UTC").is_some());
        assert!(parse_expiry("2026-12-31 23:59:59 +0200").is_some());
        assert!(parse_expiry("").is_none());
    }
}

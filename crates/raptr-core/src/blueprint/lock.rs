//! `raptr-blueprint.lock`: the exact file each plugin resolves to, with its checksum.
//!
//! Modrinth, Hangar, GeyserMC and `url` plugins are locked in the repo (`raptr blueprint
//! lock`, or "Update plugins" in the app). A plugin from `github` follows the commit
//! that's synced, so it's resolved at sync time and its hash kept with the sync. A jar
//! in the repo (`path`) is pinned by the commit itself.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::Digest as _;

use super::format::{Blueprint, Plugin, Source};
use crate::runtime::download::Checksum;
use crate::{Error, Result};

pub const LOCK_FILE: &str = "raptr-blueprint.lock";

const HANGAR: &str = "https://hangar.papermc.io/api/v1";
const GEYSERMC: &str = "https://download.geysermc.org/v2";
const GITHUB: &str = "https://api.github.com";

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Lock {
    pub format: u32,
    #[serde(default)]
    pub servers: BTreeMap<String, LockedServer>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LockedServer {
    #[serde(default)]
    pub plugins: BTreeMap<String, Pin>,
}

/// One file, exactly.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    /// What the blueprint asked for when it was locked (`modrinth viaversion`); when the
    /// blueprint asks for something else, the lock is out of date.
    pub wants: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The file's name where it comes from.
    pub file: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha512: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// The jar inside an archive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inside: Option<String>,
    /// Needs a GitHub token to download (a private repo's asset).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub private: bool,
}

impl Pin {
    pub fn checksum(&self) -> Option<Checksum> {
        self.sha512
            .clone()
            .map(Checksum::Sha512)
            .or_else(|| self.sha256.clone().map(Checksum::Sha256))
    }
}

impl Lock {
    pub fn parse(text: &str) -> std::result::Result<Lock, String> {
        toml::from_str(text).map_err(|e| {
            format!(
                "{LOCK_FILE} isn't readable: {}",
                super::format::toml_error(text, &e)
            )
        })
    }

    pub fn to_text(&self) -> String {
        let body = toml::to_string_pretty(self).unwrap_or_default();
        format!(
            "# Written by Raptr (`raptr blueprint lock`, or Update plugins in the app). Commit it;\n# don't edit it by hand.\n{body}"
        )
    }

    /// The pin for a server's plugin, when it's still what the blueprint asks for.
    pub fn get(&self, server: &str, plugin: &str, wants: &str) -> Option<&Pin> {
        self.servers
            .get(server)?
            .plugins
            .get(plugin)
            .filter(|p| p.wants == wants)
    }
}

/// The blueprint's commit, for plugins built from the same repo: its `owner/name` on
/// GitHub, and the commit synced.
#[derive(Debug, Clone)]
pub struct Commit {
    pub repo: String,
    pub sha: String,
}

/// `https://github.com/owner/name(.git)`, `git@github.com:owner/name.git` → `owner/name`.
pub fn github_repo_of(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("http://github.com/"))
        .or_else(|| url.strip_prefix("git@github.com:"))
        .or_else(|| url.strip_prefix("ssh://git@github.com/"))?;
    let rest = rest.trim_end_matches('/').trim_end_matches(".git");
    let mut parts = rest.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    (!owner.is_empty() && !name.is_empty()).then(|| format!("{owner}/{name}"))
}

/// What a server's plugins are looked up for: its loaders and game version.
#[derive(Debug, Clone, Default)]
pub struct Fit {
    pub loaders: Vec<String>,
    pub game_version: String,
}

/// Whether a plugin is locked in the repo (otherwise it's resolved at sync time).
pub fn lockable(plugin: &Plugin) -> bool {
    matches!(
        plugin.source(),
        Ok(Source::Modrinth(_) | Source::Hangar(_) | Source::GeyserMc(_) | Source::Url(_))
    )
}

/// The fingerprint of what a plugin asks for, on a server that fits `fit`.
pub fn wants(plugin: &Plugin, fit: &Fit) -> String {
    let source = match plugin.source() {
        Ok(Source::Modrinth(p)) => format!("modrinth {p}"),
        Ok(Source::Hangar(p)) => format!("hangar {p}"),
        Ok(Source::GeyserMc(p)) => format!("geysermc {p}"),
        Ok(Source::GitHub(r)) => format!(
            "github {r} {}",
            plugin
                .release
                .as_deref()
                .map(|t| format!("release {t} {}", plugin.asset.as_deref().unwrap_or("")))
                .unwrap_or_else(|| format!(
                    "artifact {}",
                    plugin.artifact.as_deref().unwrap_or("")
                ))
        ),
        Ok(Source::Url(u)) => format!("url {u} {}", plugin.sha512.as_deref().unwrap_or("")),
        Ok(Source::Path(p)) => format!("path {p}"),
        Err(_) => String::new(),
    };
    let mut out = source;
    if let Some(v) = &plugin.version {
        out.push_str(&format!(" {v}"));
    } else if !fit.game_version.is_empty() {
        out.push_str(&format!(" for {}", fit.game_version));
    }
    let loader = plugin
        .loader
        .clone()
        .unwrap_or_else(|| fit.loaders.join(","));
    if !loader.is_empty() {
        out.push_str(&format!(" on {loader}"));
    }
    out
}

/// Looks a plugin up where it comes from. Not for `path` plugins.
pub async fn resolve(
    http: &reqwest::Client,
    plugin: &Plugin,
    fit: &Fit,
    github_token: Option<&str>,
    at: Option<&Commit>,
) -> Result<Pin> {
    let loaders = match &plugin.loader {
        Some(l) => vec![l.clone()],
        None => fit.loaders.clone(),
    };
    let wants = wants(plugin, fit);
    let source = plugin.source().map_err(Error::InvalidState)?;
    let pin = match source {
        Source::Modrinth(project) => {
            let f = crate::minecraft::modrinth::resolve_file(
                http,
                &loaders,
                &fit.game_version,
                project,
                plugin.version.as_deref(),
            )
            .await?;
            let Checksum::Sha512(sha512) = f.checksum else {
                unreachable!("resolve_file gives SHA-512")
            };
            Pin {
                wants,
                version: Some(f.version),
                file: f.filename,
                url: f.url,
                sha512: Some(sha512),
                sha256: None,
                inside: None,
                private: false,
            }
        }
        Source::Hangar(project) => hangar(http, project, plugin, &loaders, fit, wants).await?,
        Source::GeyserMc(project) => geysermc(http, project, plugin, &loaders, wants).await?,
        Source::Url(url) => Pin {
            wants,
            version: None,
            file: file_name_of(url),
            url: url.to_string(),
            sha512: plugin.sha512.clone(),
            sha256: None,
            inside: None,
            private: false,
        },
        Source::GitHub(repo) if plugin.artifact.is_some() => {
            github_artifact(http, repo, plugin, github_token, at, wants).await?
        }
        Source::GitHub(repo) => github_release(http, repo, plugin, github_token, wants).await?,
        Source::Path(_) => {
            return Err(Error::InvalidState(
                "A jar in the repo isn't looked up anywhere.".into(),
            ));
        }
    };
    Ok(Pin {
        inside: plugin.inside.clone().or(pin.inside),
        ..pin
    })
}

/// Locks every lockable plugin of every server. Pins still right are kept unless
/// `update`; `fit` gives each server's loaders and version.
pub async fn lock(
    http: &reqwest::Client,
    blueprint: &Blueprint,
    old: &Lock,
    fit: impl Fn(&str) -> Fit,
    update: bool,
) -> Result<(Lock, Vec<String>)> {
    let mut lock = Lock {
        format: 1,
        servers: BTreeMap::new(),
    };
    let mut changes = Vec::new();
    for (name, server) in &blueprint.servers {
        let fit = fit(name);
        let mut locked = LockedServer::default();
        for plugin_name in &server.plugins {
            let Some(plugin) = blueprint.plugins.get(plugin_name) else {
                continue;
            };
            if !lockable(plugin) {
                continue;
            }
            let want = wants(plugin, &fit);
            let kept = old.get(name, plugin_name, &want).filter(|_| !update);
            let pin = match kept {
                Some(pin) => pin.clone(),
                None => resolve(http, plugin, &fit, None, None)
                    .await
                    .map_err(|e| Error::InvalidState(format!("{name}'s {plugin_name}: {e}")))?,
            };
            let before = old
                .servers
                .get(name)
                .and_then(|s| s.plugins.get(plugin_name));
            match before {
                None => changes.push(format!(
                    "{name}: {plugin_name} {}",
                    pin.version.as_deref().unwrap_or(&pin.file)
                )),
                Some(b)
                    if b.file != pin.file || b.sha512 != pin.sha512 || b.sha256 != pin.sha256 =>
                {
                    changes.push(format!(
                        "{name}: {plugin_name} {} → {}",
                        b.version.as_deref().unwrap_or(&b.file),
                        pin.version.as_deref().unwrap_or(&pin.file)
                    ))
                }
                _ => {}
            }
            locked.plugins.insert(plugin_name.clone(), pin);
        }
        if !locked.plugins.is_empty() {
            lock.servers.insert(name.clone(), locked);
        }
    }
    Ok((lock, changes))
}

fn file_name_of(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    path.rsplit('/').next().unwrap_or("plugin.jar").to_string()
}

fn offline(what: &str) -> impl Fn(reqwest::Error) -> Error + '_ {
    move |e| {
        if e.is_connect() || e.is_timeout() {
            Error::InvalidState(format!(
                "Couldn't reach {what}. Check the internet connection."
            ))
        } else {
            Error::Http(e)
        }
    }
}

// ---- Hangar ----

#[derive(Deserialize)]
struct HangarPage {
    result: Vec<HangarVersion>,
}

#[derive(Deserialize)]
struct HangarVersion {
    name: String,
    #[serde(default)]
    downloads: BTreeMap<String, HangarDownload>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HangarDownload {
    #[serde(default)]
    file_info: Option<HangarFile>,
    #[serde(default)]
    download_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HangarFile {
    name: String,
    sha256_hash: String,
}

fn hangar_platform(loaders: &[String]) -> &'static str {
    if loaders.iter().any(|l| l == "velocity") {
        "VELOCITY"
    } else if loaders
        .iter()
        .any(|l| l == "bungeecord" || l == "waterfall")
    {
        "WATERFALL"
    } else {
        "PAPER"
    }
}

async fn hangar(
    http: &reqwest::Client,
    project: &str,
    plugin: &Plugin,
    loaders: &[String],
    fit: &Fit,
    wants: String,
) -> Result<Pin> {
    let platform = hangar_platform(loaders);
    let version: HangarVersion = match &plugin.version {
        Some(v) => {
            http.get(format!("{HANGAR}/projects/{project}/versions/{v}"))
                .send()
                .await
                .map_err(offline("Hangar"))?
                .error_for_status()
                .map_err(|_| {
                    Error::InvalidState(format!("Hangar's {project} has no version {v}."))
                })?
                .json()
                .await?
        }
        None => {
            let mut query = vec![
                ("limit", "1".to_string()),
                ("channel", "Release".to_string()),
                ("platform", platform.to_string()),
            ];
            if !fit.game_version.is_empty() {
                query.push(("platformVersion", fit.game_version.clone()));
            }
            let page: HangarPage = http
                .get(format!("{HANGAR}/projects/{project}/versions"))
                .query(&query)
                .send()
                .await
                .map_err(offline("Hangar"))?
                .error_for_status()
                .map_err(|_| Error::InvalidState(format!("Hangar has no project {project}.")))?
                .json()
                .await?;
            page.result.into_iter().next().ok_or_else(|| {
                Error::InvalidState(format!(
                    "Hangar's {project} has no release for {platform} {}.",
                    fit.game_version
                ))
            })?
        }
    };
    let download = version.downloads.get(platform).ok_or_else(|| {
        Error::InvalidState(format!(
            "Hangar's {project} {} isn't for {platform}.",
            version.name
        ))
    })?;
    let (Some(file), Some(url)) = (&download.file_info, &download.download_url) else {
        return Err(Error::InvalidState(format!(
            "Hangar's {project} only links to a download elsewhere; use url with sha512 for it."
        )));
    };
    Ok(Pin {
        wants,
        version: Some(version.name.clone()),
        file: file.name.clone(),
        url: url.clone(),
        sha512: None,
        sha256: Some(file.sha256_hash.to_ascii_lowercase()),
        inside: None,
        private: false,
    })
}

// ---- GeyserMC ----

#[derive(Deserialize)]
struct GeyserBuild {
    version: String,
    build: u64,
    downloads: BTreeMap<String, GeyserDownload>,
}

#[derive(Deserialize)]
struct GeyserDownload {
    name: String,
    sha256: String,
}

fn geyser_platform(loaders: &[String]) -> &'static str {
    let has = |l: &str| loaders.iter().any(|x| x == l);
    if has("velocity") {
        "velocity"
    } else if has("bungeecord") || has("waterfall") {
        "bungeecord"
    } else if has("fabric") {
        "fabric"
    } else if has("neoforge") {
        "neoforge"
    } else {
        "spigot"
    }
}

async fn geysermc(
    http: &reqwest::Client,
    project: &str,
    plugin: &Plugin,
    loaders: &[String],
    wants: String,
) -> Result<Pin> {
    let version = plugin.version.as_deref().unwrap_or("latest");
    let build: GeyserBuild = http
        .get(format!(
            "{GEYSERMC}/projects/{project}/versions/{version}/builds/latest"
        ))
        .send()
        .await
        .map_err(offline("GeyserMC"))?
        .error_for_status()
        .map_err(|_| Error::InvalidState(format!("GeyserMC has no {project} {version}.")))?
        .json()
        .await?;
    let platform = geyser_platform(loaders);
    let download = build.downloads.get(platform).ok_or_else(|| {
        Error::InvalidState(format!("GeyserMC's {project} has no build for {platform}."))
    })?;
    Ok(Pin {
        wants,
        version: Some(format!("{} build {}", build.version, build.build)),
        file: download.name.clone(),
        url: format!(
            "{GEYSERMC}/projects/{project}/versions/{}/builds/{}/downloads/{platform}",
            build.version, build.build
        ),
        sha512: None,
        sha256: Some(download.sha256.to_ascii_lowercase()),
        inside: None,
        private: false,
    })
}

// ---- GitHub ----

#[derive(Deserialize)]
struct GitHubRelease {
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Deserialize)]
struct GitHubAsset {
    name: String,
    /// The API's address for it (works with a token, for private repos).
    url: String,
    browser_download_url: String,
    /// `sha256:<hex>`, on assets uploaded since GitHub started keeping it.
    #[serde(default)]
    digest: Option<String>,
}

/// A GitHub token for private repos: `RAPTR_GITHUB_TOKEN`, `GH_TOKEN` or `GITHUB_TOKEN`,
/// else the `gh` command's sign-in when it's installed.
pub fn github_token() -> Option<String> {
    for name in ["RAPTR_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN"] {
        if let Ok(v) = std::env::var(name)
            && !v.trim().is_empty()
        {
            return Some(v.trim().to_string());
        }
    }
    let out = std::process::Command::new("gh")
        .args(["auth", "token"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let token = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (out.status.success() && !token.is_empty()).then_some(token)
}

fn github_get(http: &reqwest::Client, url: &str, token: Option<&str>) -> reqwest::RequestBuilder {
    let req = http
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    match token {
        Some(t) => req.bearer_auth(t),
        None => req,
    }
}

/// GitHub's answer, or why it wouldn't show `repo`'s `what`.
fn allowed(response: reqwest::Response, repo: &str, what: &str) -> Result<reqwest::Response> {
    let used_up = response
        .headers()
        .get("x-ratelimit-remaining")
        .is_some_and(|left| left == "0");
    match response.status().as_u16() {
        401 => Err(Error::InvalidState(
            "GitHub turned down this machine's sign-in: its token may have expired or been deleted. Connect GitHub again (in the app, or with `raptr github login`).".into(),
        )),
        403 | 429 if used_up => Err(Error::InvalidState(
            "GitHub has had too many requests from this machine. Try again in an hour; connecting GitHub (in the app, or with `raptr github login`) allows many more.".into(),
        )),
        403 | 404 => Err(Error::InvalidState(format!(
            "This machine can't read {repo}'s {what} on GitHub. Check the name, and that its GitHub sign-in includes the repo, with read access to Contents and Actions."
        ))),
        _ => Ok(response.error_for_status()?),
    }
}

/// Whether `token` reads a repo that's private. One it can't read at all isn't: there's
/// nothing it could give away.
pub(crate) async fn is_private(http: &reqwest::Client, repo: &str, token: &str) -> Result<bool> {
    #[derive(Deserialize)]
    struct Repo {
        private: bool,
    }
    let response = github_get(http, &format!("{GITHUB}/repos/{repo}"), Some(token))
        .send()
        .await
        .map_err(offline("GitHub"))?;
    if matches!(response.status().as_u16(), 401 | 404) {
        return Ok(false);
    }
    let found: Repo = allowed(response, repo, "details")?.json().await?;
    Ok(found.private)
}

async fn github_release(
    http: &reqwest::Client,
    repo: &str,
    plugin: &Plugin,
    token: Option<&str>,
    wants: String,
) -> Result<Pin> {
    let (Some(tag), Some(asset_name)) = (&plugin.release, &plugin.asset) else {
        return Err(Error::InvalidState(
            "GitHub Actions artifacts aren't supported yet; use a release.".into(),
        ));
    };
    let response = github_get(
        http,
        &format!("{GITHUB}/repos/{repo}/releases/tags/{tag}"),
        token,
    )
    .send()
    .await
    .map_err(offline("GitHub"))?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(Error::InvalidState(if token.is_some() {
            format!("GitHub has no release {tag:?} in {repo} that this sign-in can see.")
        } else {
            format!(
                "GitHub has no release {tag:?} in {repo}. If the repo is private, connect GitHub on this machine (in the app, or with `raptr github login`)."
            )
        }));
    }
    let release: GitHubRelease = allowed(response, repo, "releases")?.json().await?;
    let asset = release
        .assets
        .into_iter()
        .find(|a| super::format::glob_match(asset_name, &a.name))
        .ok_or_else(|| {
            Error::InvalidState(format!("{repo}'s release {tag:?} has no {asset_name:?}."))
        })?;
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .map(str::to_ascii_lowercase);
    Ok(Pin {
        wants,
        version: Some(tag.clone()),
        file: asset.name.clone(),
        url: if token.is_some() {
            asset.url
        } else {
            asset.browser_download_url
        },
        sha512: None,
        sha256,
        inside: None,
        private: token.is_some(),
    })
}

#[derive(Deserialize)]
struct WorkflowRuns {
    #[serde(default)]
    workflow_runs: Vec<WorkflowRun>,
}

#[derive(Deserialize)]
struct WorkflowRun {
    id: u64,
    #[serde(default)]
    head_sha: String,
    #[serde(default)]
    head_branch: Option<String>,
    #[serde(default)]
    event: String,
    #[serde(default)]
    head_repository: Option<RunRepo>,
}

#[derive(Deserialize)]
struct RunRepo {
    #[serde(default)]
    full_name: String,
}

#[derive(Deserialize)]
struct RepoInfo {
    default_branch: String,
}

impl WorkflowRun {
    /// A run of a push to the repo itself (never a pull request, which anyone with a
    /// fork can open), on `branch` when it's given.
    fn trusted(&self, repo: &str, branch: Option<&str>) -> bool {
        self.event == "push"
            && self
                .head_repository
                .as_ref()
                .is_none_or(|r| r.full_name.eq_ignore_ascii_case(repo))
            && branch.is_none_or(|b| self.head_branch.as_deref() == Some(b))
    }
}

#[derive(Deserialize)]
struct Artifacts {
    #[serde(default)]
    artifacts: Vec<Artifact>,
}

#[derive(Deserialize)]
struct Artifact {
    name: String,
    archive_download_url: String,
    #[serde(default)]
    expired: bool,
    /// `sha256:<hex>` of the zip.
    #[serde(default)]
    digest: Option<String>,
}

/// An Actions artifact: from a push run for the blueprint's own commit when the plugin
/// is built in the same repo, otherwise from the newest successful push run on the
/// repo's default branch that has it. Runs for pull requests and other branches are
/// never used: anyone can open a pull request from a fork.
async fn github_artifact(
    http: &reqwest::Client,
    repo: &str,
    plugin: &Plugin,
    token: Option<&str>,
    at: Option<&Commit>,
    wants: String,
) -> Result<Pin> {
    let name = plugin.artifact.as_deref().unwrap_or_default();
    let Some(token) = token else {
        return Err(Error::InvalidState(
            "GitHub only gives Actions artifacts to someone signed in: connect GitHub on this machine (in the app, or with `raptr github login`).".into(),
        ));
    };
    let same_repo = at.filter(|c| c.repo.eq_ignore_ascii_case(repo));
    let mut url =
        format!("{GITHUB}/repos/{repo}/actions/runs?status=success&event=push&per_page=15");
    let branch = match same_repo {
        Some(c) => {
            url.push_str(&format!("&head_sha={}", c.sha));
            None
        }
        None => {
            let response = github_get(http, &format!("{GITHUB}/repos/{repo}"), Some(token))
                .send()
                .await
                .map_err(offline("GitHub"))?;
            let info: RepoInfo = allowed(response, repo, "details")?.json().await?;
            Some(info.default_branch)
        }
    };
    let mut runs_req = github_get(http, &url, Some(token));
    if let Some(b) = &branch {
        runs_req = runs_req.query(&[("branch", b)]);
    }
    let response = runs_req.send().await.map_err(offline("GitHub"))?;
    let runs: WorkflowRuns = allowed(response, repo, "Actions runs")?.json().await?;
    for run in runs
        .workflow_runs
        .iter()
        .filter(|r| r.trusted(repo, branch.as_deref()))
    {
        let list: Artifacts = github_get(
            http,
            &format!("{GITHUB}/repos/{repo}/actions/runs/{}/artifacts", run.id),
            Some(token),
        )
        .send()
        .await
        .map_err(offline("GitHub"))?
        .error_for_status()?
        .json()
        .await?;
        if let Some(a) = list
            .artifacts
            .into_iter()
            .find(|a| !a.expired && super::format::glob_match(name, &a.name))
        {
            return Ok(Pin {
                wants,
                version: Some(format!(
                    "run {} ({})",
                    run.id,
                    &run.head_sha[..run.head_sha.len().min(7)]
                )),
                file: format!("{}.zip", a.name),
                url: a.archive_download_url,
                sha512: None,
                sha256: a
                    .digest
                    .as_deref()
                    .and_then(|d| d.strip_prefix("sha256:"))
                    .map(str::to_ascii_lowercase),
                inside: None,
                private: true,
            });
        }
    }
    Err(Error::InvalidState(match same_repo {
        Some(c) => format!(
            "No successful Actions run for {} has an artifact {name:?} (it may still be building, or have expired).",
            &c.sha[..c.sha.len().min(7)]
        ),
        None => format!(
            "No recent successful Actions run on {repo}'s {} branch has an artifact {name:?}.",
            branch.as_deref().unwrap_or("default")
        ),
    }))
}

// ---- Downloading ----

/// The GitHub API address a private pin downloads from, rebuilt from the repo the
/// blueprint names and the pin's asset or artifact id. The pin's own URL is never
/// trusted with a sign-in: it comes from the repo's files.
fn github_download(pin_url: &str, repo: &str) -> Result<String> {
    let bad = || {
        Error::InvalidState(format!(
            "The lock's download for {repo} isn't one of {repo}'s GitHub releases or Actions artifacts."
        ))
    };
    let rest = pin_url
        .strip_prefix(&format!("{GITHUB}/repos/"))
        .ok_or_else(bad)?;
    let parts: Vec<&str> = rest.split('/').collect();
    let (owner, name, tail) = match parts.as_slice() {
        [owner, name, tail @ ..] => (*owner, *name, tail),
        _ => return Err(bad()),
    };
    if !format!("{owner}/{name}").eq_ignore_ascii_case(repo) {
        return Err(bad());
    }
    let (owner, name) = repo.split_once('/').ok_or_else(bad)?;
    let plain = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    let id = |s: &str| !s.is_empty() && s.len() <= 20 && s.chars().all(|c| c.is_ascii_digit());
    if !plain(owner) || !plain(name) {
        return Err(bad());
    }
    match tail {
        ["releases", "assets", n] if id(n) => {
            Ok(format!("{GITHUB}/repos/{owner}/{name}/releases/assets/{n}"))
        }
        ["actions", "artifacts", n, "zip"] if id(n) => Ok(format!(
            "{GITHUB}/repos/{owner}/{name}/actions/artifacts/{n}/zip"
        )),
        _ => Err(bad()),
    }
}

/// Downloads a pin into `cache` (once: files are kept by their hash) and returns the
/// file to install: the download itself, or the jar `inside` it. A file whose hash
/// doesn't match is never kept. `github` is the repo of a `github` plugin: only its
/// pins download with the GitHub sign-in, and only from GitHub's API.
pub async fn fetch(
    http: &reqwest::Client,
    pin: &Pin,
    github: Option<&str>,
    token: Option<&str>,
    cache: &Path,
) -> Result<(PathBuf, Pin)> {
    let mut pin = pin.clone();
    if !pin.url.starts_with("https://") {
        return Err(Error::InvalidState(format!(
            "{} isn't an https:// address, so it isn't downloaded.",
            pin.url
        )));
    }
    let authed = match (pin.private, github) {
        (false, _) => None,
        (true, Some(repo)) => Some(github_download(&pin.url, repo)?),
        (true, None) => {
            return Err(Error::InvalidState(
                "Only a plugin from github downloads with the GitHub sign-in.".into(),
            ));
        }
    };
    tokio::fs::create_dir_all(cache)
        .await
        .map_err(Error::io("create folder", cache))?;
    let known = pin
        .sha512
        .as_deref()
        .map(|h| format!("sha512-{}", h.to_ascii_lowercase()))
        .or_else(|| {
            pin.sha256
                .as_deref()
                .map(|h| format!("sha256-{}", h.to_ascii_lowercase()))
        });
    let cached = known.as_ref().map(|k| cache.join(k));
    let download = match cached.as_ref().filter(|c| c.is_file()) {
        Some(c) => c.clone(),
        None => {
            let part = cache.join(format!(
                "download-{}-{}.part",
                std::process::id(),
                rand_suffix()
            ));
            let req = match &authed {
                Some(url) => {
                    github_get(http, url, token).header("Accept", "application/octet-stream")
                }
                None => http.get(&pin.url),
            };
            let result = save(req, &part, pin.checksum().as_ref(), &pin.url).await;
            let sha256 = match result {
                Ok(h) => h,
                Err(e) => {
                    let _ = tokio::fs::remove_file(&part).await;
                    return Err(e);
                }
            };
            if pin.checksum().is_none() {
                // Kept with the sync, so rolling back gets this exact file.
                pin.sha256 = Some(sha256.clone());
            }
            let dest = cached.unwrap_or_else(|| cache.join(format!("sha256-{sha256}")));
            tokio::fs::rename(&part, &dest)
                .await
                .map_err(Error::io("move", &dest))?;
            dest
        }
    };
    let inside = pin.inside.clone();
    match &inside {
        None => Ok((download, pin)),
        Some(inside) => {
            let out = cache.join(format!(
                "{}-{}",
                download.file_name().unwrap_or_default().to_string_lossy(),
                inside.replace(['/', '\\'], "_")
            ));
            if out.is_file() {
                return Ok((out, pin));
            }
            let (from, to, inside) = (download.clone(), out.clone(), inside.clone());
            tokio::task::spawn_blocking(move || extract_one(&from, &inside, &to))
                .await
                .map_err(|e| Error::Other(e.to_string()))??;
            Ok((out, pin))
        }
    }
}

fn rand_suffix() -> u64 {
    let mut b = [0u8; 8];
    let _ = getrandom::fill(&mut b);
    u64::from_le_bytes(b)
}

/// Streams a response to `dest`, checking `checksum`; returns its SHA-256.
async fn save(
    req: reqwest::RequestBuilder,
    dest: &Path,
    checksum: Option<&Checksum>,
    url: &str,
) -> Result<String> {
    use futures_util::StreamExt as _;
    use tokio::io::AsyncWriteExt as _;
    let response = req.send().await?.error_for_status()?;
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .await
        .map_err(Error::io("create", dest))?;
    let mut sha256 = sha2::Sha256::new();
    let mut sha512 = sha2::Sha512::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        sha256.update(&chunk);
        sha512.update(&chunk);
        file.write_all(&chunk)
            .await
            .map_err(Error::io("write", dest))?;
    }
    file.flush().await.map_err(Error::io("write", dest))?;
    let got256 = hex::encode(sha256.finalize());
    let got512 = hex::encode(sha512.finalize());
    let ok = match checksum {
        Some(Checksum::Sha256(h)) => h.eq_ignore_ascii_case(&got256),
        Some(Checksum::Sha512(h)) => h.eq_ignore_ascii_case(&got512),
        Some(_) | None => true,
    };
    if !ok {
        return Err(Error::Checksum(url.to_string()));
    }
    Ok(got256)
}

/// The most a jar taken out of an archive may be: far more than any plugin or server
/// jar, far less than a zip bomb.
const MAX_INSIDE_BYTES: u64 = 512 * 1024 * 1024;

/// Reads one archive entry, refusing one bigger than [`MAX_INSIDE_BYTES`].
fn read_capped(entry: impl Read, inside: &str, archive: &Path) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    entry
        .take(MAX_INSIDE_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(Error::io("read", archive))?;
    if buf.len() as u64 > MAX_INSIDE_BYTES {
        return Err(Error::InvalidState(format!(
            "{inside} in the download is bigger than {} MB, so it isn't taken out.",
            MAX_INSIDE_BYTES / 1024 / 1024
        )));
    }
    Ok(buf)
}

/// Takes the file `inside` out of a `.zip` or `.tar.gz`: by its path in the archive,
/// or by its name anywhere in it.
fn extract_one(archive: &Path, inside: &str, to: &Path) -> Result<()> {
    let matches = |path: &str| {
        let path = path.trim_start_matches("./");
        path == inside || path.rsplit('/').next() == Some(inside)
    };
    let mut head = [0u8; 4];
    let mut f = std::fs::File::open(archive).map_err(Error::io("open", archive))?;
    let n = f.read(&mut head).map_err(Error::io("read", archive))?;
    let bytes = if n >= 2 && head[..2] == [0x50, 0x4b] {
        let mut zip =
            zip::ZipArchive::new(std::fs::File::open(archive).map_err(Error::io("open", archive))?)
                .map_err(|e| Error::Other(format!("not a readable zip: {e}")))?;
        let name = (0..zip.len())
            .filter_map(|i| {
                zip.by_index(i)
                    .ok()
                    .and_then(|f| f.name().ok().map(|n| n.to_string()))
            })
            .find(|n| matches(n))
            .ok_or_else(|| Error::InvalidState(format!("There's no {inside} in the download.")))?;
        let entry = zip
            .by_name(&name)
            .map_err(|e| Error::Other(e.to_string()))?;
        read_capped(entry, inside, archive)?
    } else if n >= 2 && head[..2] == [0x1f, 0x8b] {
        let file = std::fs::File::open(archive).map_err(Error::io("open", archive))?;
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
        let mut found = None;
        for entry in tar.entries().map_err(Error::io("read", archive))? {
            let entry = entry.map_err(Error::io("read", archive))?;
            let path = entry
                .path()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            if entry.header().entry_type().is_file() && matches(&path) {
                found = Some(read_capped(entry, inside, archive)?);
                break;
            }
        }
        found.ok_or_else(|| Error::InvalidState(format!("There's no {inside} in the download.")))?
    } else {
        return Err(Error::InvalidState(format!(
            "The download isn't a .zip or .tar.gz, so there's no {inside} to take out of it."
        )));
    };
    crate::storage::store::write_atomic(to, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wants_changes_with_what_is_asked() {
        let fit = Fit {
            loaders: vec!["paper".into()],
            game_version: "26.3".into(),
        };
        let mut p = Plugin {
            modrinth: Some("viaversion".into()),
            ..Default::default()
        };
        assert_eq!(wants(&p, &fit), "modrinth viaversion for 26.3 on paper");
        p.version = Some("5.12.2".into());
        assert_eq!(wants(&p, &fit), "modrinth viaversion 5.12.2 on paper");
    }

    #[test]
    fn lock_round_trips() {
        let mut lock = Lock {
            format: 1,
            ..Default::default()
        };
        lock.servers
            .entry("game".into())
            .or_default()
            .plugins
            .insert(
                "luckperms".into(),
                Pin {
                    wants: "modrinth luckperms".into(),
                    version: Some("5.5".into()),
                    file: "LuckPerms.jar".into(),
                    url: "https://cdn.modrinth.com/x".into(),
                    sha512: Some("ab".into()),
                    sha256: None,
                    inside: None,
                    private: false,
                },
            );
        let text = lock.to_text();
        assert!(text.starts_with("# Written by Raptr"));
        assert_eq!(Lock::parse(&text).unwrap(), lock);
        assert!(
            lock.get("game", "luckperms", "modrinth luckperms")
                .is_some()
        );
        assert!(
            lock.get("game", "luckperms", "modrinth luckperms 6")
                .is_none()
        );
    }

    fn pin(url: &str, private: bool) -> Pin {
        Pin {
            wants: "x".into(),
            version: None,
            file: "a.jar".into(),
            url: url.into(),
            sha512: None,
            sha256: Some("00".into()),
            inside: None,
            private,
        }
    }

    #[test]
    fn the_github_sign_in_only_goes_to_githubs_api_for_the_plugins_repo() {
        // Rebuilt from the repo and the id, whatever else the lock says.
        assert_eq!(
            github_download(
                "https://api.github.com/repos/Me/Mine/releases/assets/123",
                "me/mine"
            )
            .unwrap(),
            "https://api.github.com/repos/me/mine/releases/assets/123"
        );
        assert_eq!(
            github_download(
                "https://api.github.com/repos/me/mine/actions/artifacts/9/zip",
                "me/mine"
            )
            .unwrap(),
            "https://api.github.com/repos/me/mine/actions/artifacts/9/zip"
        );
        for bad in [
            "https://evil.example/repos/me/mine/releases/assets/123",
            "http://api.github.com/repos/me/mine/releases/assets/123",
            "https://api.github.com/repos/someone/else/releases/assets/123",
            "https://api.github.com/repos/me/mine/releases/assets/123/../../x",
            "https://api.github.com/repos/me/mine/releases/assets/12a",
            "https://api.github.com.evil.example/repos/me/mine/releases/assets/1",
        ] {
            assert!(github_download(bad, "me/mine").is_err(), "{bad}");
        }
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let http = reqwest::Client::new();
        // Never over http, and a private pin only for a github plugin.
        let err = rt
            .block_on(fetch(
                &http,
                &pin("http://x.example/a.jar", false),
                None,
                None,
                dir.path(),
            ))
            .unwrap_err();
        assert!(err.to_string().contains("https"), "{err}");
        let err = rt
            .block_on(fetch(
                &http,
                &pin("https://evil.example/a.jar", true),
                None,
                Some("token"),
                dir.path(),
            ))
            .unwrap_err();
        assert!(err.to_string().contains("github"), "{err}");
        let err = rt
            .block_on(fetch(
                &http,
                &pin("https://evil.example/a.jar", true),
                Some("me/mine"),
                Some("token"),
                dir.path(),
            ))
            .unwrap_err();
        assert!(err.to_string().contains("isn't one of"), "{err}");
    }

    #[test]
    fn only_pushes_to_the_repo_itself_give_artifacts() {
        let run = |event: &str, branch: &str, repo: &str| WorkflowRun {
            id: 1,
            head_sha: "abc".into(),
            head_branch: Some(branch.into()),
            event: event.into(),
            head_repository: Some(RunRepo {
                full_name: repo.into(),
            }),
        };
        assert!(run("push", "main", "me/mine").trusted("me/mine", Some("main")));
        assert!(run("push", "dev", "me/mine").trusted("me/mine", None));
        assert!(!run("pull_request", "main", "me/mine").trusted("me/mine", Some("main")));
        assert!(!run("push", "feature", "me/mine").trusted("me/mine", Some("main")));
        assert!(!run("push", "main", "fork/mine").trusted("me/mine", Some("main")));
    }

    #[test]
    fn takes_a_jar_out_of_archives() {
        let dir = tempfile::tempdir().unwrap();
        // tar.gz with server/core.jar
        let tgz = dir.path().join("a.tar.gz");
        {
            let f = std::fs::File::create(&tgz).unwrap();
            let gz = flate2::write::GzEncoder::new(f, flate2::Compression::fast());
            let mut tar = tar::Builder::new(gz);
            let data = b"jar bytes";
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            tar.append_data(&mut header, "build/core.jar", &data[..])
                .unwrap();
            tar.into_inner().unwrap().finish().unwrap();
        }
        let out = dir.path().join("out.jar");
        extract_one(&tgz, "core.jar", &out).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"jar bytes");
        assert!(extract_one(&tgz, "other.jar", &dir.path().join("x")).is_err());

        let z = dir.path().join("a.zip");
        {
            let mut w = zip::ZipWriter::new(std::fs::File::create(&z).unwrap());
            w.start_file(
                "AnchoredSurvival.jar",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            std::io::Write::write_all(&mut w, b"zip jar").unwrap();
            w.finish().unwrap();
        }
        let out = dir.path().join("out2.jar");
        extract_one(&z, "AnchoredSurvival.jar", &out).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"zip jar");
    }
}

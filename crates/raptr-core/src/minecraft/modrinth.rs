//! Plugins, mods and datapacks from Modrinth.
//!
//! What a server takes comes from its recipe's `[[addons]]` (kind, loaders, folder).
//! Installed add-ons aren't tracked in a list: each file is looked up on Modrinth by its
//! hash, so a jar dropped in by hand is recognised too, and updates are checked the
//! same way. Updating or removing moves the old file to the server's trash.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use sha1::Digest as _;

use crate::catalog::recipe::{AddonKind, Addons};
use crate::runtime::download::{self, Checksum};
use crate::storage::paths::Paths;
use crate::storage::trash;
use crate::{Error, Result};

const API: &str = "https://api.modrinth.com/v2";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Relevance,
    Downloads,
    Updated,
}

impl Sort {
    fn index(self) -> &'static str {
        match self {
            Sort::Relevance => "relevance",
            Sort::Downloads => "downloads",
            Sort::Updated => "updated",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct AddonHit {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub downloads: u64,
    #[serde(default)]
    pub icon_url: Option<String>,
}

#[derive(Deserialize)]
struct SearchResponse {
    hits: Vec<AddonHit>,
}

#[derive(Debug, Clone, Deserialize)]
struct Version {
    id: String,
    project_id: String,
    version_number: String,
    files: Vec<VersionFile>,
    #[serde(default)]
    dependencies: Vec<Dependency>,
}

#[derive(Debug, Clone, Deserialize)]
struct VersionFile {
    url: String,
    filename: String,
    primary: bool,
    hashes: HashMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
struct Dependency {
    project_id: Option<String>,
    dependency_type: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Project {
    id: String,
    title: String,
    #[serde(default)]
    icon_url: Option<String>,
    #[serde(default)]
    slug: String,
}

/// An add-on file in the server, and what Modrinth knows about it.
#[derive(Debug, Clone)]
pub struct Installed {
    pub kind: AddonKind,
    pub file: String,
    pub enabled: bool,
    /// Set when Modrinth recognises the file.
    pub project_id: Option<String>,
    pub title: Option<String>,
    pub slug: Option<String>,
    pub icon_url: Option<String>,
    pub version: Option<String>,
    /// A newer version for this server's game version and loader.
    pub update: Option<String>,
    sha1: String,
}

impl Installed {
    pub fn name(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.file)
    }
}

/// The folder an add-on kind goes in. Datapacks go in the world's `datapacks` folder,
/// using `level-name` from server.properties.
pub fn folder(addons: &Addons, server: &Path) -> PathBuf {
    match addons.kind {
        AddonKind::Datapack => {
            let level = std::fs::read_to_string(server.join("server.properties"))
                .ok()
                .and_then(|text| {
                    text.lines()
                        .find_map(|l| l.strip_prefix("level-name=").map(|v| v.trim().to_string()))
                })
                .filter(|v| !v.is_empty() && !v.contains("..") && !v.starts_with('/'))
                .unwrap_or_else(|| "world".into());
            server.join(level).join("datapacks")
        }
        _ => server.join(
            addons
                .folder
                .as_deref()
                .unwrap_or(addons.kind.default_folder()),
        ),
    }
}

fn extension(kind: AddonKind) -> &'static str {
    match kind {
        AddonKind::Datapack => ".zip",
        _ => ".jar",
    }
}

/// A plain file name with the kind's extension (or the same plus ".disabled").
fn check_file(kind: AddonKind, name: &str) -> Result<()> {
    let base = name.strip_suffix(".disabled").unwrap_or(name);
    if base.ends_with(extension(kind)) && !name.contains(['/', '\\']) && !name.starts_with('.') {
        Ok(())
    } else {
        Err(Error::InvalidState(
            "That isn't one of this server's add-ons.".into(),
        ))
    }
}

fn loaders_json(addons: &Addons) -> String {
    serde_json::to_string(&addons.loaders).expect("serialize")
}

/// Search results that fit the server: kind, loader, game version, and (for plugins
/// and mods) meant to run on servers.
pub async fn search(
    http: &reqwest::Client,
    addons: &Addons,
    game_version: &str,
    query: &str,
    sort: Sort,
) -> Result<Vec<AddonHit>> {
    let mut facets = vec![
        addons
            .loaders
            .iter()
            .map(|l| format!("categories:{l}"))
            .collect::<Vec<_>>(),
    ];
    if addons.kind != AddonKind::Datapack {
        facets.push(vec![format!("project_type:{}", addons.kind.project_type())]);
        facets.push(vec![
            "server_side:required".into(),
            "server_side:optional".into(),
        ]);
    }
    if !game_version.is_empty() {
        facets.push(vec![format!("versions:{game_version}")]);
    }
    let facets = serde_json::to_string(&facets).expect("serialize");
    let index = if query.is_empty() && sort == Sort::Relevance {
        "downloads"
    } else {
        sort.index()
    };
    let response: SearchResponse = http
        .get(format!("{API}/search"))
        .query(&[
            ("query", query),
            ("facets", &facets),
            ("limit", "30"),
            ("index", index),
        ])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(response.hits)
}

async fn newest_version(
    http: &reqwest::Client,
    addons: &Addons,
    game_version: &str,
    project: &str,
) -> Result<Version> {
    // An id, or a slug ("fabric-api").
    if project.is_empty()
        || !project
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(Error::InvalidState("That isn't a Modrinth project.".into()));
    }
    let mut query = vec![("loaders", loaders_json(addons))];
    if !game_version.is_empty() {
        query.push((
            "game_versions",
            serde_json::to_string(&[game_version]).expect("serialize"),
        ));
    }
    let versions: Vec<Version> = http
        .get(format!("{API}/project/{project}/version"))
        .query(&query)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    versions.into_iter().next().ok_or_else(|| {
        Error::InvalidState(format!(
            "It has no version for this server (Minecraft {game_version})."
        ))
    })
}

/// Downloads a version's main file into `dir`, checked against Modrinth's SHA-512.
async fn download_version(
    http: &reqwest::Client,
    kind: AddonKind,
    version: &Version,
    dir: &Path,
) -> Result<String> {
    let file = version
        .files
        .iter()
        .find(|f| f.primary)
        .or_else(|| version.files.first())
        .ok_or_else(|| Error::Other(format!("version {} has no files", version.version_number)))?;
    // The name comes from the internet: keep it a plain name with the right extension.
    check_file(kind, &file.filename)?;
    if !file.url.starts_with("https://cdn.modrinth.com/") {
        return Err(Error::Other(
            "Modrinth listed a file from somewhere else".into(),
        ));
    }
    let checksum = file
        .hashes
        .get("sha512")
        .cloned()
        .map(Checksum::Sha512)
        .or_else(|| file.hashes.get("sha1").cloned().map(Checksum::Sha1));
    download::download(
        http,
        &file.url,
        checksum.as_ref(),
        &dir.join(&file.filename),
        |_| {},
    )
    .await?;
    Ok(file.filename.clone())
}

/// Installs a project's newest fitting version, and (for plugins and mods) the
/// projects it requires that aren't installed yet. Returns the files written.
pub async fn install(
    http: &reqwest::Client,
    addons: &Addons,
    game_version: &str,
    project: &str,
    server: &Path,
) -> Result<Vec<String>> {
    let dir = folder(addons, server);
    let present: HashSet<String> = installed(http, addons, game_version, server, false)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| i.project_id)
        .collect();
    let mut queue = vec![project.to_string()];
    let mut seen = HashSet::new();
    let mut written = Vec::new();
    while let Some(next) = queue.pop() {
        if !seen.insert(next.clone()) || (next != project && present.contains(&next)) {
            continue;
        }
        let version = match newest_version(http, addons, game_version, &next).await {
            Ok(v) => v,
            // A dependency without a fitting version: install what we can and say so.
            Err(e) if next != project => {
                tracing::warn!("dependency {next} skipped: {e}");
                continue;
            }
            Err(e) => return Err(e),
        };
        written.push(download_version(http, addons.kind, &version, &dir).await?);
        if addons.kind != AddonKind::Datapack {
            for dep in &version.dependencies {
                if dep.dependency_type == "required"
                    && let Some(id) = &dep.project_id
                {
                    queue.push(id.clone());
                }
            }
        }
    }
    Ok(written)
}

fn sha1_of(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(Error::io("read", path))?;
    let mut hasher = sha1::Sha1::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(Error::io("read", path))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// The add-on files in the server, recognised on Modrinth where possible. With
/// `check_updates`, also asks which have a newer version for this server.
pub async fn installed(
    http: &reqwest::Client,
    addons: &Addons,
    game_version: &str,
    server: &Path,
    check_updates: bool,
) -> Result<Vec<Installed>> {
    let dir = folder(addons, server);
    let kind = addons.kind;
    let files: Vec<(String, bool, String)> = {
        let dir = dir.clone();
        tokio::task::spawn_blocking(move || {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                return Vec::new();
            };
            entries
                .flatten()
                .filter(|e| e.path().is_file())
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    check_file(kind, &name).ok()?;
                    let sha1 = sha1_of(&e.path()).ok()?;
                    Some((name.clone(), !name.ends_with(".disabled"), sha1))
                })
                .collect()
        })
        .await
        .map_err(|e| Error::Other(e.to_string()))?
    };
    let mut list: Vec<Installed> = files
        .into_iter()
        .map(|(file, enabled, sha1)| Installed {
            kind,
            file,
            enabled,
            project_id: None,
            title: None,
            slug: None,
            icon_url: None,
            version: None,
            update: None,
            sha1,
        })
        .collect();
    if list.is_empty() {
        return Ok(list);
    }

    // Which versions these files are (unknown files just aren't in the answer). Offline,
    // the list still works: it just has no Modrinth details.
    let lookup = async {
        let hashes: Vec<&str> = list.iter().map(|i| i.sha1.as_str()).collect();
        let known: HashMap<String, Version> = http
            .post(format!("{API}/version_files"))
            .json(&serde_json::json!({ "hashes": hashes, "algorithm": "sha1" }))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let project_ids: Vec<String> = known
            .values()
            .map(|v| v.project_id.clone())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let projects: HashMap<String, Project> = if project_ids.is_empty() {
            HashMap::new()
        } else {
            let ids = serde_json::to_string(&project_ids).expect("serialize");
            let list: Vec<Project> = http
                .get(format!("{API}/projects"))
                .query(&[("ids", ids)])
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            list.into_iter().map(|p| (p.id.clone(), p)).collect()
        };
        let latest: HashMap<String, Version> = if check_updates && !known.is_empty() {
            let mut body = serde_json::json!({
                "hashes": known.keys().collect::<Vec<_>>(),
                "algorithm": "sha1",
                "loaders": addons.loaders,
            });
            if !game_version.is_empty() {
                body["game_versions"] = serde_json::json!([game_version]);
            }
            http.post(format!("{API}/version_files/update"))
                .json(&body)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await
                .unwrap_or_default()
        } else {
            HashMap::new()
        };
        Ok::<_, Error>((known, projects, latest))
    };
    let (known, projects, latest) = match lookup.await {
        Ok(found) => found,
        Err(e) => {
            tracing::warn!("couldn't look up add-ons on Modrinth: {e}");
            Default::default()
        }
    };

    for item in &mut list {
        if let Some(version) = known.get(&item.sha1) {
            item.project_id = Some(version.project_id.clone());
            item.version = Some(version.version_number.clone());
            if let Some(project) = projects.get(&version.project_id) {
                item.title = Some(project.title.clone());
                item.icon_url = project.icon_url.clone();
                item.slug = Some(project.slug.clone());
            }
            if let Some(newer) = latest.get(&item.sha1).filter(|l| l.id != version.id) {
                item.update = Some(newer.version_number.clone());
            }
        }
    }
    list.sort_by_key(|i| i.name().to_lowercase());
    Ok(list)
}

/// Replaces an add-on with its newest fitting version; the old file goes to the trash.
pub async fn update(
    http: &reqwest::Client,
    paths: &Paths,
    id: &str,
    addons: &Addons,
    game_version: &str,
    file: &str,
) -> Result<String> {
    check_file(addons.kind, file)?;
    let server = paths.server(id);
    let dir = folder(addons, &server);
    let current = dir.join(file);
    let sha1 = sha1_of(&current)?;
    let mut body = serde_json::json!({ "loaders": addons.loaders });
    if !game_version.is_empty() {
        body["game_versions"] = serde_json::json!([game_version]);
    }
    let newer: Version = http
        .post(format!("{API}/version_file/{sha1}/update"))
        .query(&[("algorithm", "sha1")])
        .json(&body)
        .send()
        .await?
        .error_for_status()
        .map_err(|_| Error::InvalidState(format!("Modrinth has no update for {file}.")))?
        .json()
        .await?;
    let written = download_version(http, addons.kind, &newer, &dir).await?;
    if written != file.trim_end_matches(".disabled") {
        let rel = relative(&server, &current)?;
        trash::delete(paths, id, &[rel])?;
    }
    // A disabled add-on stays disabled after updating.
    if file.ends_with(".disabled") {
        let _ = std::fs::rename(dir.join(&written), dir.join(format!("{written}.disabled")));
    }
    Ok(written)
}

/// Turns an add-on on or off by renaming it to and from `name.jar.disabled`.
pub fn set_enabled(addons: &Addons, server: &Path, file: &str, enabled: bool) -> Result<String> {
    check_file(addons.kind, file)?;
    let dir = folder(addons, server);
    let base = file.trim_end_matches(".disabled");
    let target = if enabled {
        base.to_string()
    } else {
        format!("{base}.disabled")
    };
    if target != file {
        std::fs::rename(dir.join(file), dir.join(&target))
            .map_err(Error::io("rename", dir.join(file)))?;
    }
    Ok(target)
}

/// Moves an add-on to the server's trash.
pub fn remove(paths: &Paths, id: &str, addons: &Addons, file: &str) -> Result<()> {
    check_file(addons.kind, file)?;
    let server = paths.server(id);
    let path = folder(addons, &server).join(file);
    let rel = relative(&server, &path)?;
    trash::delete(paths, id, &[rel]).map(|_| ())
}

fn relative(server: &Path, path: &Path) -> Result<String> {
    path.strip_prefix(server)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .map_err(|_| Error::InvalidState("That isn't in this server's folder.".into()))
}

/// Downloads an add-on's icon once and keeps it in `<data>/cache/icons`, so lists
/// show from disk. Returns the cached file.
pub async fn icon(http: &reqwest::Client, paths: &Paths, url: &str) -> Result<PathBuf> {
    if !url.starts_with("https://cdn.modrinth.com/") {
        return Err(Error::InvalidState("not a Modrinth icon".into()));
    }
    let ext = url
        .rsplit('.')
        .next()
        .filter(|e| ["png", "webp", "jpg", "jpeg", "gif", "svg"].contains(e))
        .unwrap_or("png");
    let name = format!("{}.{ext}", hex::encode(sha1::Sha1::digest(url.as_bytes())));
    let path = paths.root().join("cache").join("icons").join(name);
    if !path.exists() {
        download::download(http, url, None, &path, |_| {}).await?;
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn datapacks_go_in_the_world_folder() {
        let dir = tempfile::tempdir().unwrap();
        let datapacks = Addons {
            kind: AddonKind::Datapack,
            loaders: vec!["datapack".into()],
            folder: None,
        };
        assert_eq!(
            folder(&datapacks, dir.path()),
            dir.path().join("world/datapacks")
        );
        std::fs::write(
            dir.path().join("server.properties"),
            "motd=x\nlevel-name=survival\n",
        )
        .unwrap();
        assert_eq!(
            folder(&datapacks, dir.path()),
            dir.path().join("survival/datapacks")
        );
        std::fs::write(
            dir.path().join("server.properties"),
            "level-name=../../etc\n",
        )
        .unwrap();
        assert_eq!(
            folder(&datapacks, dir.path()),
            dir.path().join("world/datapacks")
        );
    }

    #[test]
    fn disabling_renames() {
        let dir = tempfile::tempdir().unwrap();
        let plugins = Addons {
            kind: AddonKind::Plugin,
            loaders: vec!["paper".into()],
            folder: Some("plugins".into()),
        };
        std::fs::create_dir_all(dir.path().join("plugins")).unwrap();
        std::fs::write(dir.path().join("plugins/LuckPerms.jar"), b"jar").unwrap();
        assert_eq!(
            set_enabled(&plugins, dir.path(), "LuckPerms.jar", false).unwrap(),
            "LuckPerms.jar.disabled"
        );
        assert!(dir.path().join("plugins/LuckPerms.jar.disabled").exists());
        assert_eq!(
            set_enabled(&plugins, dir.path(), "LuckPerms.jar.disabled", true).unwrap(),
            "LuckPerms.jar"
        );
        assert!(check_file(AddonKind::Plugin, "../x.jar").is_err());
        assert!(check_file(AddonKind::Datapack, "pack.jar").is_err());
    }
}

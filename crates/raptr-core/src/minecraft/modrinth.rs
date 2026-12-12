//! Plugins, mods and datapacks from Modrinth.
//!
//! What a server takes comes from its recipe's `[[addons]]` (kind, loaders, folder).
//! Installed add-ons aren't tracked in a list: each file is looked up on Modrinth by its
//! hash, so a jar dropped in by hand is recognised too, and updates are checked the
//! same way. Updating or removing moves the old file to the server's trash.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Deserialize;
use sha1::Digest as _;

use crate::catalog::recipe::{AddonKind, Addons};
use crate::protocol as p;
use crate::runtime::download::{self, Checksum};
use crate::storage::paths::Paths;
use crate::storage::trash;
use crate::{Error, Result};

const API: &str = "https://api.modrinth.com/v2";

/// Results a search page holds.
pub const PAGE: u32 = 30;

/// Loader names Modrinth mixes into categories. They say what an add-on runs on, not
/// what it's about, so they're left out of category lists.
const LOADERS: &[&str] = &[
    "babric",
    "bta-babric",
    "bukkit",
    "bungeecord",
    "canvas",
    "datapack",
    "fabric",
    "folia",
    "forge",
    "geyser",
    "iris",
    "java-agent",
    "legacy-fabric",
    "liteloader",
    "minecraft",
    "modloader",
    "neoforge",
    "nilloader",
    "optifine",
    "ornithe",
    "paper",
    "purpur",
    "quilt",
    "rift",
    "spigot",
    "sponge",
    "vanilla",
    "velocity",
    "waterfall",
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Relevance,
    Downloads,
    Follows,
    Newest,
    Updated,
}

impl Sort {
    fn index(self) -> &'static str {
        match self {
            Sort::Relevance => "relevance",
            Sort::Downloads => "downloads",
            Sort::Follows => "follows",
            Sort::Newest => "newest",
            Sort::Updated => "updated",
        }
    }
}

/// What to search for.
#[derive(Debug, Clone, Default)]
pub struct Search {
    pub query: String,
    pub sort: Sort,
    /// Only add-ons in all of these categories.
    pub categories: Vec<String>,
    /// Results to skip, for later pages.
    pub offset: u32,
}

/// A search result as Modrinth sends it.
#[derive(Debug, Clone, Deserialize)]
struct SearchHit {
    project_id: String,
    slug: String,
    title: String,
    description: String,
    author: String,
    downloads: u64,
    #[serde(default)]
    follows: u64,
    #[serde(default)]
    icon_url: Option<String>,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    display_categories: Vec<String>,
    #[serde(default)]
    date_modified: String,
    #[serde(default)]
    featured_gallery: Option<String>,
    #[serde(default)]
    gallery: Vec<String>,
    #[serde(default)]
    color: Option<u32>,
}

#[derive(Deserialize)]
struct SearchResponse {
    hits: Vec<SearchHit>,
}

/// Whether a category name is really a loader (the server's own, or any known one).
fn is_loader(name: &str, loaders: &[String]) -> bool {
    LOADERS.contains(&name) || loaders.iter().any(|l| l == name)
}

/// The categories worth showing: no loaders, no repeats, in order.
fn clean_categories<'a>(
    names: impl IntoIterator<Item = &'a String>,
    loaders: &[String],
) -> Vec<String> {
    let mut seen = HashSet::new();
    names
        .into_iter()
        .filter(|n| !is_loader(n, loaders) && seen.insert(n.as_str()))
        .cloned()
        .collect()
}

fn hit(raw: SearchHit, loaders: &[String]) -> p::AddonHit {
    let shown = if raw.display_categories.is_empty() {
        &raw.categories
    } else {
        &raw.display_categories
    };
    p::AddonHit {
        categories: clean_categories(shown, loaders),
        gallery: raw
            .featured_gallery
            .filter(|g| !g.is_empty())
            .or_else(|| raw.gallery.into_iter().next()),
        project_id: raw.project_id,
        slug: raw.slug,
        title: raw.title,
        description: raw.description,
        author: raw.author,
        downloads: raw.downloads,
        follows: raw.follows,
        icon_url: raw.icon_url.filter(|u| !u.is_empty()),
        updated: raw.date_modified,
        color: raw.color,
    }
}

#[derive(Debug, Clone, Deserialize)]
struct Version {
    id: String,
    project_id: String,
    #[serde(default)]
    name: String,
    version_number: String,
    #[serde(default)]
    version_type: String,
    #[serde(default)]
    date_published: String,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    changelog: Option<String>,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    loaders: Vec<String>,
    files: Vec<VersionFile>,
    #[serde(default)]
    dependencies: Vec<Dependency>,
}

impl Version {
    fn to_protocol(&self) -> p::AddonVersion {
        p::AddonVersion {
            id: self.id.clone(),
            name: self.name.clone(),
            number: self.version_number.clone(),
            channel: self.version_type.clone(),
            published: self.date_published.clone(),
            downloads: self.downloads,
            changelog: self.changelog.clone().filter(|c| !c.trim().is_empty()),
            game_versions: self.game_versions.clone(),
            loaders: self.loaders.clone(),
        }
    }

    /// The projects this version needs to run.
    fn required(&self) -> impl Iterator<Item = &str> {
        self.dependencies
            .iter()
            .filter(|d| d.dependency_type == "required")
            .filter_map(|d| d.project_id.as_deref())
    }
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
    #[serde(default)]
    description: String,
}

/// A project's full page, as Modrinth sends it.
#[derive(Debug, Clone, Deserialize)]
struct FullProject {
    id: String,
    slug: String,
    project_type: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    icon_url: Option<String>,
    #[serde(default)]
    color: Option<u32>,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    followers: u64,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    additional_categories: Vec<String>,
    #[serde(default)]
    license: Option<License>,
    #[serde(default)]
    source_url: Option<String>,
    #[serde(default)]
    issues_url: Option<String>,
    #[serde(default)]
    wiki_url: Option<String>,
    #[serde(default)]
    discord_url: Option<String>,
    #[serde(default)]
    donation_urls: Vec<Donation>,
    #[serde(default)]
    gallery: Vec<Image>,
    #[serde(default)]
    published: String,
    #[serde(default)]
    updated: String,
}

#[derive(Debug, Clone, Deserialize)]
struct License {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct Donation {
    #[serde(default)]
    platform: String,
    url: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Image {
    url: String,
    #[serde(default)]
    featured: bool,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    ordering: i64,
}

#[derive(Debug, Clone, Deserialize)]
struct Member {
    #[serde(default)]
    role: String,
    #[serde(default)]
    is_owner: bool,
    #[serde(default)]
    ordering: i64,
    user: User,
}

#[derive(Debug, Clone, Deserialize)]
struct User {
    username: String,
    #[serde(default)]
    avatar_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct Category {
    name: String,
    project_type: String,
    #[serde(default)]
    header: String,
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
    pub description: Option<String>,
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

impl From<Installed> for p::InstalledAddon {
    fn from(i: Installed) -> Self {
        p::InstalledAddon {
            name: i.name().to_string(),
            file: i.file,
            enabled: i.enabled,
            project_id: i.project_id,
            slug: i.slug,
            description: i.description,
            icon_url: i.icon_url,
            version: i.version,
            update: i.update,
        }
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

/// [`folder`], refused if it leads outside the server's folder (a symlink the
/// server or its container made).
fn checked_folder(addons: &Addons, server: &Path) -> Result<PathBuf> {
    let dir = folder(addons, server);
    let real_root = server.canonicalize().map_err(Error::io("open", server))?;
    crate::storage::files::ensure_inside(&real_root, &dir)?;
    Ok(dir)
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
    search: &Search,
) -> Result<Vec<p::AddonHit>> {
    let (query, sort) = (search.query.as_str(), search.sort);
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
    // Each category is its own group, so a hit has to be in all of them.
    for category in &search.categories {
        let category = category.trim();
        if !category.is_empty() {
            facets.push(vec![format!("categories:{category}")]);
        }
    }
    let facets = serde_json::to_string(&facets).expect("serialize");
    let index = if query.is_empty() && sort == Sort::Relevance {
        "downloads"
    } else {
        sort.index()
    };
    let (limit, offset) = (PAGE.to_string(), search.offset.to_string());
    let response: SearchResponse = http
        .get(format!("{API}/search"))
        .query(&[
            ("query", query),
            ("facets", &facets),
            ("limit", &limit),
            ("offset", &offset),
            ("index", index),
        ])
        .send()
        .await
        .map_err(offline)?
        .error_for_status()?
        .json()
        .await?;
    Ok(response
        .hits
        .into_iter()
        .map(|h| hit(h, &addons.loaders))
        .collect())
}

/// A failed request in plain words when Modrinth couldn't be reached at all.
fn offline(e: reqwest::Error) -> Error {
    if e.is_connect() || e.is_timeout() || e.is_request() {
        Error::InvalidState(
            "Couldn't reach Modrinth. Check the internet connection and try again.".into(),
        )
    } else {
        Error::Http(e)
    }
}

/// An id, or a slug ("fabric-api").
fn check_project(project: &str) -> Result<()> {
    if project.is_empty()
        || !project
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(Error::InvalidState("That isn't a Modrinth project.".into()));
    }
    Ok(())
}

/// A project's versions for the server's loaders (and game version, when given),
/// newest first.
async fn fitting_versions(
    http: &reqwest::Client,
    addons: &Addons,
    game_version: &str,
    project: &str,
) -> Result<Vec<Version>> {
    check_project(project)?;
    let mut query = vec![("loaders", loaders_json(addons))];
    if !game_version.is_empty() {
        query.push((
            "game_versions",
            serde_json::to_string(&[game_version]).expect("serialize"),
        ));
    }
    Ok(http
        .get(format!("{API}/project/{project}/version"))
        .query(&query)
        .send()
        .await
        .map_err(offline)?
        .error_for_status()?
        .json()
        .await?)
}

async fn newest_version(
    http: &reqwest::Client,
    addons: &Addons,
    game_version: &str,
    project: &str,
) -> Result<Version> {
    let versions = fitting_versions(http, addons, game_version, project).await?;
    versions.into_iter().next().ok_or_else(|| {
        Error::InvalidState(format!(
            "It has no version for this server (Minecraft {game_version})."
        ))
    })
}

/// A version picked by id: it has to be the project's and run on the server's loader.
async fn chosen_version(
    http: &reqwest::Client,
    addons: &Addons,
    project: &str,
    version: &str,
) -> Result<Version> {
    let versions = fitting_versions(http, addons, "", project).await?;
    versions
        .into_iter()
        .find(|v| v.id == version)
        .ok_or_else(|| {
            Error::InvalidState(
                "That version isn't one of this add-on's versions for this server's loader.".into(),
            )
        })
}

/// A version's main file, as a blueprint pins it.
#[derive(Debug, Clone)]
pub(crate) struct PinnedFile {
    pub version: String,
    pub filename: String,
    pub url: String,
    pub checksum: Checksum,
}

/// For blueprints: the file a project resolves to on these loaders. `version` picks
/// one by its number (`5.12.2`) or id; otherwise the newest release that fits
/// `game_version` (or the newest of any kind when there's no release).
pub(crate) async fn resolve_file(
    http: &reqwest::Client,
    loaders: &[String],
    game_version: &str,
    project: &str,
    version: Option<&str>,
) -> Result<PinnedFile> {
    let addons = Addons {
        kind: AddonKind::Plugin,
        loaders: loaders.to_vec(),
        folder: None,
    };
    let versions = fitting_versions(
        http,
        &addons,
        if version.is_some() { "" } else { game_version },
        project,
    )
    .await?;
    let picked = match version {
        Some(v) => versions
            .iter()
            .find(|x| x.version_number == v || x.id == v)
            .ok_or_else(|| {
                Error::InvalidState(format!(
                    "Modrinth's {project} has no version {v} for {}.",
                    loaders.join("/")
                ))
            })?,
        None => versions
            .iter()
            .find(|x| x.version_type == "release")
            .or_else(|| versions.first())
            .ok_or_else(|| {
                Error::InvalidState(format!(
                    "Modrinth's {project} has no version for {} {game_version}.",
                    loaders.join("/")
                ))
            })?,
    };
    let file = picked
        .files
        .iter()
        .find(|f| f.primary)
        .or_else(|| picked.files.first())
        .ok_or_else(|| Error::Other(format!("{project} {} has no files", picked.version_number)))?;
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
        .ok_or_else(|| Error::Other(format!("Modrinth gave no SHA-512 for {}", file.filename)))?;
    Ok(PinnedFile {
        version: picked.version_number.clone(),
        filename: file.filename.clone(),
        url: file.url.clone(),
        checksum,
    })
}

/// Files Modrinth knows, by their SHA-512: for each, its project's slug and version,
/// and the file as a blueprint pins it. Unknown files aren't in the answer.
pub(crate) async fn identify(
    http: &reqwest::Client,
    sha512s: &[String],
) -> Result<HashMap<String, (String, PinnedFile)>> {
    if sha512s.is_empty() {
        return Ok(HashMap::new());
    }
    let known: HashMap<String, Version> = http
        .post(format!("{API}/version_files"))
        .json(&serde_json::json!({ "hashes": sha512s, "algorithm": "sha512" }))
        .send()
        .await
        .map_err(offline)?
        .error_for_status()?
        .json()
        .await?;
    let ids: Vec<String> = known
        .values()
        .map(|v| v.project_id.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let projects: HashMap<String, Project> = if ids.is_empty() {
        HashMap::new()
    } else {
        let list: Vec<Project> = http
            .get(format!("{API}/projects"))
            .query(&[("ids", serde_json::to_string(&ids).expect("serialize"))])
            .send()
            .await
            .map_err(offline)?
            .error_for_status()?
            .json()
            .await?;
        list.into_iter().map(|p| (p.id.clone(), p)).collect()
    };
    let mut out = HashMap::new();
    for (hash, version) in known {
        let Some(file) = version.files.iter().find(|f| {
            f.hashes
                .get("sha512")
                .is_some_and(|h| h.eq_ignore_ascii_case(&hash))
        }) else {
            continue;
        };
        let slug = projects
            .get(&version.project_id)
            .map(|p| p.slug.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| version.project_id.clone());
        out.insert(
            hash.to_ascii_lowercase(),
            (
                slug,
                PinnedFile {
                    version: version.version_number.clone(),
                    filename: file.filename.clone(),
                    url: file.url.clone(),
                    checksum: Checksum::Sha512(hash.to_ascii_lowercase()),
                },
            ),
        );
    }
    Ok(out)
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

/// Installs a project's newest fitting version (or the `version` id given), and (for
/// plugins and mods) the projects it requires that aren't installed yet. Returns the
/// files written.
pub async fn install(
    http: &reqwest::Client,
    addons: &Addons,
    game_version: &str,
    project: &str,
    version: Option<&str>,
    server: &Path,
) -> Result<Vec<String>> {
    let mut chosen = match version.filter(|v| !v.is_empty()) {
        Some(id) => Some(chosen_version(http, addons, project, id).await?),
        None => None,
    };
    let dir = checked_folder(addons, server)?;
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
        let found = match chosen.take().filter(|_| next == project) {
            Some(v) => Ok(v),
            None => newest_version(http, addons, game_version, &next).await,
        };
        let version = match found {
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
            queue.extend(version.required().map(str::to_string));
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
            description: None,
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
                item.slug = Some(project.slug.clone()).filter(|s| !s.is_empty());
                item.description = Some(project.description.clone()).filter(|d| !d.is_empty());
            }
            if let Some(newer) = latest.get(&item.sha1).filter(|l| l.id != version.id) {
                item.update = Some(newer.version_number.clone());
            }
        }
    }
    list.sort_by_key(|i| i.name().to_lowercase());
    Ok(list)
}

/// Modrinth's category list, fetched once per run.
static CATEGORIES: Mutex<Option<Vec<Category>>> = Mutex::new(None);

/// The categories a kind of add-on can be searched by.
pub async fn categories(http: &reqwest::Client, kind: AddonKind) -> Result<Vec<p::AddonCategory>> {
    let cached = CATEGORIES.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let all = match cached {
        Some(all) => all,
        None => {
            let all: Vec<Category> = http
                .get(format!("{API}/tag/category"))
                .send()
                .await
                .map_err(offline)?
                .error_for_status()?
                .json()
                .await?;
            *CATEGORIES.lock().unwrap_or_else(|e| e.into_inner()) = Some(all.clone());
            all
        }
    };
    Ok(categories_for(&all, kind))
}

fn categories_for(all: &[Category], kind: AddonKind) -> Vec<p::AddonCategory> {
    // Modrinth files plugins (and, so far, datapacks) under mod categories when it has
    // none of their own.
    let wanted = kind.project_type();
    let wanted = if all.iter().any(|c| c.project_type == wanted) {
        wanted
    } else {
        "mod"
    };
    let mut seen = HashSet::new();
    all.iter()
        .filter(|c| {
            c.project_type == wanted && !is_loader(&c.name, &[]) && seen.insert(c.name.as_str())
        })
        .map(|c| p::AddonCategory {
            name: c.name.clone(),
            header: c.header.clone(),
        })
        .collect()
}

/// Everything about one add-on for this server: its page and authors, the versions
/// that fit, what the newest of those needs, and the installed copy.
pub async fn project_page(
    http: &reqwest::Client,
    addons: &Addons,
    game_version: &str,
    project: &str,
    server: &Path,
) -> Result<p::AddonProject> {
    check_project(project)?;
    let raw = async {
        let response = http
            .get(format!("{API}/project/{project}"))
            .send()
            .await
            .map_err(offline)?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(Error::InvalidState(format!(
                "Modrinth has no add-on called {project}."
            )));
        }
        Ok::<FullProject, Error>(response.error_for_status()?.json().await?)
    };
    let members = async {
        let found: Result<Vec<Member>> = async {
            Ok(http
                .get(format!("{API}/project/{project}/members"))
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?)
        }
        .await;
        found.unwrap_or_else(|e| {
            tracing::warn!("couldn't get {project}'s authors: {e}");
            Vec::new()
        })
    };
    let present = async {
        installed(http, addons, game_version, server, true)
            .await
            .unwrap_or_else(|e| {
                tracing::warn!("couldn't list installed add-ons: {e}");
                Vec::new()
            })
    };
    let (raw, versions, members, present) = tokio::join!(
        raw,
        fitting_versions(http, addons, game_version, project),
        members,
        present
    );
    let (raw, versions) = (raw?, versions?);
    let present_ids: HashSet<&str> = present
        .iter()
        .filter_map(|i| i.project_id.as_deref())
        .collect();

    // What the newest fitting version needs (install brings these too).
    let mut required: Vec<String> = Vec::new();
    if addons.kind != AddonKind::Datapack
        && let Some(newest) = versions.first()
    {
        for id in newest.required() {
            if id != raw.id && !required.iter().any(|r| r == id) {
                required.push(id.to_string());
            }
        }
    }
    let named: HashMap<String, Project> = if required.is_empty() {
        HashMap::new()
    } else {
        let ids = serde_json::to_string(&required).expect("serialize");
        let found: Result<Vec<Project>> = async {
            Ok(http
                .get(format!("{API}/projects"))
                .query(&[("ids", ids)])
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?)
        }
        .await;
        found
            .unwrap_or_else(|e| {
                tracing::warn!("couldn't name {project}'s requirements: {e}");
                Vec::new()
            })
            .into_iter()
            .map(|p| (p.id.clone(), p))
            .collect()
    };
    let requires = required
        .into_iter()
        .map(|id| {
            let installed = present_ids.contains(id.as_str());
            match named.get(&id) {
                Some(found) => p::AddonRef {
                    project_id: id,
                    slug: found.slug.clone(),
                    title: found.title.clone(),
                    icon_url: found.icon_url.clone().filter(|u| !u.is_empty()),
                    installed,
                },
                None => p::AddonRef {
                    slug: id.clone(),
                    title: id.clone(),
                    project_id: id,
                    icon_url: None,
                    installed,
                },
            }
        })
        .collect();

    let mut page = page_from(raw, &addons.loaders);
    page.authors = authors(members);
    page.versions = versions.iter().take(50).map(Version::to_protocol).collect();
    page.fits = !page.versions.is_empty();
    page.requires = requires;
    page.installed = present
        .into_iter()
        .find(|i| i.project_id.as_deref() == Some(page.project_id.as_str()))
        .map(Into::into);
    Ok(page)
}

/// A project's page, without the parts that depend on the server.
fn page_from(raw: FullProject, loaders: &[String]) -> p::AddonProject {
    let mut gallery = raw.gallery;
    gallery.sort_by_key(|i| (!i.featured, i.ordering));
    let nonempty = |s: Option<String>| s.filter(|s| !s.trim().is_empty());
    p::AddonProject {
        links: p::AddonLinks {
            page: format!("https://modrinth.com/{}/{}", raw.project_type, raw.slug),
            source: nonempty(raw.source_url),
            issues: nonempty(raw.issues_url),
            wiki: nonempty(raw.wiki_url),
            discord: nonempty(raw.discord_url),
            donate: raw
                .donation_urls
                .into_iter()
                .filter(|d| !d.url.is_empty())
                .map(|d| p::AddonDonation {
                    platform: if d.platform.is_empty() {
                        "Other".into()
                    } else {
                        d.platform
                    },
                    url: d.url,
                })
                .collect(),
        },
        categories: clean_categories(
            raw.categories.iter().chain(&raw.additional_categories),
            loaders,
        ),
        license: raw
            .license
            .filter(|l| !l.id.is_empty())
            .map(|l| p::AddonLicense {
                name: if l.name.is_empty() {
                    l.id.clone()
                } else {
                    l.name
                },
                id: l.id,
                url: nonempty(l.url),
            }),
        gallery: gallery
            .into_iter()
            .map(|i| p::AddonImage {
                url: i.url,
                title: nonempty(i.title),
                description: nonempty(i.description),
                featured: i.featured,
            })
            .collect(),
        project_id: raw.id,
        slug: raw.slug,
        title: raw.title,
        description: raw.description,
        body: raw.body,
        icon_url: nonempty(raw.icon_url),
        color: raw.color,
        downloads: raw.downloads,
        follows: raw.followers,
        published: raw.published,
        updated: raw.updated,
        authors: Vec::new(),
        versions: Vec::new(),
        fits: false,
        requires: Vec::new(),
        installed: None,
    }
}

/// The people behind a project, owner first, then in Modrinth's order.
fn authors(mut members: Vec<Member>) -> Vec<p::AddonAuthor> {
    members.sort_by_key(|m| (!(m.is_owner || m.role == "Owner"), m.ordering));
    members
        .into_iter()
        .map(|m| p::AddonAuthor {
            name: m.user.username,
            role: m.role,
            avatar_url: m.user.avatar_url.filter(|u| !u.is_empty()),
        })
        .collect()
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
    let dir = checked_folder(addons, &server)?;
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
    let dir = checked_folder(addons, server)?;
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

    fn loaders(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn search_hits_drop_loaders_and_pick_the_featured_image() {
        let raw: SearchResponse = serde_json::from_str(
            r#"{"hits":[{
                "project_id":"Vebnzrzj","slug":"luckperms","title":"LuckPerms",
                "description":"A permissions plugin","author":"Luck","downloads":1200000,
                "follows":5300,"icon_url":"https://cdn.modrinth.com/data/Vebnzrzj/icon.png",
                "categories":["bukkit","paper","utility","management"],
                "display_categories":["paper","utility","management","folia"],
                "date_modified":"2026-11-30T12:00:00.000Z",
                "featured_gallery":"https://cdn.modrinth.com/data/Vebnzrzj/images/a.png",
                "gallery":["https://cdn.modrinth.com/data/Vebnzrzj/images/b.png"],
                "color":2932012,"versions":["1.21.4"],"latest_version":"x"
            },{
                "project_id":"abc","slug":"tiny","title":"Tiny","description":"",
                "author":"me","downloads":3,
                "categories":["fabric","economy"],"display_categories":[],
                "date_modified":"2026-01-01T00:00:00Z","featured_gallery":null,
                "gallery":["https://cdn.modrinth.com/data/abc/images/first.png","https://cdn.modrinth.com/data/abc/images/second.png"],
                "icon_url":"","color":null
            }],"offset":0,"limit":30,"total_hits":2}"#,
        )
        .unwrap();
        let hits: Vec<_> = raw
            .hits
            .into_iter()
            .map(|h| hit(h, &loaders(&["paper", "spigot"])))
            .collect();
        assert_eq!(hits[0].categories, vec!["utility", "management"]);
        assert_eq!(hits[0].follows, 5300);
        assert_eq!(
            hits[0].gallery.as_deref(),
            Some("https://cdn.modrinth.com/data/Vebnzrzj/images/a.png")
        );
        assert_eq!(hits[0].color, Some(2932012));
        assert_eq!(hits[0].updated, "2026-11-30T12:00:00.000Z");
        // No display categories: the plain ones, still without loaders.
        assert_eq!(hits[1].categories, vec!["economy"]);
        assert_eq!(
            hits[1].gallery.as_deref(),
            Some("https://cdn.modrinth.com/data/abc/images/first.png")
        );
        assert_eq!(hits[1].icon_url, None);
        assert_eq!(hits[1].color, None);
    }

    #[test]
    fn project_pages_order_the_gallery_and_link_to_modrinth() {
        let raw: FullProject = serde_json::from_str(
            r##"{
                "id":"Vebnzrzj","slug":"luckperms","project_type":"plugin","team":"t",
                "title":"LuckPerms","description":"A permissions plugin",
                "body":"# LuckPerms\n\nLong text.","icon_url":"https://cdn.modrinth.com/i.png",
                "color":2932012,"downloads":1200000,"followers":5300,
                "categories":["paper","utility"],"additional_categories":["management","utility"],
                "license":{"id":"MIT","name":"MIT License","url":null},
                "source_url":"https://github.com/LuckPerms/LuckPerms","issues_url":null,
                "wiki_url":"https://luckperms.net/wiki","discord_url":"",
                "donation_urls":[{"id":"patreon","platform":"Patreon","url":"https://patreon.com/luck"}],
                "gallery":[
                    {"url":"https://cdn.modrinth.com/g/2.png","raw_url":"r2","featured":false,"title":"Second","description":null,"created":"2025-01-01T00:00:00Z","ordering":2},
                    {"url":"https://cdn.modrinth.com/g/1.png","raw_url":"r1","featured":false,"title":"","description":"First","created":"2025-01-01T00:00:00Z","ordering":1},
                    {"url":"https://cdn.modrinth.com/g/f.png","raw_url":"rf","featured":true,"title":"Hero","description":null,"created":"2025-01-01T00:00:00Z","ordering":5}
                ],
                "published":"2021-06-01T00:00:00Z","updated":"2026-11-30T12:00:00Z",
                "game_versions":["1.21.4"],"loaders":["paper"]
            }"##,
        )
        .unwrap();
        let page = page_from(raw, &loaders(&["paper"]));
        assert_eq!(page.links.page, "https://modrinth.com/plugin/luckperms");
        assert_eq!(
            page.gallery
                .iter()
                .map(|i| i.url.as_str())
                .collect::<Vec<_>>(),
            vec![
                "https://cdn.modrinth.com/g/f.png",
                "https://cdn.modrinth.com/g/1.png",
                "https://cdn.modrinth.com/g/2.png"
            ]
        );
        assert!(page.gallery[0].featured);
        assert_eq!(page.gallery[1].title, None);
        let license = page.license.unwrap();
        assert_eq!(
            (license.id.as_str(), license.name.as_str()),
            ("MIT", "MIT License")
        );
        assert_eq!(license.url, None);
        assert_eq!(page.categories, vec!["utility", "management"]);
        assert_eq!(page.follows, 5300);
        assert_eq!(page.links.discord, None);
        assert_eq!(page.links.issues, None);
        assert_eq!(page.links.donate[0].platform, "Patreon");
        assert!(page.body.starts_with("# LuckPerms"));
    }

    #[test]
    fn custom_licenses_keep_their_id_as_name() {
        let raw: FullProject = serde_json::from_str(
            r#"{"id":"x","slug":"x","project_type":"mod","title":"X",
                "license":{"id":"LicenseRef-All-Rights-Reserved","name":"","url":"https://example.com/l"}}"#,
        )
        .unwrap();
        let license = page_from(raw, &[]).license.unwrap();
        assert_eq!(license.name, "LicenseRef-All-Rights-Reserved");
        assert_eq!(license.url.as_deref(), Some("https://example.com/l"));
    }

    #[test]
    fn owners_come_first() {
        let members: Vec<Member> = serde_json::from_str(
            r#"[
                {"team_id":"t","role":"Developer","ordering":1,"accepted":true,
                 "user":{"id":"2","username":"helper","avatar_url":""}},
                {"team_id":"t","role":"Translator","ordering":0,"accepted":true,
                 "user":{"id":"3","username":"words","avatar_url":null}},
                {"team_id":"t","role":"Owner","ordering":2,"accepted":true,
                 "user":{"id":"1","username":"Luck","avatar_url":"https://avatars.example/luck.png"}}
            ]"#,
        )
        .unwrap();
        let people = authors(members);
        assert_eq!(
            people.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
            vec!["Luck", "words", "helper"]
        );
        assert_eq!(
            people[0].avatar_url.as_deref(),
            Some("https://avatars.example/luck.png")
        );
        assert_eq!(people[2].avatar_url, None);
    }

    #[test]
    fn categories_fit_the_kind_without_loaders() {
        let all: Vec<Category> = serde_json::from_str(
            r#"[
                {"icon":"<svg/>","name":"economy","project_type":"mod","header":"categories"},
                {"icon":"<svg/>","name":"utility","project_type":"mod","header":"categories"},
                {"icon":"<svg/>","name":"fabric","project_type":"mod","header":"categories"},
                {"icon":"<svg/>","name":"high","project_type":"mod","header":"performance impact"},
                {"icon":"<svg/>","name":"adventure","project_type":"modpack","header":"categories"},
                {"icon":"<svg/>","name":"16x","project_type":"resourcepack","header":"resolutions"},
                {"icon":"<svg/>","name":"worldgen","project_type":"datapack","header":"categories"}
            ]"#,
        )
        .unwrap();
        let names = |kind| {
            categories_for(&all, kind)
                .into_iter()
                .map(|c| format!("{}/{}", c.header, c.name))
                .collect::<Vec<_>>()
        };
        let mods = vec![
            "categories/economy",
            "categories/utility",
            "performance impact/high",
        ];
        assert_eq!(names(AddonKind::Mod), mods);
        // No plugin categories of its own: mod ones.
        assert_eq!(names(AddonKind::Plugin), mods);
        assert_eq!(names(AddonKind::Datapack), vec!["categories/worldgen"]);
    }

    #[test]
    fn versions_map_and_name_their_requirements() {
        let versions: Vec<Version> = serde_json::from_str(
            r#"[{
                "id":"v2","project_id":"P","name":"Big update","version_number":"2.0.0",
                "version_type":"beta","date_published":"2026-11-01T00:00:00Z","downloads":42,
                "changelog":"  ","game_versions":["1.21.4"],"loaders":["fabric"],
                "files":[],"dependencies":[
                    {"project_id":"fabric-api-id","dependency_type":"required","version_id":null},
                    {"project_id":"modmenu","dependency_type":"optional"},
                    {"project_id":null,"version_id":"x","dependency_type":"required"}
                ]
            }]"#,
        )
        .unwrap();
        let v = versions[0].to_protocol();
        assert_eq!(
            (v.number.as_str(), v.channel.as_str(), v.downloads),
            ("2.0.0", "beta", 42)
        );
        assert_eq!(v.changelog, None);
        assert_eq!(
            versions[0].required().collect::<Vec<_>>(),
            vec!["fabric-api-id"]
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

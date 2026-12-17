//! Modrinth modpacks (.mrpack).
//!
//! A modpack is a zip with `modrinth.index.json` (the files to download, with hashes and
//! whether the server needs them, plus the Minecraft and loader versions) and
//! `overrides/` / `server-overrides/` folders copied over the server's files.
//! Format: <https://support.modrinth.com/en/articles/8802351-modrinth-modpack-format-mrpack>
//!
//! Making a server from one: [`Core::modpack_plan`](crate::Core::modpack_plan) reads the
//! pack and says which recipe, Minecraft version and loader version it needs; the server
//! is then created with that recipe and the pinned loader, and `install` puts the
//! pack's files in once the loader is installed. A `.mrpack` from a file
//! ([`Core::modpack_plan_file`](crate::Core::modpack_plan_file)) is copied into the
//! cache first, named by its hash, and installs the same way.

use std::collections::HashMap;
use std::future::Future;
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::StreamExt as _;
use serde::{Deserialize, Serialize};
use sha2::Digest as _;

use crate::runtime::download::{self, Checksum};
use crate::server::Inner;
use crate::storage::paths::Paths;
use crate::{Error, Result, ServerConfig};

const API: &str = "https://api.modrinth.com/v2";

/// Hosts Modrinth allows pack files to be downloaded from.
const ALLOWED_HOSTS: [&str; 4] = [
    "cdn.modrinth.com",
    "github.com",
    "raw.githubusercontent.com",
    "gitlab.com",
];

/// Memory suggested for a modpack server, in MB.
const SUGGESTED_MEMORY: u32 = 4096;

/// How many pack files download at once.
const PARALLEL: usize = 6;

/// The modpack a server was made from.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModpackRef {
    pub project_id: String,
    pub version_id: String,
    pub title: String,
    /// The pack version's number, like "1.4.2".
    #[serde(default)]
    pub version_number: String,
    /// A pack from a file rather than from Modrinth: its copy in `<data>/cache/modpacks`
    /// ("file-<hash>.mrpack"), which installs and reinstalls read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

/// A mod loader a pack can use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loader {
    Fabric,
    Forge,
    Neoforge,
}

impl Loader {
    /// The recipe that runs this loader.
    pub fn recipe(self) -> &'static str {
        match self {
            Loader::Fabric => "minecraft-fabric",
            Loader::Forge => "minecraft-forge",
            Loader::Neoforge => "minecraft-neoforge",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Loader::Fabric => "Fabric",
            Loader::Forge => "Forge",
            Loader::Neoforge => "NeoForge",
        }
    }

    /// Modrinth's name for it, in categories and version loaders.
    fn modrinth(self) -> &'static str {
        match self {
            Loader::Fabric => "fabric",
            Loader::Forge => "forge",
            Loader::Neoforge => "neoforge",
        }
    }

    const ALL: [Loader; 3] = [Loader::Fabric, Loader::Forge, Loader::Neoforge];
}

/// How search results are ordered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Relevance,
    Downloads,
    Newest,
}

impl Sort {
    fn index(self) -> &'static str {
        match self {
            Sort::Relevance => "relevance",
            Sort::Downloads => "downloads",
            Sort::Newest => "newest",
        }
    }
}

/// A modpack in search results.
#[derive(Debug, Clone, Deserialize)]
pub struct ModpackHit {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub downloads: u64,
    #[serde(default)]
    pub icon_url: Option<String>,
    /// Includes its loaders.
    #[serde(default)]
    pub categories: Vec<String>,
}

impl ModpackHit {
    /// The loaders it uses that Raptr runs.
    pub fn loaders(&self) -> Vec<Loader> {
        loaders_of(&self.categories)
    }
}

/// One version of a modpack.
#[derive(Debug, Clone, Deserialize)]
pub struct ModpackVersion {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub version_number: String,
    #[serde(default)]
    pub game_versions: Vec<String>,
    #[serde(default)]
    pub loaders: Vec<String>,
    /// "release", "beta" or "alpha".
    #[serde(default)]
    pub version_type: String,
    #[serde(default)]
    pub date_published: String,
    #[serde(default)]
    files: Vec<VersionFile>,
}

impl ModpackVersion {
    /// The loaders it uses that Raptr runs.
    pub fn supported_loaders(&self) -> Vec<Loader> {
        loaders_of(&self.loaders)
    }
}

#[derive(Debug, Clone, Deserialize)]
struct VersionFile {
    url: String,
    filename: String,
    #[serde(default)]
    primary: bool,
    #[serde(default)]
    hashes: HashMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct Project {
    title: String,
}

#[derive(Deserialize)]
struct SearchResponse {
    hits: Vec<ModpackHit>,
}

/// What making a server from a pack version takes.
#[derive(Debug, Clone)]
pub struct ModpackPlan {
    pub modpack: ModpackRef,
    /// The recipe to make the server with ("minecraft-fabric", …).
    pub recipe: String,
    pub loader: Loader,
    pub minecraft: String,
    pub loader_version: String,
    /// Memory to suggest, in MB.
    pub memory: u32,
    /// Files the server downloads (client-only files are left out).
    pub server_files: usize,
    /// Client-only files that are skipped.
    pub client_only: usize,
}

/// `modrinth.index.json`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Index {
    #[serde(default)]
    format_version: u32,
    #[serde(default)]
    game: String,
    #[serde(default)]
    version_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    files: Vec<IndexFile>,
    #[serde(default)]
    dependencies: HashMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct IndexFile {
    path: String,
    #[serde(default)]
    hashes: HashMap<String, String>,
    #[serde(default)]
    env: Option<Env>,
    #[serde(default)]
    downloads: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct Env {
    #[serde(default)]
    server: String,
}

impl IndexFile {
    /// The server needs it unless it's marked unsupported there.
    fn for_server(&self) -> bool {
        self.env.as_ref().is_none_or(|e| e.server != "unsupported")
    }

    fn checksum(&self) -> Option<Checksum> {
        self.hashes
            .get("sha512")
            .map(|h| Checksum::Sha512(h.clone()))
            .or_else(|| self.hashes.get("sha1").map(|h| Checksum::Sha1(h.clone())))
    }
}

/// What the pack needs: its loader, Minecraft version and loader version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Requirements {
    pub loader: Loader,
    pub minecraft: String,
    pub loader_version: String,
}

impl Index {
    pub(crate) fn parse(json: &str) -> Result<Self> {
        let index: Index = serde_json::from_str(json)
            .map_err(|e| Error::Other(format!("the modpack's index is broken: {e}")))?;
        if index.format_version != 1 {
            return Err(Error::InvalidState(format!(
                "This modpack uses format {}, which Raptr can't read.",
                index.format_version
            )));
        }
        if index.game != "minecraft" {
            return Err(Error::InvalidState(
                "This modpack isn't for Minecraft.".into(),
            ));
        }
        Ok(index)
    }

    pub(crate) fn requirements(&self) -> Result<Requirements> {
        let minecraft = self.dependencies.get("minecraft").cloned().ok_or_else(|| {
            Error::InvalidState("This modpack doesn't say its Minecraft version.".into())
        })?;
        let found = [
            ("fabric-loader", Loader::Fabric),
            ("forge", Loader::Forge),
            ("neoforge", Loader::Neoforge),
        ]
        .into_iter()
        .find_map(|(key, loader)| Some((loader, self.dependencies.get(key)?.clone())));
        match found {
            Some((loader, loader_version)) => Ok(Requirements {
                loader,
                minecraft,
                loader_version,
            }),
            None if self.dependencies.contains_key("quilt-loader") => Err(Error::InvalidState(
                "This modpack uses Quilt, which isn't supported yet. Pick a Fabric, Forge or \
                 NeoForge pack."
                    .into(),
            )),
            None => Err(Error::InvalidState(
                "This modpack doesn't use Fabric, Forge or NeoForge.".into(),
            )),
        }
    }
}

fn loaders_of(names: &[String]) -> Vec<Loader> {
    Loader::ALL
        .into_iter()
        .filter(|l| names.iter().any(|n| n == l.modrinth()))
        .collect()
}

/// A pack path made safe to join onto the server folder: relative, plain names only (no
/// `..`, no drive letters or roots). `None` when it isn't.
pub(crate) fn safe_path(path: &str) -> Option<PathBuf> {
    if path.is_empty() || path.contains('\\') || path.contains(':') || path.contains('\0') {
        return None;
    }
    let mut out = PathBuf::new();
    for component in Path::new(path).components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    // Never the server's own settings file, in any case (disks on macOS and Windows
    // don't tell RAPTR.TOML from raptr.toml), nor with dots or spaces after it (Windows
    // drops them).
    let settings = out.components().count() == 1
        && out
            .to_str()
            .is_some_and(crate::storage::store::is_config_name);
    (!out.as_os_str().is_empty() && !settings).then_some(out)
}

/// An https URL on a host Modrinth allows pack files from.
pub(crate) fn allowed_url(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https" && u.host_str().is_some_and(|h| ALLOWED_HOSTS.contains(&h))
    })
}

fn check_id(id: &str) -> Result<()> {
    if !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric()) {
        Ok(())
    } else {
        Err(Error::InvalidState("That isn't a Modrinth project.".into()))
    }
}

/// Modpacks that run on a loader Raptr supports.
pub async fn search(http: &reqwest::Client, query: &str, sort: Sort) -> Result<Vec<ModpackHit>> {
    let facets = serde_json::to_string(&[
        vec!["project_type:modpack".to_string()],
        Loader::ALL
            .iter()
            .map(|l| format!("categories:{}", l.modrinth()))
            .collect(),
        vec!["server_side:required".into(), "server_side:optional".into()],
    ])
    .expect("serialize");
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

/// A pack's versions that use a supported loader, newest first.
pub async fn versions(http: &reqwest::Client, project: &str) -> Result<Vec<ModpackVersion>> {
    check_id(project)?;
    let mut list: Vec<ModpackVersion> = http
        .get(format!("{API}/project/{project}/version"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    list.retain(|v| !v.supported_loaders().is_empty());
    // RFC 3339 times in UTC sort as text.
    list.sort_by(|a, b| b.date_published.cmp(&a.date_published));
    Ok(list)
}

async fn version(http: &reqwest::Client, version_id: &str) -> Result<ModpackVersion> {
    check_id(version_id)?;
    Ok(http
        .get(format!("{API}/version/{version_id}"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}

/// Downloads a version's .mrpack once into `<data>/cache/modpacks` and reads its index.
async fn fetch(
    http: &reqwest::Client,
    paths: &Paths,
    version_id: &str,
) -> Result<(ModpackVersion, PathBuf, Index)> {
    let version = version(http, version_id).await?;
    let file = version
        .files
        .iter()
        .filter(|f| f.filename.ends_with(".mrpack"))
        .max_by_key(|f| f.primary)
        .ok_or_else(|| Error::InvalidState("This version has no .mrpack file.".into()))?;
    if !file.url.starts_with("https://cdn.modrinth.com/") {
        return Err(Error::Other(
            "Modrinth listed a file from somewhere else".into(),
        ));
    }
    let path = paths
        .root()
        .join("cache")
        .join("modpacks")
        .join(format!("{}.mrpack", version.id));
    if !path.exists() {
        let checksum = file
            .hashes
            .get("sha512")
            .map(|h| Checksum::Sha512(h.clone()))
            .or_else(|| file.hashes.get("sha1").map(|h| Checksum::Sha1(h.clone())));
        download::download(http, &file.url, checksum.as_ref(), &path, |_| {}).await?;
    }
    let archive = path.clone();
    let index = tokio::task::spawn_blocking(move || {
        // A broken cached download shouldn't stick around.
        read_index(&archive).inspect_err(|_| {
            let _ = std::fs::remove_file(&archive);
        })
    })
    .await
    .map_err(|e| Error::Other(e.to_string()))??;
    Ok((version, path, index))
}

fn open_zip(path: &Path) -> Result<zip::ZipArchive<std::fs::File>> {
    let file = std::fs::File::open(path).map_err(Error::io("open", path))?;
    zip::ZipArchive::new(file).map_err(|_| {
        Error::InvalidState(
            "That isn't a Modrinth modpack (.mrpack): Raptr couldn't open it.".into(),
        )
    })
}

fn read_index(path: &Path) -> Result<Index> {
    let mut zip = open_zip(path)?;
    let mut entry = zip.by_name("modrinth.index.json").map_err(|_| {
        Error::InvalidState("This isn't a Modrinth modpack (no modrinth.index.json).".into())
    })?;
    let mut json = String::new();
    entry
        .read_to_string(&mut json)
        .map_err(Error::io("read", path))?;
    Index::parse(&json)
}

/// What a pack version needs, from its .mrpack.
pub async fn plan(http: &reqwest::Client, paths: &Paths, version_id: &str) -> Result<ModpackPlan> {
    let (version, _, index) = fetch(http, paths, version_id).await?;
    let needs = index.requirements()?;
    let title = match http
        .get(format!("{API}/project/{}", version.project_id))
        .send()
        .await
        .and_then(|r| r.error_for_status())
    {
        Ok(response) => response.json::<Project>().await.ok().map(|p| p.title),
        Err(_) => None,
    }
    .unwrap_or_else(|| index.name.clone());
    let server_files = index.files.iter().filter(|f| f.for_server()).count();
    Ok(ModpackPlan {
        modpack: ModpackRef {
            project_id: version.project_id.clone(),
            version_id: version.id.clone(),
            title,
            version_number: if index.version_id.is_empty() {
                version.version_number.clone()
            } else {
                index.version_id.clone()
            },
            file: None,
        },
        recipe: needs.loader.recipe().to_string(),
        loader: needs.loader,
        minecraft: needs.minecraft,
        loader_version: needs.loader_version,
        memory: SUGGESTED_MEMORY,
        server_files,
        client_only: index.files.len() - server_files,
    })
}

/// Where a pack from a file is kept: `<data>/cache/modpacks/<name>`, for a name
/// [`cache_file`] gave it ("file-" and hex, ".mrpack").
fn local_pack(paths: &Paths, name: &str) -> Result<PathBuf> {
    let ok = name
        .strip_prefix("file-")
        .and_then(|rest| rest.strip_suffix(".mrpack"))
        .is_some_and(|hash| !hash.is_empty() && hash.chars().all(|c| c.is_ascii_hexdigit()));
    if !ok {
        return Err(Error::InvalidState(
            "That isn't a modpack Raptr kept.".into(),
        ));
    }
    let path = paths.root().join("cache").join("modpacks").join(name);
    if !path.is_file() {
        return Err(Error::InvalidState(
            "The modpack's file is gone from Raptr's cache. Make the server again from the \
             .mrpack."
                .into(),
        ));
    }
    Ok(path)
}

/// Copies a `.mrpack` into `<data>/cache/modpacks`, named by its SHA-256 (the same file
/// is kept once), and reads its index. Returns the name it got.
fn cache_file(paths: &Paths, file: &Path) -> Result<(String, PathBuf, Index)> {
    let meta = std::fs::metadata(file).map_err(Error::io("read", file))?;
    if !meta.is_file() {
        return Err(Error::InvalidState("Pick a .mrpack file.".into()));
    }
    // Checked before copying: a pack Raptr can't run would sit in the cache for nothing.
    read_index(file)?.requirements()?;
    let mut hasher = sha2::Sha256::new();
    let mut source = std::fs::File::open(file).map_err(Error::io("read", file))?;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match source.read(&mut buf).map_err(Error::io("read", file))? {
            0 => break,
            n => hasher.update(&buf[..n]),
        }
    }
    let name = format!("file-{}.mrpack", &hex::encode(hasher.finalize())[..32]);
    let folder = paths.root().join("cache").join("modpacks");
    let dest = folder.join(&name);
    if !dest.is_file() {
        std::fs::create_dir_all(&folder).map_err(Error::io("create folder", &folder))?;
        let part = folder.join(format!(
            "{name}.{}.part",
            crate::storage::files::unique_suffix()
        ));
        std::fs::copy(file, &part).map_err(|e| {
            let _ = std::fs::remove_file(&part);
            Error::io("copy", &part)(e)
        })?;
        std::fs::rename(&part, &dest).map_err(|e| {
            let _ = std::fs::remove_file(&part);
            Error::io("move", &dest)(e)
        })?;
    }
    let index = read_index(&dest)?;
    Ok((name, dest, index))
}

/// What a `.mrpack` on this computer needs; it's kept in the cache to install from.
pub fn plan_file(paths: &Paths, file: &Path) -> Result<ModpackPlan> {
    let (name, _, index) = cache_file(paths, file)?;
    let needs = index.requirements()?;
    let title = if index.name.trim().is_empty() {
        file.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Modpack".into())
    } else {
        index.name.trim().to_string()
    };
    let server_files = index.files.iter().filter(|f| f.for_server()).count();
    Ok(ModpackPlan {
        modpack: ModpackRef {
            project_id: String::new(),
            version_id: String::new(),
            title,
            version_number: index.version_id.clone(),
            file: Some(name),
        },
        recipe: needs.loader.recipe().to_string(),
        loader: needs.loader,
        minecraft: needs.minecraft,
        loader_version: needs.loader_version,
        memory: SUGGESTED_MEMORY,
        server_files,
        client_only: index.files.len() - server_files,
    })
}

fn sha512_matches(path: &Path, expected: &str) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut hasher = sha2::Sha512::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match std::io::Read::read(&mut file, &mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(_) => return false,
        }
    }
    hex::encode(hasher.finalize()).eq_ignore_ascii_case(expected)
}

/// Downloads one pack file, trying each allowed mirror in turn.
async fn download_file(
    http: &reqwest::Client,
    file: &IndexFile,
    folder: &Path,
    dest: &Path,
) -> Result<()> {
    let checksum = file
        .checksum()
        .ok_or_else(|| Error::Other(format!("the modpack lists {} without a hash", file.path)))?;
    if let (Some(expected), true) = (file.hashes.get("sha512"), dest.exists()) {
        let (dest, expected) = (dest.to_path_buf(), expected.clone());
        let same = tokio::task::spawn_blocking(move || sha512_matches(&dest, &expected))
            .await
            .unwrap_or(false);
        if same {
            return Ok(());
        }
    }
    let mut last = None;
    for url in file.downloads.iter().filter(|u| allowed_url(u)) {
        match download::download_inside(http, url, Some(&checksum), folder, dest, |_| {}).await {
            Ok(()) => return Ok(()),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| {
        Error::Other(format!(
            "the modpack lists {} from a site Modrinth doesn't allow",
            file.path
        ))
    }))
}

/// Copies `overrides/` and then `server-overrides/` from the pack into `folder`.
/// Returns how many files were written.
fn extract_overrides(archive: &Path, folder: &Path) -> Result<usize> {
    let mut zip = open_zip(archive)?;
    let real_root = folder.canonicalize().map_err(Error::io("open", folder))?;
    let mut written = 0;
    for prefix in ["overrides/", "server-overrides/"] {
        for i in 0..zip.len() {
            let mut entry = zip
                .by_index(i)
                .map_err(|e| Error::Other(format!("couldn't read the modpack: {e}")))?;
            // A name that isn't valid text can't be one of ours: skip it.
            let Ok(name) = entry.name().map(|n| n.into_owned()) else {
                continue;
            };
            let Some(rest) = name.strip_prefix(prefix) else {
                continue;
            };
            if entry.is_dir() || rest.is_empty() {
                continue;
            }
            let Some(rel) = safe_path(rest).filter(|_| entry.enclosed_name().is_some()) else {
                tracing::warn!("skipped unsafe modpack path {name}");
                continue;
            };
            // Checked to land inside, and replaced rather than written through a
            // symlink the server may have left there.
            let dest = folder.join(rel);
            crate::storage::files::copy_inside(&real_root, &dest, &mut entry, None)?;
            written += 1;
        }
    }
    Ok(written)
}

/// Installs the pack's files into the server (after the loader is installed).
pub(crate) async fn install(inner: &Arc<Inner>, id: &str, config: &ServerConfig) -> Result<()> {
    let Some(pack) = &config.modpack else {
        return Ok(());
    };
    let folder = inner.paths.server(id);
    let (archive, index) = match &pack.file {
        Some(name) => {
            inner.say(id, format!("Reading the modpack {}…", pack.title));
            let archive = local_pack(&inner.paths, name)?;
            let path = archive.clone();
            let index = tokio::task::spawn_blocking(move || read_index(&path))
                .await
                .map_err(|e| Error::Other(e.to_string()))??;
            (archive, index)
        }
        None => {
            inner.say(id, format!("Downloading the modpack {}…", pack.title));
            let (_, archive, index) = fetch(&inner.http, &inner.paths, &pack.version_id).await?;
            (archive, index)
        }
    };

    // Check every path and source before writing anything.
    let mut jobs = Vec::new();
    for file in index.files.iter().filter(|f| f.for_server()) {
        let rel = safe_path(&file.path).ok_or_else(|| {
            Error::Other(format!("the modpack has an unsafe path: {}", file.path))
        })?;
        if !file.downloads.iter().any(|u| allowed_url(u)) {
            return Err(Error::Other(format!(
                "the modpack lists {} from a site Modrinth doesn't allow",
                file.path
            )));
        }
        jobs.push((file.clone(), folder.join(rel)));
    }

    let total = jobs.len();
    inner.say(id, format!("Downloading {total} modpack files…"));
    let done = AtomicUsize::new(0);
    let step = (total / 10).max(1);
    let http = &inner.http;
    let folder = &folder;
    let results: Vec<Result<()>> = futures_util::stream::iter(jobs)
        .map(|(file, dest)| {
            let done = &done;
            async move {
                download_file(http, &file, folder, &dest).await?;
                let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                if n.is_multiple_of(step) && n < total {
                    inner.say(id, format!("Modpack files: {n} of {total}"));
                }
                Ok(())
            }
        })
        .buffer_unordered(PARALLEL)
        .collect()
        .await;
    results.into_iter().collect::<Result<Vec<()>>>()?;
    inner.say(id, format!("Modpack files: {total} of {total}"));

    inner.say(id, "Copying the modpack's settings…".into());
    let dest = folder.clone();
    let copied = tokio::task::spawn_blocking(move || extract_overrides(&archive, &dest))
        .await
        .map_err(|e| Error::Other(e.to_string()))??;
    inner.say(id, format!("Copied {copied} override files."));

    let label = if pack.version_number.is_empty() {
        pack.title.clone()
    } else {
        format!("{} {}", pack.title, pack.version_number)
    };
    inner.say(id, format!("Installed the modpack {label}."));
    inner.log(
        id,
        crate::storage::activity::Event::new(
            crate::storage::activity::Kind::Install,
            format!("Installed modpack {label}"),
        )
        .event("modpack")
        .subject(label.as_str()),
    );
    Ok(())
}

impl crate::Core {
    /// Searches Modrinth for modpacks that run on Fabric, Forge or NeoForge.
    pub fn search_modpacks(
        &self,
        query: &str,
        sort: Sort,
    ) -> impl Future<Output = Result<Vec<ModpackHit>>> + 'static {
        let http = self.inner.http.clone();
        let query = query.to_string();
        self.spawn(async move { search(&http, &query, sort).await })
    }

    /// A modpack's versions that use a supported loader, newest first.
    pub fn modpack_versions(
        &self,
        project_id: &str,
    ) -> impl Future<Output = Result<Vec<ModpackVersion>>> + 'static {
        let http = self.inner.http.clone();
        let project = project_id.to_string();
        self.spawn(async move { versions(&http, &project).await })
    }

    /// Downloads a modpack version and says what a server for it needs.
    pub fn modpack_plan(
        &self,
        version_id: &str,
    ) -> impl Future<Output = Result<ModpackPlan>> + 'static {
        let (http, paths) = (self.inner.http.clone(), self.inner.paths.clone());
        let version_id = version_id.to_string();
        self.spawn(async move { plan(&http, &paths, &version_id).await })
    }

    /// Reads a `.mrpack` on this computer and says what a server for it needs. The file
    /// is copied into Raptr's cache to install from; the original is left alone.
    pub fn modpack_plan_file(
        &self,
        file: &Path,
    ) -> impl Future<Output = Result<ModpackPlan>> + 'static {
        let paths = self.inner.paths.clone();
        let file = file.to_path_buf();
        self.spawn(async move {
            tokio::task::spawn_blocking(move || plan_file(&paths, &file))
                .await
                .map_err(|e| Error::Other(e.to_string()))?
        })
    }
}

#[cfg(test)]
mod tests;

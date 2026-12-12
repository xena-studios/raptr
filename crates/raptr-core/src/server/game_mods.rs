//! Other games' mods: Thunderstore packages (Valheim's BepInEx mods, with their
//! dependencies) and uMod plugins (Rust's Oxide and Carbon), from the egg's
//! `raptr.mods`; and Steam Workshop items, kept in the setting its `raptr.workshop`
//! names. Minecraft's add-ons are Modrinth's, in [`super::addons`].

use std::collections::BTreeSet;
use std::future::Future;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;

use crate::catalog::recipe::{GameMods, ModSource, Recipe, Workshop};
use crate::{Error, Result};

use super::{Core, Inner};

const THUNDERSTORE: &str = "https://thunderstore.io";
const UMOD: &str = "https://umod.org";
const STEAM_FILE_DETAILS: &str =
    "https://api.steampowered.com/ISteamRemoteStorage/GetPublishedFileDetails/v1/";
/// The most packages one install brings in, dependencies included.
const MAX_PACKAGES: usize = 40;
/// The biggest download one package may be.
const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;

/// A mod found by a search.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModHit {
    /// What to pass to install: `Namespace-Name` (Thunderstore) or the plugin's file
    /// name without `.cs` (uMod).
    pub id: String,
    pub name: String,
    pub author: String,
    pub description: String,
    pub icon: Option<String>,
    pub downloads: u64,
    pub version: Option<String>,
    pub url: Option<String>,
}

/// A mod in the server's folder.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InstalledMod {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    /// Its file or folder, relative to the server's folder.
    pub path: String,
}

/// A Steam Workshop item, as Steam describes it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WorkshopItem {
    pub id: String,
    pub title: Option<String>,
    pub preview: Option<String>,
    /// It's from another game's Workshop: it won't load.
    pub other_game: bool,
}

/// Where a server's mods come from, and whether they can be added now.
#[derive(Debug, Clone, PartialEq)]
pub struct ModsFor {
    pub mods: GameMods,
    /// The folder they go in; `None` while the mod loader is off.
    pub dir: Option<String>,
}

impl ModsFor {
    /// Why mods can't be added now, in words.
    pub fn off_reason(&self, recipe: &Recipe) -> Option<String> {
        if self.dir.is_some() {
            return None;
        }
        let setting = self.mods.variable.as_ref().and_then(|key| {
            recipe
                .variables
                .iter()
                .find(|v| &v.key == key)
                .map(|v| v.label.clone())
        });
        let choices: Vec<&str> = self
            .mods
            .dirs
            .keys()
            .map(String::as_str)
            .filter(|k| *k != "*")
            .collect();
        Some(match setting {
            Some(label) => format!(
                "Mods need a mod loader: set {label} to {} under Settings, then reinstall.",
                choices.join(" or ")
            ),
            None => "Mods aren't on for this server.".into(),
        })
    }
}

/// The ids in a Workshop setting: numbers, or links with `?id=`.
pub fn workshop_ids(text: &str) -> Vec<String> {
    let mut seen = BTreeSet::new();
    text.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter_map(|part| {
            let part = part.trim();
            let id = match part.find("id=") {
                Some(i) => &part[i + 3..],
                None => part,
            };
            let digits: String = id.chars().take_while(char::is_ascii_digit).collect();
            (digits.len() >= 3 && digits.len() <= 20).then_some(digits)
        })
        .filter(|id| seen.insert(id.clone()))
        .collect()
}

/// `[Info("Title", "Author", "1.2.3")]` in a uMod plugin: its title and version.
pub fn umod_info(source: &str) -> Option<(String, String)> {
    let start = source.find("[Info(")? + "[Info(".len();
    let args = &source[start..start + source[start..].find(")]")?];
    let parts: Vec<&str> = args
        .split(',')
        .map(|p| p.trim().trim_matches('"'))
        .collect();
    Some((parts.first()?.to_string(), parts.get(2)?.to_string()))
}

/// Unpacks a Thunderstore package (a zip) for BepInEx: its `plugins/` (or, without
/// one, its own files) into `dest`, `config/` next to the plugins folder where there's
/// nothing yet, and `patchers/` into `patchers/<name>`. Keeps its `manifest.json` in
/// `dest` so the list knows its name and version.
pub fn unpack_package(zip: &[u8], plugins: &Path, name: &str) -> Result<()> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip))
        .map_err(|e| Error::Other(format!("the package isn't a zip: {e}")))?;
    let base = plugins.parent().unwrap_or(plugins);
    let dest = plugins.join(name);
    let has_plugins = (0..archive.len()).any(|i| {
        archive
            .by_index(i)
            .ok()
            .and_then(|f| f.enclosed_name())
            .is_some_and(|p| p.starts_with("plugins"))
    });
    std::fs::create_dir_all(&dest).map_err(Error::io("create folder", &dest))?;
    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| Error::Other(format!("the package is damaged: {e}")))?;
        let Some(path) = file.enclosed_name() else {
            continue;
        };
        if file.is_dir() {
            continue;
        }
        let mut parts = path.components();
        let first = parts
            .next()
            .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let rest: PathBuf = parts.collect();
        let target = match first.as_str() {
            "plugins" => dest.join(&rest),
            "config" => {
                let to = base.join("config").join(&rest);
                if to.exists() {
                    continue; // the server's own settings stay
                }
                to
            }
            "patchers" => base.join("patchers").join(name).join(&rest),
            "manifest.json" if rest.as_os_str().is_empty() => dest.join("manifest.json"),
            // Thunderstore's page files.
            "icon.png" | "readme.md" | "changelog.md" | "license" | "license.md" => continue,
            _ if has_plugins => continue,
            _ => dest.join(&path),
        };
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(Error::io("create folder", parent))?;
        }
        let mut data = Vec::new();
        file.read_to_end(&mut data)
            .map_err(|e| Error::Other(format!("the package is damaged: {e}")))?;
        std::fs::write(&target, data).map_err(Error::io("write", &target))?;
    }
    Ok(())
}

/// `Namespace-Name-1.2.3` → `Namespace-Name`.
fn without_version(full: &str) -> &str {
    match full.rsplit_once('-') {
        Some((name, version)) if version.chars().next().is_some_and(|c| c.is_ascii_digit()) => name,
        _ => full,
    }
}

fn checked_id(id: &str) -> Result<&str> {
    let id = id.trim();
    let ok = !id.is_empty()
        && id.len() <= 128
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
        && !id.contains("..");
    ok.then_some(id)
        .ok_or_else(|| Error::InvalidState(format!("{id:?} isn't a mod's id")))
}

async fn get_json(http: &reqwest::Client, url: &str) -> Result<Value> {
    http.get(url)
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| Error::Other(format!("couldn't reach the mod site: {e}")))?
        .json()
        .await
        .map_err(|e| Error::Other(format!("the mod site's answer didn't read: {e}")))
}

async fn download(http: &reqwest::Client, url: &str) -> Result<Vec<u8>> {
    let response = http
        .get(url)
        .timeout(std::time::Duration::from_secs(300))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| Error::Other(format!("couldn't download {url}: {e}")))?;
    if response.content_length().is_some_and(|n| n > MAX_DOWNLOAD) {
        return Err(Error::Other("that download is too big".into()));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|e| Error::Other(format!("the download broke off: {e}")))?;
    Ok(bytes.to_vec())
}

fn str_of(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

async fn search_thunderstore(
    http: &reqwest::Client,
    community: &str,
    query: &str,
) -> Result<Vec<ModHit>> {
    let mut url = reqwest::Url::parse(&format!(
        "{THUNDERSTORE}/api/cyberstorm/listing/{community}/"
    ))
    .map_err(|e| Error::Other(e.to_string()))?;
    url.query_pairs_mut()
        .append_pair("q", query)
        .append_pair("page_size", "30")
        .append_pair("ordering", "most-downloaded");
    let body = get_json(http, url.as_str()).await?;
    Ok(body["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["is_deprecated"] != Value::Bool(true) && r["is_nsfw"] != Value::Bool(true))
        .map(|r| {
            let (ns, name) = (str_of(r, "namespace"), str_of(r, "name"));
            ModHit {
                id: format!("{ns}-{name}"),
                name: name.replace('_', " "),
                author: ns.clone(),
                description: str_of(r, "description"),
                icon: r["icon_url"].as_str().map(str::to_string),
                downloads: r["download_count"].as_u64().unwrap_or(0),
                version: None,
                url: Some(format!("{THUNDERSTORE}/c/{community}/p/{ns}/{name}/")),
            }
        })
        .collect())
}

async fn search_umod(http: &reqwest::Client, game: &str, query: &str) -> Result<Vec<ModHit>> {
    let mut url = reqwest::Url::parse(&format!("{UMOD}/plugins/search.json"))
        .map_err(|e| Error::Other(e.to_string()))?;
    url.query_pairs_mut()
        .append_pair("query", query)
        .append_pair("page", "1")
        .append_pair("sort", "downloads")
        .append_pair("sortdir", "desc")
        .append_pair("categories[]", game);
    let body = get_json(http, url.as_str()).await?;
    Ok(body["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let download = str_of(r, "download_url");
            let file = download
                .rsplit('/')
                .next()?
                .strip_suffix(".cs")?
                .to_string();
            Some(ModHit {
                id: file,
                name: str_of(r, "title"),
                author: str_of(r, "author"),
                description: str_of(r, "description"),
                icon: r["icon_url"]
                    .as_str()
                    .filter(|u| !u.is_empty())
                    .map(str::to_string),
                downloads: r["downloads"].as_u64().unwrap_or(0),
                version: r["latest_release_version_formatted"]
                    .as_str()
                    .map(|v| v.trim_start_matches('v').to_string()),
                url: r["url"].as_str().map(str::to_string),
            })
        })
        .collect())
}

impl Inner {
    /// Where this server's mods come from and go, when its egg says.
    pub(crate) fn mods_for(&self, id: &str) -> Option<(Recipe, ModsFor)> {
        let config = self.config(id).ok()?;
        let recipe = self.recipe(&config.recipe)?;
        let mods = recipe.egg.as_ref()?.mods.clone()?;
        let dir = mods.dir(&recipe, &config.values);
        Some((recipe, ModsFor { mods, dir }))
    }

    fn mods_dir(&self, id: &str) -> Result<(ModsFor, PathBuf)> {
        let (recipe, mods) = self
            .mods_for(id)
            .ok_or_else(|| Error::InvalidState("This game has no mods Raptr can add.".into()))?;
        let Some(dir) = mods.dir.clone() else {
            return Err(Error::InvalidState(
                mods.off_reason(&recipe).unwrap_or_default(),
            ));
        };
        Ok((mods, self.paths.server(id).join(dir)))
    }
}

/// Installs a Thunderstore package and what it depends on (but not what the egg
/// installs itself, or what's there already). Returns the packages added.
async fn install_thunderstore(
    inner: &Arc<Inner>,
    id: &str,
    mods: &GameMods,
    plugins: &Path,
    package: &str,
) -> Result<Vec<String>> {
    let skip: BTreeSet<String> = mods.skip.iter().map(|s| s.to_lowercase()).collect();
    let mut queue = vec![package.to_string()];
    let mut done = BTreeSet::new();
    let mut added = Vec::new();
    while let Some(next) = queue.pop() {
        let name = without_version(&next).to_string();
        if !done.insert(name.to_lowercase()) || skip.contains(&name.to_lowercase()) {
            continue;
        }
        if done.len() > MAX_PACKAGES {
            return Err(Error::Other("that mod needs too many others".into()));
        }
        // Already there (and not the one asked for): leave it.
        if name != package && plugins.join(&name).join("manifest.json").is_file() {
            continue;
        }
        let (ns, pkg) = name
            .split_once('-')
            .ok_or_else(|| Error::InvalidState(format!("{name} isn't a Thunderstore package")))?;
        let info = get_json(
            &inner.http,
            &format!("{THUNDERSTORE}/api/experimental/package/{ns}/{pkg}/"),
        )
        .await?;
        let latest = &info["latest"];
        let url = latest["download_url"]
            .as_str()
            .filter(|u| u.starts_with(THUNDERSTORE))
            .ok_or_else(|| Error::Other(format!("Thunderstore has no download for {name}")))?;
        inner.say(
            id,
            format!(
                "Downloading {name} {}…",
                latest["version_number"].as_str().unwrap_or_default()
            ),
        );
        let zip = download(&inner.http, url).await?;
        let (plugins_dir, folder) = (plugins.to_path_buf(), name.clone());
        tokio::task::spawn_blocking(move || {
            let _ = std::fs::remove_dir_all(plugins_dir.join(&folder));
            unpack_package(&zip, &plugins_dir, &folder)
        })
        .await
        .map_err(|e| Error::Other(e.to_string()))??;
        added.push(name);
        for dep in latest["dependencies"].as_array().into_iter().flatten() {
            if let Some(dep) = dep.as_str() {
                queue.push(dep.to_string());
            }
        }
    }
    Ok(added)
}

impl Core {
    /// Searches the server's mod site (Thunderstore, uMod) for mods that fit its game.
    pub fn search_game_mods(
        &self,
        id: &str,
        query: &str,
    ) -> impl Future<Output = Result<Vec<ModHit>>> + 'static {
        let inner = self.inner.clone();
        let (id, query) = (id.to_string(), query.trim().to_string());
        self.spawn(async move {
            let (_, mods) = inner.mods_for(&id).ok_or_else(|| {
                Error::InvalidState("This game has no mods Raptr can add.".into())
            })?;
            match mods.mods.source {
                ModSource::Thunderstore => {
                    search_thunderstore(&inner.http, &mods.mods.community, &query).await
                }
                ModSource::Umod => search_umod(&inner.http, &mods.mods.community, &query).await,
            }
        })
    }

    /// The mods in the server's folder.
    pub fn installed_game_mods(&self, id: &str) -> Result<Vec<InstalledMod>> {
        let (mods, dir) = self.inner.mods_dir(id)?;
        let folder = self.inner.paths.server(id);
        let rel = |p: &Path| {
            p.strip_prefix(&folder)
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default()
        };
        let mut out = Vec::new();
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            match mods.mods.source {
                ModSource::Thunderstore if path.is_dir() => {
                    let manifest: Value = std::fs::read_to_string(path.join("manifest.json"))
                        .ok()
                        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
                        .unwrap_or_default();
                    out.push(InstalledMod {
                        id: name.clone(),
                        name: manifest["name"]
                            .as_str()
                            .map_or_else(|| name.clone(), |n| n.replace('_', " ")),
                        version: manifest["version_number"].as_str().map(str::to_string),
                        path: rel(&path),
                    });
                }
                // Mods put there by hand, outside a package's folder.
                ModSource::Thunderstore if name.ends_with(".dll") => out.push(InstalledMod {
                    id: name.clone(),
                    name: name.trim_end_matches(".dll").to_string(),
                    version: None,
                    path: rel(&path),
                }),
                ModSource::Umod if name.ends_with(".cs") => {
                    let info = std::fs::read_to_string(&path)
                        .ok()
                        .and_then(|t| umod_info(&t));
                    out.push(InstalledMod {
                        id: name.trim_end_matches(".cs").to_string(),
                        name: info
                            .as_ref()
                            .map_or_else(|| name.trim_end_matches(".cs").into(), |i| i.0.clone()),
                        version: info.map(|i| i.1),
                        path: rel(&path),
                    });
                }
                _ => {}
            }
        }
        out.sort_by_key(|m| m.name.to_lowercase());
        Ok(out)
    }

    /// Installs a mod (and, from Thunderstore, what it needs). Returns what was added.
    /// Mods load at the next start.
    pub fn install_game_mod(
        &self,
        id: &str,
        mod_id: &str,
    ) -> impl Future<Output = Result<Vec<String>>> + 'static {
        let inner = self.inner.clone();
        let id = id.to_string();
        let mod_id = checked_id(mod_id).map(str::to_string);
        self.spawn(async move {
            let mod_id = mod_id?;
            let (mods, dir) = inner.mods_dir(&id)?;
            std::fs::create_dir_all(&dir).map_err(Error::io("create folder", &dir))?;
            let added = match mods.mods.source {
                ModSource::Thunderstore => {
                    install_thunderstore(&inner, &id, &mods.mods, &dir, &mod_id).await?
                }
                ModSource::Umod => {
                    let source =
                        download(&inner.http, &format!("{UMOD}/plugins/{mod_id}.cs")).await?;
                    let text = String::from_utf8(source)
                        .ok()
                        .filter(|t| umod_info(t).is_some())
                        .ok_or_else(|| {
                            Error::Other(format!("uMod has no plugin called {mod_id}"))
                        })?;
                    let file = dir.join(format!("{mod_id}.cs"));
                    std::fs::write(&file, text).map_err(Error::io("write", &file))?;
                    vec![mod_id.clone()]
                }
            };
            inner.log(
                &id,
                crate::storage::activity::Event::new(
                    crate::storage::activity::Kind::Addons,
                    format!("Added {}", added.join(", ")),
                )
                .event("mod_added")
                .subject(mod_id.as_str()),
            );
            Ok(added)
        })
    }

    /// Removes a mod from the server's folder (into its trash).
    pub fn remove_game_mod(&self, id: &str, mod_id: &str) -> Result<()> {
        let mod_id = checked_id(mod_id)?;
        let installed = self.installed_game_mods(id)?;
        let found = installed
            .iter()
            .find(|m| m.id == mod_id)
            .ok_or_else(|| Error::InvalidState(format!("{mod_id} isn't installed")))?;
        crate::storage::trash::delete(&self.inner.paths, id, std::slice::from_ref(&found.path))?;
        self.inner.log(
            id,
            crate::storage::activity::Event::new(
                crate::storage::activity::Kind::Addons,
                format!("Removed {}", found.name),
            )
            .event("mod_removed")
            .subject(mod_id),
        );
        Ok(())
    }

    /// The server's Workshop setting and what it holds.
    pub fn workshop_of(&self, id: &str) -> Option<(Workshop, Vec<String>)> {
        let config = self.inner.config(id).ok()?;
        let recipe = self.inner.recipe(&config.recipe)?;
        let workshop = recipe.egg.as_ref()?.workshop.clone()?;
        let default = recipe
            .variables
            .iter()
            .find(|v| v.key == workshop.variable)
            .map(|v| v.default.clone())
            .unwrap_or_default();
        let text = config
            .values
            .get(&workshop.variable)
            .cloned()
            .unwrap_or(default);
        let ids = workshop_ids(&text);
        Some((workshop, ids))
    }

    /// The server's Workshop items, with their names and pictures from Steam.
    pub fn workshop_items(
        &self,
        id: &str,
    ) -> impl Future<Output = Result<(Workshop, Vec<WorkshopItem>)>> + 'static {
        let http = self.inner.http.clone();
        let found = self.workshop_of(id);
        self.spawn(async move {
            let (workshop, ids) = found.ok_or_else(|| {
                Error::InvalidState("This game has no Steam Workshop setting.".into())
            })?;
            let mut items: Vec<WorkshopItem> = ids
                .iter()
                .map(|i| WorkshopItem {
                    id: i.clone(),
                    title: None,
                    preview: None,
                    other_game: false,
                })
                .collect();
            if items.is_empty() {
                return Ok((workshop, items));
            }
            let mut form = vec![("itemcount".to_string(), ids.len().to_string())];
            for (n, i) in ids.iter().enumerate() {
                form.push((format!("publishedfileids[{n}]"), i.clone()));
            }
            // Names are a nicety: without Steam, the ids are still listed.
            if let Ok(body) = async {
                http.post(STEAM_FILE_DETAILS)
                    .form(&form)
                    .timeout(std::time::Duration::from_secs(20))
                    .send()
                    .await?
                    .error_for_status()?
                    .json::<Value>()
                    .await
            }
            .await
            {
                for d in body["response"]["publishedfiledetails"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    let Some(item) = items
                        .iter_mut()
                        .find(|i| d["publishedfileid"].as_str() == Some(i.id.as_str()))
                    else {
                        continue;
                    };
                    item.title = d["title"].as_str().map(str::to_string);
                    item.preview = d["preview_url"]
                        .as_str()
                        .filter(|u| u.starts_with("https://"))
                        .map(str::to_string);
                    item.other_game = d["consumer_app_id"]
                        .as_u64()
                        .is_some_and(|app| app != u64::from(workshop.app_id));
                }
            }
            Ok((workshop, items))
        })
    }

    /// Sets the server's Workshop items (ids or links). Used at its next restart, or
    /// reinstall, as the game's egg says.
    pub fn set_workshop_items(&self, id: &str, items: &[String]) -> Result<Vec<String>> {
        let (workshop, _) = self.workshop_of(id).ok_or_else(|| {
            Error::InvalidState("This game has no Steam Workshop setting.".into())
        })?;
        let ids = workshop_ids(&items.join(","));
        if workshop.collection && ids.len() > 1 {
            return Err(Error::InvalidState(
                "This game takes one Workshop collection: pick its id.".into(),
            ));
        }
        let value = ids.join(",");
        self.inner.modify_config(id, |config| {
            config
                .values
                .insert(workshop.variable.clone(), value.clone());
            Ok(())
        })?;
        self.inner.log(
            id,
            crate::storage::activity::Event::new(
                crate::storage::activity::Kind::Addons,
                format!(
                    "Workshop items: {}",
                    if ids.is_empty() { "none" } else { &value }
                ),
            )
            .event("workshop_set"),
        );
        Ok(ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn workshop_ids_come_from_numbers_and_links() {
        assert_eq!(
            workshop_ids(
                "731604991, https://steamcommunity.com/sharedfiles/filedetails/?id=1999447172&x=1\n731604991"
            ),
            ["731604991", "1999447172"]
        );
        assert!(workshop_ids("").is_empty());
        assert!(workshop_ids("abc, 12").is_empty());
    }

    #[test]
    fn umod_plugins_say_their_name_and_version() {
        let source = "namespace Oxide.Plugins\n{\n    [Info(\"Custom Auto Kits\", \"Someone\", \"1.2.6\")]\n    [Description(\"x\")]\n    class CustomAutoKits : RustPlugin {}\n}";
        assert_eq!(
            umod_info(source),
            Some(("Custom Auto Kits".into(), "1.2.6".into()))
        );
        assert_eq!(umod_info("class X {}"), None);
    }

    #[test]
    fn thunderstore_names_drop_their_version() {
        assert_eq!(
            without_version("ValheimModding-Jotunn-2.30.3"),
            "ValheimModding-Jotunn"
        );
        assert_eq!(
            without_version("RandyKnapp-EpicLoot"),
            "RandyKnapp-EpicLoot"
        );
        assert!(checked_id("../etc").is_err());
        assert!(checked_id("RandyKnapp-EpicLoot").is_ok());
    }

    fn zip(files: &[(&str, &str)]) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(&mut out);
        for (name, text) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        out.into_inner()
    }

    #[test]
    fn packages_unpack_where_bepinex_looks() {
        let dir = tempfile::tempdir().unwrap();
        let plugins = dir.path().join("BepInEx/plugins");
        std::fs::create_dir_all(dir.path().join("BepInEx/config")).unwrap();
        std::fs::write(dir.path().join("BepInEx/config/mine.cfg"), "kept").unwrap();
        // A package with a plugins folder, config and patchers.
        let package = zip(&[
            (
                "manifest.json",
                r#"{"name":"EpicLoot","version_number":"0.16.2"}"#,
            ),
            ("icon.png", "png"),
            ("README.md", "readme"),
            ("plugins/EpicLoot.dll", "dll"),
            ("plugins/Assets/loot.bundle", "bundle"),
            ("config/mine.cfg", "theirs"),
            ("config/new.cfg", "new"),
            ("patchers/Patch.dll", "patch"),
        ]);
        unpack_package(&package, &plugins, "RandyKnapp-EpicLoot").unwrap();
        let read = |p: &str| std::fs::read_to_string(dir.path().join(p)).ok();
        assert_eq!(
            read("BepInEx/plugins/RandyKnapp-EpicLoot/EpicLoot.dll").as_deref(),
            Some("dll")
        );
        assert_eq!(
            read("BepInEx/plugins/RandyKnapp-EpicLoot/Assets/loot.bundle").as_deref(),
            Some("bundle")
        );
        assert!(read("BepInEx/plugins/RandyKnapp-EpicLoot/manifest.json").is_some());
        assert_eq!(read("BepInEx/plugins/RandyKnapp-EpicLoot/icon.png"), None);
        assert_eq!(read("BepInEx/config/mine.cfg").as_deref(), Some("kept"));
        assert_eq!(read("BepInEx/config/new.cfg").as_deref(), Some("new"));
        assert_eq!(
            read("BepInEx/patchers/RandyKnapp-EpicLoot/Patch.dll").as_deref(),
            Some("patch")
        );
        // A package with its dll at the top.
        let flat = zip(&[("manifest.json", "{}"), ("Jotunn.dll", "dll")]);
        unpack_package(&flat, &plugins, "ValheimModding-Jotunn").unwrap();
        assert_eq!(
            read("BepInEx/plugins/ValheimModding-Jotunn/Jotunn.dll").as_deref(),
            Some("dll")
        );
        // A path out of the folder is never written.
        let evil = zip(&[("../../evil.dll", "x")]);
        unpack_package(&evil, &plugins, "Bad-Pkg").unwrap();
        assert!(!dir.path().join("evil.dll").exists());
    }
}

/// Against the real sites: `cargo test -p raptr-core live_mod_sites -- --ignored`.
#[cfg(test)]
mod live {
    use super::*;

    #[tokio::test]
    #[ignore = "uses the internet"]
    async fn live_mod_sites() {
        let http = reqwest::Client::builder()
            .user_agent(crate::USER_AGENT)
            .build()
            .unwrap();
        let hits = search_thunderstore(&http, "valheim", "epic loot")
            .await
            .unwrap();
        assert!(
            hits.iter().any(|h| h.id == "RandyKnapp-EpicLoot"),
            "{hits:#?}"
        );
        let hits = search_umod(&http, "rust", "kits").await.unwrap();
        assert!(!hits.is_empty());
        assert!(hits.iter().all(|h| !h.id.is_empty() && !h.id.contains('/')));
        let source = download(&http, &format!("{UMOD}/plugins/{}.cs", hits[0].id))
            .await
            .unwrap();
        assert!(umod_info(&String::from_utf8(source).unwrap()).is_some());
        // A small package and its unpacking.
        let info = get_json(
            &http,
            &format!("{THUNDERSTORE}/api/experimental/package/ValheimModding/JsonDotNET/"),
        )
        .await
        .unwrap();
        let zip = download(&http, info["latest"]["download_url"].as_str().unwrap())
            .await
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let plugins = dir.path().join("BepInEx/plugins");
        unpack_package(&zip, &plugins, "ValheimModding-JsonDotNET").unwrap();
        let files: Vec<_> = walkdir::WalkDir::new(plugins.join("ValheimModding-JsonDotNET"))
            .into_iter()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "dll"))
            .collect();
        assert!(!files.is_empty());
    }
}

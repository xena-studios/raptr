//! Tools for one server: picking its Java,
//! disk usage, the Minecraft server-list icon and description (MOTD), changing its
//! version or type, sharing its log on mclo.gs, a connection test from the internet,
//! and reading its activity log.

use std::collections::BTreeMap;
use std::future::Future;
use std::io::{Read, Seek, SeekFrom};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use crate::catalog::recipe::{Recipe, RuntimeKind};
use crate::storage::activity::{self, Kind};
use crate::{Error, Result, ServerConfig, ServerState};

/// Java versions offered in Settings. Adoptium has builds for each.
pub const JAVA_VERSIONS: [u32; 5] = [8, 11, 17, 21, 25];

/// The game name Minecraft: Java Edition recipes share.
pub const MINECRAFT_JAVA: &str = "Minecraft: Java Edition";
/// The game name of the Bedrock recipe.
pub const MINECRAFT_BEDROCK: &str = "Minecraft: Bedrock Edition";

/// The file Minecraft shows in the multiplayer list, in the server's folder.
pub const ICON_FILE: &str = "server-icon.png";
/// Minecraft only accepts a 64×64 PNG.
pub const ICON_SIZE: u32 = 64;

/// mclo.gs takes up to 10 MB.
const LOG_LIMIT: u64 = 10 * 1024 * 1024;
/// …and up to 25,000 lines.
const LOG_LINES: usize = 25_000;

const MCLOGS_URL: &str = "https://api.mclo.gs/1/log";
const IPIFY_URL: &str = "https://api.ipify.org";

/// Whether players on the internet can reach a server, from [`crate::Core::connection_test`].
#[derive(Debug, Clone, PartialEq)]
pub struct Reachability {
    pub reachable: bool,
    /// The public address that was tested, "203.0.113.9:25565".
    pub address: String,
    /// What the test found, in words.
    pub detail: String,
}

pub fn is_minecraft_java(recipe: &Recipe) -> bool {
    recipe.game == MINECRAFT_JAVA
}

pub fn is_minecraft(recipe: &Recipe) -> bool {
    recipe.game == MINECRAFT_JAVA || recipe.game == MINECRAFT_BEDROCK
}

impl crate::Core {
    /// Makes a Java server start with this Java version from now on (Adoptium
    /// downloads it at the next start if needed). Clears the "needs Java" hint.
    pub fn set_java_version(&self, id: &str, major: u32) -> Result<()> {
        let config = self.inner.config(id)?;
        let recipe = self
            .inner
            .recipe(&config.recipe)
            .ok_or_else(|| Error::InvalidState("This server's recipe isn't installed.".into()))?;
        if recipe.runtime != RuntimeKind::Java {
            return Err(Error::InvalidState(format!(
                "{} doesn't run on Java.",
                recipe.name
            )));
        }
        if !(8..=25).contains(&major) {
            return Err(Error::InvalidState(format!(
                "Java {major} isn't available. Pick 8 to 25."
            )));
        }
        if self.inner.state(id)? == ServerState::Installing {
            return Err(Error::InvalidState(
                "Wait for the install to finish.".into(),
            ));
        }
        let before = self.inner.modify_config(id, |config| {
            let installed = config
                .installed
                .as_mut()
                .ok_or_else(|| Error::InvalidState("Install the server first.".into()))?;
            Ok(installed.java_major.replace(major))
        })?;
        self.inner.set_java_hint(id, None);
        if before != Some(major) {
            self.inner.log(
                id,
                activity::Event::new(Kind::Settings, format!("Set Java to {major}"))
                    .event("settings")
                    .detail(match before {
                        Some(old) => format!("Java: {old} → {major}"),
                        None => format!("Java: {major}"),
                    }),
            );
        }
        Ok(())
    }

    /// How much space the server's folder takes, and how much is free on its disk,
    /// in bytes.
    pub fn disk_usage(&self, id: &str) -> impl Future<Output = Result<(u64, u64)>> + 'static {
        let folder = self.inner.paths.server(id);
        self.spawn(async move {
            tokio::task::spawn_blocking(move || {
                let used = folder_size(&folder);
                let free = free_space(&folder).unwrap_or(u64::MAX);
                Ok((used, free))
            })
            .await
            .map_err(|e| Error::Other(format!("disk check failed: {e}")))?
        })
    }

    /// The server's `server-icon.png`, if it has one.
    pub fn server_icon(&self, id: &str) -> Option<PathBuf> {
        let path = self.inner.paths.server(id).join(ICON_FILE);
        path.is_file().then_some(path)
    }

    /// Makes `source` (PNG, JPEG or WebP, any size) the server's 64×64 icon.
    pub fn set_server_icon(
        &self,
        id: &str,
        source: &Path,
    ) -> impl Future<Output = Result<()>> + 'static {
        let inner = self.inner.clone();
        let id = id.to_string();
        let source = source.to_path_buf();
        self.spawn(async move {
            let folder = inner.paths.server(&id);
            let dest = folder.join(ICON_FILE);
            tokio::task::spawn_blocking(move || {
                let bytes = std::fs::read(&source).map_err(Error::io("read", &source))?;
                let png = icon_png(&bytes)?;
                crate::storage::files::write_inside(&folder, &dest, &png)
            })
            .await
            .map_err(|e| Error::Other(format!("icon task failed: {e}")))??;
            inner.log(
                &id,
                activity::Event::new(Kind::Settings, "Changed the server icon").event("icon"),
            );
            Ok(())
        })
    }

    pub fn remove_server_icon(&self, id: &str) -> Result<()> {
        let path = self.inner.paths.server(id).join(ICON_FILE);
        match std::fs::remove_file(&path) {
            Ok(()) => {
                self.inner.log(
                    id,
                    activity::Event::new(Kind::Settings, "Removed the server icon").event("icon"),
                );
                Ok(())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(Error::io("delete", &path)(e)),
        }
    }

    /// The server-list description, as saved: the recipe's `MOTD` value when it has
    /// one (it's written to server.properties at every start), else server.properties'.
    pub fn motd(&self, id: &str) -> Result<String> {
        let config = self.inner.config(id)?;
        if let Some(value) = config.values.get("MOTD") {
            return Ok(value.clone());
        }
        let path = self.inner.paths.server(id).join("server.properties");
        let text = std::fs::read_to_string(path).unwrap_or_default();
        Ok(text
            .lines()
            .find_map(|l| l.strip_prefix("motd="))
            .map(unescape_properties)
            .unwrap_or_default())
    }

    /// Saves the server-list description. `&` colour codes become `§`, and `\n`
    /// (typed as two characters) starts the second line. Applies at the next start.
    pub fn set_motd(&self, id: &str, motd: &str) -> Result<()> {
        let config = self.inner.config(id)?;
        let recipe = self.inner.recipe(&config.recipe);
        let motd = normalize_motd(motd)?;
        let old_motd = self.motd(id).ok().filter(|old| !old.is_empty());
        if let Some(recipe) = recipe
            .as_ref()
            .filter(|r| r.variables.iter().any(|v| v.key == "MOTD"))
        {
            self.inner.modify_config(id, |config| {
                config.values = motd_values(recipe, &config.values, &motd)?;
                Ok(())
            })?;
        }
        let properties = self.inner.paths.server(id).join("server.properties");
        if properties.is_file() || recipe.as_ref().is_some_and(is_minecraft_java) {
            let folder = self.inner.paths.server(id);
            crate::minecraft::properties::set(&folder, &properties, &[("motd", motd.clone())])?;
        }
        self.inner.log(
            id,
            activity::Event::new(Kind::Settings, "Changed the server list description")
                .event("settings")
                .detail(match old_motd {
                    Some(old) => format!("Description: {old} → {motd}"),
                    None => format!("Description: {motd}"),
                }),
        );
        Ok(())
    }

    /// Moves a stopped server to another version or type of the same game (Paper to
    /// Purpur, 1.21.11 to 26.3). A backup is made first; worlds and matching settings
    /// are kept, then the new server is installed.
    pub fn change_version(
        &self,
        id: &str,
        recipe_id: &str,
        version: &str,
    ) -> impl Future<Output = Result<()>> + 'static {
        let core = self.clone();
        let inner = self.inner.clone();
        let (id, recipe_id, version) = (id.to_string(), recipe_id.to_string(), version.to_string());
        let id2 = id.clone();
        let prepared = self.spawn(async move {
            let state = inner.state(&id)?;
            if state.can_kill() || state == ServerState::Installing {
                return Err(Error::InvalidState("Stop the server first.".into()));
            }
            inner.check_not_busy(&id)?;
            inner.check_no_leftover(&id)?;
            let config = inner.config(&id)?;
            let current = inner.recipe(&config.recipe).ok_or_else(|| {
                Error::InvalidState("This server's recipe isn't installed.".into())
            })?;
            let target = inner
                .recipe(&recipe_id)
                .filter(|r| r.supports_this_os())
                .ok_or_else(|| Error::InvalidState("That server type isn't available.".into()))?;
            // Checked before the backup, so a bad choice fails quickly.
            changed_config(&config, &current, &target, &version)?;
            crate::storage::backup::create(&inner, &id, false).await?;
            // The backup took a while; make sure nobody started it meanwhile.
            if inner.state(&id)?.can_kill() {
                return Err(Error::InvalidState("Stop the server first.".into()));
            }
            inner.modify_config(&id, |config| {
                *config = changed_config(config, &current, &target, &version)?;
                Ok(())
            })?;
            let what = if version.trim().is_empty() {
                target.name.clone()
            } else {
                format!("{} {}", target.name, version.trim())
            };
            inner.say(&id, format!("Changing to {what}…"));
            inner.log(
                &id,
                activity::Event::new(Kind::Install, format!("Changed to {what}"))
                    .event("version")
                    .subject(what.as_str()),
            );
            Ok(())
        });
        async move {
            prepared.await?;
            core.reinstall(&id2)
        }
    }

    /// Uploads the server's `logs/latest.log` to mclo.gs and returns the link.
    pub fn share_log(&self, id: &str) -> impl Future<Output = Result<String>> + 'static {
        let path = self.inner.paths.server(id).join("logs").join("latest.log");
        let http = self.inner.http.clone();
        self.spawn(async move {
            let content = tokio::task::spawn_blocking(move || read_log_tail(&path))
                .await
                .map_err(|e| Error::Other(format!("log task failed: {e}")))??;
            if content.trim().is_empty() {
                return Err(Error::InvalidState("The log is empty.".into()));
            }
            let text = http
                .post(MCLOGS_URL)
                .timeout(Duration::from_secs(60))
                .form(&[("content", content)])
                .send()
                .await?
                .text()
                .await?;
            parse_mclogs(&text)
        })
    }

    /// Asks outside services whether the server can be reached from the internet:
    /// api.ipify.org for this network's public address, then mcsrvstat.us to connect.
    /// Minecraft only, while it runs.
    pub fn connection_test(
        &self,
        id: &str,
    ) -> impl Future<Output = Result<Reachability>> + 'static {
        let inner = self.inner.clone();
        let id = id.to_string();
        self.spawn(async move {
            let config = inner.config(&id)?;
            let recipe = inner
                .recipe(&config.recipe)
                .filter(is_minecraft)
                .ok_or_else(|| {
                    Error::InvalidState("The connection test is for Minecraft servers.".into())
                })?;
            if inner.state(&id)? != ServerState::Running {
                return Err(Error::InvalidState(
                    "Start the server first, then test it.".into(),
                ));
            }
            let port = recipe
                .main_port(&config.values)
                .ok_or_else(|| Error::InvalidState("This server has no port to test.".into()))?;
            reachable_from_internet(&inner.http, recipe.game == MINECRAFT_BEDROCK, port).await
        })
    }

    /// The server's activity log, newest first.
    pub fn activity(&self, id: &str, limit: usize) -> Vec<activity::Entry> {
        activity::list(&self.inner.paths, id, limit)
    }

    /// Adds an entry to the server's activity log.
    pub fn log_activity(&self, id: &str, event: activity::Event) {
        self.inner.log(id, event);
    }

    /// The server's activity log, newest first: the first `limit` entries that pass
    /// `filter`.
    pub fn activity_where(
        &self,
        id: &str,
        filter: &activity::Filter,
        limit: usize,
    ) -> Vec<activity::Entry> {
        activity::query(&self.inner.paths, id, filter, limit)
    }
}

/// The config after moving to `target`/`version`, checked: same game, a version
/// when the type has versions, a backend the type supports, and valid values.
pub fn changed_config(
    config: &ServerConfig,
    current: &Recipe,
    target: &Recipe,
    version: &str,
) -> Result<ServerConfig> {
    if current.game != target.game {
        return Err(Error::InvalidState(format!(
            "{} is a {} server; this one is {}.",
            target.name, target.game, current.game
        )));
    }
    let version = version.trim();
    if target.provider.has_versions() && version.is_empty() {
        return Err(Error::InvalidState("Pick a version.".into()));
    }
    if !target.supports(config.backend) {
        return Err(Error::InvalidState(format!(
            "{} can't run {}.",
            target.name,
            config.backend.label().to_lowercase()
        )));
    }
    let kept: BTreeMap<String, String> = config
        .values
        .iter()
        .filter(|(k, _)| target.variables.iter().any(|v| &v.key == *k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let mut changed = config.clone();
    changed.values = target.check_values(&kept)?;
    if changed.recipe != target.id || changed.version != version {
        // A pinned loader (from a modpack) belongs to the old version.
        changed.loader_version = None;
    }
    changed.recipe = target.id.clone();
    changed.version = version.to_string();
    changed.installed = None;
    Ok(changed)
}

/// `values` with `MOTD` set, checked against the recipe.
pub fn motd_values(
    recipe: &Recipe,
    values: &BTreeMap<String, String>,
    motd: &str,
) -> Result<BTreeMap<String, String>> {
    let mut values = values.clone();
    values.insert("MOTD".into(), motd.to_string());
    recipe.check_values(&values)
}

/// One line, `&` colour and style codes turned into `§` (what Minecraft reads).
pub fn normalize_motd(motd: &str) -> Result<String> {
    if motd.contains(['\n', '\r']) {
        return Err(Error::InvalidState(
            "Type \\n for the second line instead of a line break.".into(),
        ));
    }
    let mut out = String::with_capacity(motd.len());
    let mut chars = motd.trim().chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&'
            && chars
                .peek()
                .is_some_and(|n| n.is_ascii_hexdigit() || "klmnorKLMNOR".contains(*n))
        {
            out.push('§');
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

/// `\uXXXX` escapes in a `.properties` value, as Java writes `§`. `\n` stays as typed.
fn unescape_properties(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(i) = rest.find("\\u") {
        out.push_str(&rest[..i]);
        let hex = rest.get(i + 2..i + 6);
        match hex
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .and_then(char::from_u32)
        {
            Some(c) => {
                out.push(c);
                rest = &rest[i + 6..];
            }
            None => {
                out.push_str("\\u");
                rest = &rest[i + 2..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Any PNG, JPEG or WebP, cropped to a centred square and scaled to a 64×64 PNG.
pub fn icon_png(bytes: &[u8]) -> Result<Vec<u8>> {
    let image = image::load_from_memory(bytes).map_err(|e| {
        Error::InvalidState(format!("That file isn't a PNG, JPEG or WebP image ({e})."))
    })?;
    let (w, h) = (image.width(), image.height());
    if w == 0 || h == 0 {
        return Err(Error::InvalidState("That image is empty.".into()));
    }
    let side = w.min(h);
    let square = image.crop_imm((w - side) / 2, (h - side) / 2, side, side);
    let icon = square.resize_exact(ICON_SIZE, ICON_SIZE, image::imageops::FilterType::Lanczos3);
    let mut out = std::io::Cursor::new(Vec::new());
    icon.to_rgba8()
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| Error::Other(format!("couldn't make the icon: {e}")))?;
    Ok(out.into_inner())
}

fn folder_size(folder: &Path) -> u64 {
    walkdir::WalkDir::new(folder)
        .follow_links(false)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

/// Free space on the disk holding `folder`: the disk with the longest mount point
/// that contains it.
pub(crate) fn free_space(folder: &Path) -> Option<u64> {
    let folder = folder
        .canonicalize()
        .unwrap_or_else(|_| folder.to_path_buf());
    // Windows canonicalizes to `\\?\C:\…`, but disks are mounted at `C:\`.
    #[cfg(windows)]
    let folder = folder
        .to_str()
        .and_then(|s| s.strip_prefix(r"\\?\"))
        .filter(|s| !s.starts_with("UNC"))
        .map(std::path::PathBuf::from)
        .unwrap_or(folder);
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .filter(|d| folder.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}

fn read_log_tail(path: &Path) -> Result<String> {
    let mut file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(Error::InvalidState(
                "There's no log yet (logs/latest.log). Start the server first.".into(),
            ));
        }
        Err(e) => return Err(Error::io("read", path)(e)),
    };
    let len = file.metadata().map_err(Error::io("read", path))?.len();
    let cut = len > LOG_LIMIT;
    if cut {
        file.seek(SeekFrom::Start(len - LOG_LIMIT))
            .map_err(Error::io("read", path))?;
    }
    let mut bytes = Vec::with_capacity(len.min(LOG_LIMIT) as usize);
    file.take(LOG_LIMIT)
        .read_to_end(&mut bytes)
        .map_err(Error::io("read", path))?;
    Ok(log_tail(&bytes, cut))
}

/// The end of a log that fits mclo.gs: at most 25,000 lines, starting at a whole line.
fn log_tail(bytes: &[u8], cut: bool) -> String {
    let text = String::from_utf8_lossy(bytes);
    let text = if cut {
        text.split_once('\n').map_or("", |(_, rest)| rest)
    } else {
        &text
    };
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(LOG_LINES);
    lines[start..].join("\n")
}

#[derive(Deserialize)]
struct McLogsReply {
    #[serde(default)]
    success: bool,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

fn parse_mclogs(text: &str) -> Result<String> {
    let reply: McLogsReply = serde_json::from_str(text)
        .map_err(|_| Error::Other("mclo.gs sent an answer Raptr couldn't read.".into()))?;
    match (reply.success, reply.url) {
        (true, Some(url)) if url.starts_with("https://") => Ok(url),
        _ => Err(Error::Other(format!(
            "mclo.gs didn't take the log: {}",
            reply.error.unwrap_or_else(|| "no reason given".into())
        ))),
    }
}

/// This network's address on the internet, from api.ipify.org.
pub(crate) async fn public_ip(http: &reqwest::Client) -> Result<IpAddr> {
    let ip = http
        .get(IPIFY_URL)
        .timeout(Duration::from_secs(20))
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    parse_ip(&ip)
}

/// Whether a Minecraft server on `port` here can be reached from the internet:
/// api.ipify.org for this network's public address, then mcsrvstat.us to connect.
pub(crate) async fn reachable_from_internet(
    http: &reqwest::Client,
    bedrock: bool,
    port: u16,
) -> Result<Reachability> {
    let address = match public_ip(http).await? {
        IpAddr::V4(v4) => format!("{v4}:{port}"),
        IpAddr::V6(v6) => format!("[{v6}]:{port}"),
    };
    let url = if bedrock {
        format!("https://api.mcsrvstat.us/bedrock/3/{address}")
    } else {
        format!("https://api.mcsrvstat.us/3/{address}")
    };
    let text = http
        .get(url)
        .timeout(Duration::from_secs(30))
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    parse_mcsrvstat(&text, &address)
}

fn parse_ip(text: &str) -> Result<IpAddr> {
    text.trim()
        .parse()
        .map_err(|_| Error::Other("api.ipify.org didn't say your internet address.".into()))
}

#[derive(Deserialize)]
struct McSrvStat {
    #[serde(default)]
    online: bool,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    players: Option<McSrvPlayers>,
}

#[derive(Deserialize)]
struct McSrvPlayers {
    #[serde(default)]
    online: u32,
    #[serde(default)]
    max: u32,
}

fn parse_mcsrvstat(text: &str, address: &str) -> Result<Reachability> {
    let status: McSrvStat = serde_json::from_str(text)
        .map_err(|_| Error::Other("mcsrvstat.us sent an answer Raptr couldn't read.".into()))?;
    let detail = if status.online {
        let mut detail =
            format!("mcsrvstat.us connected to {address}. Players on the internet can join.");
        if let Some(players) = status.players {
            detail.push_str(&format!(
                " It saw {} / {} players",
                players.online, players.max
            ));
            match status.version.filter(|v| !v.is_empty()) {
                Some(version) => detail.push_str(&format!(" on {version}.")),
                None => detail.push('.'),
            }
        }
        detail
    } else {
        format!(
            "mcsrvstat.us couldn't connect to {address}. Players outside your network can't join yet."
        )
    };
    Ok(Reachability {
        reachable: status.online,
        address: address.to_string(),
        detail,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BackendKind, Installed};

    /// A built-in server type, by id (`minecraft-paper`).
    fn recipe(id: &str) -> Recipe {
        crate::catalog::recipe::built_in()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap()
    }

    fn config(recipe: &Recipe) -> ServerConfig {
        let mut values = recipe.default_values();
        values.insert("MEMORY".into(), "4096".into());
        values.insert("MOTD".into(), "§aHello".into());
        values.insert("OLD_ONLY".into(), "x".into());
        ServerConfig {
            extra: Default::default(),
            id: "smp".into(),
            name: "SMP".into(),
            recipe: recipe.id.clone(),
            version: "1.21.11".into(),
            values,
            eula_accepted: true,
            installed: Some(Installed {
                build: Some("build 130".into()),
                java_major: Some(21),
                ..Default::default()
            }),
            auto_restart: false,
            upnp: false,
            backend: BackendKind::Native,
            autostart: false,
            restart_at: None,
            group: None,
            schedules: Vec::new(),
            modpack: None,
            loader_version: Some("0.16.0".into()),
            backups: Default::default(),
            stop_when_empty_minutes: None,
            domain: None,
            install_pending: None,
            blueprint: None,
            java: None,
            ask_before_start: false,
            protected: false,
        }
    }

    #[test]
    fn version_change_keeps_matching_values() {
        let paper = recipe("minecraft-paper");
        let purpur = recipe("minecraft-purpur");
        let before = config(&paper);
        let after = changed_config(&before, &paper, &purpur, " 26.3 ").unwrap();
        assert_eq!(after.recipe, purpur.id);
        assert_eq!(after.version, "26.3");
        assert_eq!(after.installed, None);
        assert_eq!(after.loader_version, None);
        assert_eq!(after.values["MEMORY"], "4096");
        assert_eq!(after.values["MOTD"], "§aHello");
        assert!(!after.values.contains_key("OLD_ONLY"));
        // Every variable of the new recipe has a value.
        for v in &purpur.variables {
            assert!(after.values.contains_key(&v.key), "{}", v.key);
        }
    }

    #[test]
    fn version_change_checks_game_version_and_values() {
        let paper = recipe("minecraft-paper");
        let bedrock = recipe("minecraft-bedrock");
        let before = config(&paper);
        let err = changed_config(&before, &paper, &bedrock, "1.21.120").unwrap_err();
        assert!(err.to_string().contains("Bedrock"), "{err}");
        assert!(changed_config(&before, &paper, &paper, "  ").is_err());

        let mut bad = before.clone();
        bad.values.insert("MEMORY".into(), "12".into());
        assert!(changed_config(&bad, &paper, &paper, "26.3").is_err());
    }

    #[test]
    fn icons_become_64_pixel_pngs() {
        let wide = image::RgbImage::from_fn(300, 120, |x, _| image::Rgb([x as u8, 40, 200]));
        let mut source = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(wide)
            .write_to(&mut source, image::ImageFormat::Jpeg)
            .unwrap();
        let png = icon_png(source.get_ref()).unwrap();
        assert_eq!(image::guess_format(&png).unwrap(), image::ImageFormat::Png);
        let icon = image::load_from_memory(&png).unwrap();
        assert_eq!((icon.width(), icon.height()), (64, 64));
        assert!(icon_png(b"not an image").is_err());
    }

    #[test]
    fn motd_codes_and_values() {
        assert_eq!(
            normalize_motd(" &aGreen &lbold & co\\n&7line two ").unwrap(),
            "§aGreen §lbold & co\\n§7line two"
        );
        assert!(normalize_motd("two\nlines").is_err());
        let paper = recipe("minecraft-paper");
        let values = motd_values(&paper, &paper.default_values(), "§cRed").unwrap();
        assert_eq!(values["MOTD"], "§cRed");
        assert_eq!(unescape_properties("\\u00A7aHi\\n"), "§aHi\\n");
    }

    #[test]
    fn core_saves_motd_and_java() {
        let dir = tempfile::tempdir().unwrap();
        let paths = crate::storage::paths::Paths::at(dir.path().to_path_buf());
        let paper = recipe("minecraft-paper");
        crate::storage::store::save(&paths, &config(&paper)).unwrap();
        let core = crate::Core::new(paths.clone()).unwrap();

        core.set_motd("smp", "&6Gold\\n&fsecond").unwrap();
        assert_eq!(core.motd("smp").unwrap(), "§6Gold\\n§fsecond");
        let saved = crate::storage::store::load(&paths, "smp").unwrap();
        assert_eq!(saved.values["MOTD"], "§6Gold\\n§fsecond");
        let props = std::fs::read_to_string(paths.server("smp").join("server.properties")).unwrap();
        assert!(
            props.contains("motd=\\u00A76Gold\\n\\u00A7fsecond"),
            "{props}"
        );

        core.set_java_version("smp", 17).unwrap();
        let saved = crate::storage::store::load(&paths, "smp").unwrap();
        assert_eq!(saved.installed.unwrap().java_major, Some(17));
        assert!(core.set_java_version("smp", 7).is_err());

        let log = core.activity("smp", 10);
        assert_eq!(log[0].text, "Set Java to 17");
        assert_eq!(log[1].text, "Changed the server list description");
    }

    #[test]
    fn log_tail_fits_mclogs() {
        assert_eq!(
            log_tail(b"partial line\nwhole\nlines\n", true),
            "whole\nlines"
        );
        assert_eq!(log_tail(b"a\nb", false), "a\nb");
        let many = "x\n".repeat(LOG_LINES + 10);
        assert_eq!(log_tail(many.as_bytes(), false).lines().count(), LOG_LINES);
    }

    #[test]
    fn parses_service_answers() {
        assert_eq!(
            parse_mclogs(r#"{"success":true,"id":"Ab3","url":"https://mclo.gs/Ab3","raw":"https://api.mclo.gs/1/raw/Ab3"}"#).unwrap(),
            "https://mclo.gs/Ab3"
        );
        let err = parse_mclogs(
            r#"{"success":false,"error":"Required POST argument 'content' is empty."}"#,
        )
        .unwrap_err();
        assert!(err.to_string().contains("content"));
        assert!(parse_mclogs("<html>").is_err());

        assert_eq!(
            parse_ip("203.0.113.9\n").unwrap().to_string(),
            "203.0.113.9"
        );
        assert!(parse_ip("<html>").is_err());

        let online = parse_mcsrvstat(
            r#"{"online":true,"ip":"203.0.113.9","port":25565,"version":"Paper 1.21.11","players":{"online":3,"max":20}}"#,
            "203.0.113.9:25565",
        )
        .unwrap();
        assert!(online.reachable);
        assert!(online.detail.contains("3 / 20"), "{}", online.detail);
        let offline = parse_mcsrvstat(
            r#"{"online":false,"ip":"203.0.113.9","port":25565,"debug":{"ping":false,"error":{"ping":"Failed to connect"}}}"#,
            "203.0.113.9:25565",
        )
        .unwrap();
        assert!(!offline.reachable);
        assert_eq!(offline.address, "203.0.113.9:25565");
    }

    #[test]
    fn disk_usage_counts_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
        std::fs::write(dir.path().join("a/b/f"), vec![0u8; 1000]).unwrap();
        std::fs::write(dir.path().join("g"), vec![0u8; 24]).unwrap();
        assert_eq!(folder_size(dir.path()), 1024);
        assert!(free_space(dir.path()).is_some_and(|f| f > 0));
    }
}

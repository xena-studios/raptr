//! App-wide settings, in `<data>/settings.toml`.

use serde::{Deserialize, Serialize};

use crate::storage::paths::Paths;
use crate::{Error, Result};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

/// Raptr's three looks: the standard one, high contrast (stronger text and borders),
/// and calm (true greys, quieter colours).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeStyle {
    #[default]
    Standard,
    HighContrast,
    Calm,
}

/// Which releases the update check offers: stable ones, or betas too.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Beta,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppSettings {
    #[serde(default)]
    pub theme: ThemeChoice,
    #[serde(default)]
    pub theme_style: ThemeStyle,
    /// Look for a new version on start and every 12 hours (one request to GitHub).
    #[serde(default = "yes")]
    pub check_for_updates: bool,
    #[serde(default)]
    pub update_channel: UpdateChannel,
    /// Open Raptr when the user logs in.
    #[serde(default)]
    pub open_at_login: bool,
    /// Sidebar groups that are folded shut.
    #[serde(default)]
    pub collapsed_groups: Vec<String>,
    /// Closing the window leaves Raptr (and its servers) running in the menu
    /// bar / notification area.
    #[serde(default = "yes")]
    pub keep_running_in_menu_bar: bool,
    /// System notifications for crashes, failed installs, and servers becoming ready.
    #[serde(default = "yes")]
    pub notifications: bool,
    /// The app's base text size in points; everything scales with it.
    #[serde(default = "default_text_size")]
    pub text_size: u32,
    /// A Discord/Slack webhook for alerts (crashes always; starts and stops if on).
    #[serde(default)]
    pub webhook_url: Option<String>,
    #[serde(default)]
    pub webhook_power_events: bool,
    /// Tell the webhook when a database host stops by itself.
    #[serde(default = "yes")]
    pub webhook_db_down: bool,
    /// … when the disk a database host's data is on is nearly full.
    #[serde(default = "yes")]
    pub webhook_db_disk: bool,
    /// … when a database host's connections stay near the most it takes.
    #[serde(default = "yes")]
    pub webhook_db_connections: bool,
    /// … when a database host's scheduled backup fails.
    #[serde(default = "yes")]
    pub webhook_db_backups: bool,
    /// The editor "Open in" uses (an id from `integrations::tools`); `None` picks one.
    #[serde(default)]
    pub preferred_editor: Option<String>,
    /// The terminal "Terminal here" uses; `None` picks one.
    #[serde(default)]
    pub preferred_terminal: Option<String>,
    /// The AI assistant "Ask AI" opens (`claude`, `codex`, `gemini`); `None` picks the
    /// first one installed.
    #[serde(default)]
    pub preferred_assistant: Option<String>,
    /// The MCP tool groups AI tools get besides `core` (`databases`, `all`…, from
    /// `protocol::ToolGroup`): set up AI tools run `raptr mcp --tools core,…`.
    #[serde(default)]
    pub mcp_tools: Vec<String>,
    /// Servers that can run either way run in a container unless the person picks.
    #[serde(default)]
    pub prefer_containers: bool,
    /// The container engine to use when several are installed (`orbstack`, `podman`,
    /// … from `runtime::docker::engine`); `None` uses the first that answers.
    #[serde(default)]
    pub container_engine: Option<String>,
    /// Stop the computer from going to sleep by itself while a server runs.
    #[serde(default = "yes")]
    pub keep_awake: bool,
    /// Ask a few public services for this network's internet address, to show it (and put
    /// it in certificates) for databases open to the internet. Nothing about the person
    /// is sent.
    #[serde(default = "yes")]
    pub look_up_internet_address: bool,
    /// Keep this machine connected to Raptr Cloud while it's linked (`<data>/link.toml`).
    #[serde(default = "yes")]
    pub cloud_link: bool,
    /// Accept Raptr Cloud sessions without end-to-end encryption. Off; and honoured only
    /// when the Cloud is on this computer (debugging a self-hosted Cloud under `wrangler
    /// dev`), since through any other relay a plain session is replayable owner access.
    #[serde(default)]
    pub cloud_allow_unencrypted: bool,
    /// What a newer Raptr saved that this one doesn't know, kept as it is.
    #[serde(flatten)]
    pub extra: toml::Table,
}

pub const DEFAULT_TEXT_SIZE: u32 = 16;
pub const MIN_TEXT_SIZE: u32 = 12;
pub const MAX_TEXT_SIZE: u32 = 24;

fn default_text_size() -> u32 {
    DEFAULT_TEXT_SIZE
}

fn yes() -> bool {
    true
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            theme_style: ThemeStyle::Standard,
            check_for_updates: true,
            update_channel: UpdateChannel::Stable,
            open_at_login: false,
            collapsed_groups: Vec::new(),
            keep_running_in_menu_bar: true,
            notifications: true,
            text_size: DEFAULT_TEXT_SIZE,
            webhook_url: None,
            webhook_power_events: false,
            webhook_db_down: true,
            webhook_db_disk: true,
            webhook_db_connections: true,
            webhook_db_backups: true,
            preferred_editor: None,
            preferred_terminal: None,
            preferred_assistant: None,
            mcp_tools: Vec::new(),
            prefer_containers: false,
            container_engine: None,
            keep_awake: true,
            look_up_internet_address: true,
            cloud_link: true,
            cloud_allow_unencrypted: false,
            extra: toml::Table::new(),
        }
    }
}

fn path(paths: &Paths) -> std::path::PathBuf {
    paths.root().join("settings.toml")
}

pub fn load(paths: &Paths) -> AppSettings {
    let path = path(paths);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return AppSettings::default();
    };
    match toml::from_str(&text) {
        Ok(settings) => settings,
        Err(e) => {
            // Don't silently lose the person's settings: keep what was there.
            let backup = path.with_extension("toml.bak");
            tracing::warn!(
                "settings.toml couldn't be read ({e}); keeping it as {} and using defaults",
                backup.display()
            );
            let _ = std::fs::rename(&path, &backup);
            AppSettings::default()
        }
    }
}

pub fn save(paths: &Paths, settings: &AppSettings) -> Result<()> {
    let path = path(paths);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(Error::io("create folder", parent))?;
    }
    let text = toml::to_string_pretty(settings).map_err(|e| Error::Other(e.to_string()))?;
    // It can hold a webhook address, which is a secret.
    crate::storage::store::write_atomic_private(&path, text.as_bytes())
}

/// Registers (or removes) Raptr as a login item for this user. It starts the desktop app
/// in the background (the menu bar), or `raptr serve` when there's no desktop app.
pub fn set_open_at_login(on: bool) -> Result<()> {
    let launcher = login_launcher()?;
    let result = if on {
        launcher.enable()
    } else {
        launcher.disable()
    };
    match result {
        Ok(()) => Ok(()),
        // Turning off something that isn't on is fine.
        Err(_) if !on => Ok(()),
        Err(e) => Err(Error::Other(format!(
            "couldn't change opening at login: {e}"
        ))),
    }
}

/// Whether Raptr is registered to open at login (whatever the setting says).
pub fn open_at_login_registered() -> bool {
    login_launcher()
        .and_then(|l| l.is_enabled().map_err(|e| Error::Other(e.to_string())))
        .unwrap_or(false)
}

fn login_launcher() -> Result<auto_launch::AutoLaunch> {
    let (program, args) = login_command()?;
    let program = program.to_string_lossy().into_owned();
    // Linux's `Exec=` line and Windows' Run key are command lines: quote spaces
    // ("C:\Program Files\…"). macOS takes the path as a single argument.
    #[cfg(not(target_os = "macos"))]
    let program = if program.contains(' ') {
        format!("\"{program}\"")
    } else {
        program
    };
    auto_launch::AutoLaunchBuilder::new()
        .set_app_name("Raptr")
        .set_app_path(&program)
        .set_args(&args)
        // A launch agent runs a program, not a .app folder; naming the bundle shows the
        // item as Raptr's in System Settings → Login Items, and Aqua keeps it out of SSH.
        .set_macos_launch_mode(auto_launch::MacOSLaunchMode::LaunchAgent)
        .set_bundle_identifiers(&["dev.raptr.desktop"])
        .set_agent_extra_config("<key>LimitLoadToSessionType</key>\n  <string>Aqua</string>")
        .build()
        .map_err(|e| Error::Other(format!("couldn't set up opening at login: {e}")))
}

/// What runs at login: the desktop app (this process, or an installed one) with
/// `--background`, or else `raptr serve`.
fn login_command() -> Result<(std::path::PathBuf, Vec<&'static str>)> {
    let exe = std::env::current_exe().map_err(|e| Error::Other(e.to_string()))?;
    let desktop_name = format!("raptr-desktop{}", std::env::consts::EXE_SUFFIX);
    let desktop = if exe.file_name().is_some_and(|n| n == desktop_name.as_str()) {
        Some(exe.clone())
    } else {
        crate::integrations::tools::desktop_app()
    };
    let Some(desktop) = desktop else {
        return Ok((exe, vec!["serve"]));
    };
    // An AppImage runs from a temporary mount that changes every launch; register the
    // AppImage file itself.
    #[cfg(target_os = "linux")]
    let desktop = std::env::var_os("APPIMAGE")
        .map(std::path::PathBuf::from)
        .unwrap_or(desktop);
    Ok((desktop, vec!["--background"]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_from_a_newer_raptr_are_kept_when_saving() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        std::fs::write(path(&paths), "theme = \"dark\"\nsomething_new = 3\n").unwrap();
        let mut settings = load(&paths);
        settings.text_size = 18;
        save(&paths, &settings).unwrap();
        let text = std::fs::read_to_string(path(&paths)).unwrap();
        assert!(text.contains("something_new = 3"), "{text}");
        assert!(text.contains("text_size = 18"), "{text}");
    }

    #[test]
    fn a_broken_settings_file_is_kept_as_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        std::fs::write(path(&paths), "text_size = [oops").unwrap();
        assert_eq!(load(&paths), AppSettings::default());
        let kept = std::fs::read_to_string(dir.path().join("settings.toml.bak")).unwrap();
        assert_eq!(kept, "text_size = [oops");
        let changed = AppSettings {
            text_size: 20,
            ..Default::default()
        };
        save(&paths, &changed).unwrap();
        assert_eq!(load(&paths), changed);
    }

    #[test]
    fn the_internet_address_is_looked_up_unless_turned_off() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        std::fs::write(path(&paths), "text_size = 16\n").unwrap();
        assert!(load(&paths).look_up_internet_address);
        let off = AppSettings {
            look_up_internet_address: false,
            ..Default::default()
        };
        save(&paths, &off).unwrap();
        assert!(!load(&paths).look_up_internet_address);
    }

    #[test]
    fn keep_awake_is_on_unless_turned_off() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::at(dir.path().to_path_buf());
        // Files from before the setting existed keep the computer awake.
        std::fs::write(path(&paths), "text_size = 16\n").unwrap();
        assert!(load(&paths).keep_awake);
        let off = AppSettings {
            keep_awake: false,
            ..Default::default()
        };
        save(&paths, &off).unwrap();
        assert!(!load(&paths).keep_awake);
    }
}

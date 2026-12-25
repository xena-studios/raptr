//! Removing Raptr from this computer. `raptr uninstall` (which `install.sh --uninstall`
//! runs), Settings → About → "Remove Raptr from this computer…" in the app, and the
//! Windows uninstaller (`raptr uninstall --installer`) share this list of what Raptr
//! leaves on a computer and how each goes:
//!
//! - the service install.sh sets up: the launchd agent `dev.raptr.serve` (and its log),
//!   or the systemd user unit `raptr.service`;
//! - opening at login: a launch agent, the Windows Run key or an XDG autostart file;
//! - Raptr's entry in AI tools' MCP settings ([`ai_tools::entry_files`]);
//! - the `raptr` command install.sh put in place, the `~/.local/bin/raptr` link an
//!   AppImage made, and the copy of `raptr` for AI tools in `<data>/bin`;
//! - the Raptr Cloud link (this machine) and sign-in (this computer as a device);
//! - the app's web view data and caches (Tauri's, named after the bundle id);
//! - only when asked (`delete_data`): the data folder, the folder servers were moved to
//!   (just Raptr's parts of it), the database hosts' containers, volumes and networks and
//!   the servers' containers (by label, for this data folder only), and Raptr's own
//!   images.
//!
//! The data folder can't go while the app that owns it runs: the app removes it (and
//! its web view data) once it has quit, through [`finish_pending`].

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use crate::integrations::ai_tools::{self, EntryFile, Removal, ToolDirs};
use crate::integrations::{github, link};
use crate::protocol::{
    UninstallItem, UninstallKind, UninstallPlan, UninstallReport, UninstallStep,
};
use crate::storage::paths::Paths;

/// install.sh's launchd agent.
pub const SERVICE_LABEL: &str = "dev.raptr.serve";
/// install.sh's systemd user unit.
pub const SERVICE_UNIT: &str = "raptr.service";
/// The app's bundle id: Tauri names its web view data after it.
const BUNDLE_ID: &str = "dev.raptr.desktop";
/// The login item's name (`storage::settings::set_open_at_login`).
const LOGIN_NAME: &str = "Raptr";
/// Raptr's own images (yolks, installers, SteamCMD): nobody else's containers use them.
const IMAGE_PREFIX: &str = "ghcr.io/xena-studios/raptr-";

/// Where Raptr's things are on this computer.
#[derive(Debug, Clone)]
pub struct Places {
    pub home: PathBuf,
    /// `$XDG_CONFIG_HOME` or `~/.config`: systemd user units (Linux).
    pub config_home: PathBuf,
    /// The app's web view data and caches, wherever they'd be.
    pub app_data: Vec<PathBuf>,
    pub tools: ToolDirs,
    /// The `raptr` command to delete (install.sh's, not one inside the app).
    pub command: Option<PathBuf>,
    /// Run `launchctl`, `systemctl`, `claude`, the container engine and the registry.
    /// Off in tests, which only see files.
    pub system: bool,
}

impl Places {
    /// This user's.
    pub fn system() -> Self {
        let tools = ToolDirs::system();
        let home = tools.home.clone();
        let config_home = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));
        let app_data = match directories::BaseDirs::new() {
            Some(b) => app_data(
                &home,
                b.data_dir(),
                b.data_local_dir(),
                b.cache_dir(),
                b.config_dir(),
            ),
            None => Vec::new(),
        };
        Places {
            home,
            config_home,
            app_data,
            tools,
            command: None,
            system: true,
        }
    }

    /// With the `raptr` command install.sh put in `~/.local/bin` (for the app, which
    /// isn't that command; an AppImage's link there is handled on its own).
    pub fn with_installed_command(mut self) -> Self {
        let command = self
            .home
            .join(".local/bin")
            .join(format!("raptr{}", std::env::consts::EXE_SUFFIX));
        if command.symlink_metadata().is_ok_and(|m| m.is_file()) {
            self.command = Some(command);
        }
        self
    }

    /// Everything under `home`, laid out as on this OS, and no programs run (tests).
    pub fn under(home: &Path) -> Self {
        let (data, local, cache, config) = if cfg!(target_os = "macos") {
            let support = home.join("Library/Application Support");
            (
                support.clone(),
                support,
                home.join("Library/Caches"),
                home.join("Library/Application Support"),
            )
        } else if cfg!(windows) {
            (
                home.join("AppData/Roaming"),
                home.join("AppData/Local"),
                home.join("AppData/Local"),
                home.join("AppData/Roaming"),
            )
        } else {
            (
                home.join(".local/share"),
                home.join(".local/share"),
                home.join(".cache"),
                home.join(".config"),
            )
        };
        Places {
            home: home.to_path_buf(),
            config_home: home.join(".config"),
            app_data: app_data(home, &data, &local, &cache, &config),
            tools: ToolDirs::under(home),
            command: None,
            system: false,
        }
    }

    /// install.sh's launchd agent or systemd unit.
    fn service_file(&self) -> Option<PathBuf> {
        if cfg!(target_os = "macos") {
            Some(
                self.home
                    .join("Library/LaunchAgents")
                    .join(format!("{SERVICE_LABEL}.plist")),
            )
        } else if cfg!(windows) {
            None
        } else {
            Some(self.config_home.join("systemd/user").join(SERVICE_UNIT))
        }
    }

    /// The service's log (macOS; systemd keeps it in the journal).
    fn service_log(&self) -> Option<PathBuf> {
        cfg!(target_os = "macos").then(|| self.home.join("Library/Logs/raptr.log"))
    }

    /// The login item's file (macOS, Linux); Windows has a registry value instead.
    fn login_file(&self) -> Option<PathBuf> {
        if cfg!(target_os = "macos") {
            Some(
                self.home
                    .join("Library/LaunchAgents")
                    .join(format!("{LOGIN_NAME}.plist")),
            )
        } else if cfg!(windows) {
            None
        } else {
            // auto-launch writes it to ~/.config/autostart, whatever XDG_CONFIG_HOME says.
            Some(
                self.home
                    .join(".config/autostart")
                    .join(format!("{LOGIN_NAME}.desktop")),
            )
        }
    }
}

/// Where Tauri (WebKit, WebKitGTK, WebView2) keeps the app's own data and caches.
fn app_data(home: &Path, data: &Path, local: &Path, cache: &Path, config: &Path) -> Vec<PathBuf> {
    let mut list = vec![
        data.join(BUNDLE_ID),
        local.join(BUNDLE_ID),
        cache.join(BUNDLE_ID),
        config.join(BUNDLE_ID),
    ];
    if cfg!(target_os = "macos") {
        let library = home.join("Library");
        list.extend([
            library.join("WebKit").join(BUNDLE_ID),
            library.join("HTTPStorages").join(BUNDLE_ID),
            library
                .join("Saved Application State")
                .join(format!("{BUNDLE_ID}.savedState")),
            library
                .join("Preferences")
                .join(format!("{BUNDLE_ID}.plist")),
            library.join("Logs").join(BUNDLE_ID),
        ]);
    }
    let mut seen = HashSet::new();
    list.retain(|p| seen.insert(p.clone()));
    list
}

/// How to delete the app itself, here.
pub fn app_removal() -> String {
    if cfg!(target_os = "macos") {
        "Drag Raptr from Applications to the Trash.".into()
    } else if cfg!(windows) {
        "Open Settings → Apps → Installed apps (or Apps & features), find Raptr and choose \
         Uninstall."
            .into()
    } else {
        "Installed from the .deb: sudo apt remove raptr. An AppImage: delete the \
         .AppImage file."
            .into()
    }
}

fn item(kind: UninstallKind, what: impl Into<String>, path: Option<&Path>) -> UninstallItem {
    UninstallItem {
        kind,
        what: what.into(),
        path: path.map(|p| p.display().to_string()),
        bytes: None,
    }
}

fn present(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// What removing Raptr would take away, from files alone (see [`add_containers`]).
pub fn plan(paths: &Paths, places: &Places) -> UninstallPlan {
    let mut remove = Vec::new();
    if let Ok(Some(linked)) = link::file::load(paths) {
        remove.push(item(
            UninstallKind::Cloud,
            format!("This machine's link to Raptr Cloud ({})", linked.cloud_url),
            None,
        ));
    }
    if device_token(paths).is_some() {
        remove.push(item(
            UninstallKind::Device,
            "This computer's sign-in to Raptr Cloud",
            None,
        ));
    }
    if present(&github::file(paths)) {
        remove.push(item(
            UninstallKind::Device,
            "This machine's GitHub sign-in",
            None,
        ));
    }
    if let Some(file) = places.service_file().filter(|f| present(f)) {
        remove.push(item(
            UninstallKind::Service,
            "The raptr service (starts raptr serve with the computer)",
            Some(&file),
        ));
    }
    if let Some(file) = places.login_file().filter(|f| present(f)) {
        remove.push(item(
            UninstallKind::LoginItem,
            "Opening at login",
            Some(&file),
        ));
    } else if cfg!(windows) && places.system && crate::storage::settings::open_at_login_registered()
    {
        remove.push(item(UninstallKind::LoginItem, "Opening at login", None));
    }
    for file in ai_entries(places) {
        remove.push(item(
            UninstallKind::AiTool,
            format!("Raptr in {}", file.tool),
            Some(&file.path),
        ));
    }
    for (what, path) in commands(paths, places) {
        remove.push(item(UninstallKind::Command, what, Some(&path)));
    }
    for path in places.app_data.iter().filter(|p| present(p)) {
        remove.push(item(
            UninstallKind::AppData,
            "The app's window data and caches",
            Some(path),
        ));
    }

    let mut data = Vec::new();
    let mut data_bytes = 0;
    if paths.root().is_dir() {
        let bytes = crate::storage::files::size_of(paths.root());
        data_bytes += bytes;
        data.push(UninstallItem {
            bytes: Some(bytes),
            ..item(
                UninstallKind::DataFolder,
                if paths.custom_storage().is_some() {
                    "The data folder: settings, keys and logs"
                } else {
                    "The data folder: servers, backups, settings, keys and logs"
                },
                Some(paths.root()),
            )
        });
    }
    if let Some(storage) = paths.custom_storage().filter(|s| s.is_dir()) {
        let bytes = storage_bytes(&storage);
        data_bytes += bytes;
        data.push(UninstallItem {
            bytes: Some(bytes),
            ..item(
                UninstallKind::ServersFolder,
                "Servers, their backups and the trash",
                Some(&storage),
            )
        });
    }
    UninstallPlan {
        remove,
        data,
        data_bytes,
        app: app_removal(),
    }
}

/// What servers, backups and the trash take in the folder servers were moved to.
fn storage_bytes(storage: &Path) -> u64 {
    ["servers", "backups", "trash"]
        .iter()
        .map(|p| crate::storage::files::size_of(&storage.join(p)))
        .sum()
}

/// Raptr's containers, volumes and networks for this data folder, and its images, when a
/// container engine answers (it's never started for this).
pub async fn add_containers(paths: &Paths, plan: &mut UninstallPlan) {
    let Some(docker) = engine().await else {
        return;
    };
    let found = Containers::find(&docker, paths, true).await;
    if found.is_empty() {
        return;
    }
    plan.data
        .push(item(UninstallKind::Containers, found.describe(), None));
}

/// Choices for [`run`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Also delete the data, the servers folder and the containers.
    pub delete_data: bool,
    /// Delete the data folder and the app's data now. Off for the app, which still has
    /// them open: it calls [`finish_pending`] once it has quit.
    pub now: bool,
    /// Only what points at the app's files: opening at login and the AI tools' entries
    /// (the Windows uninstaller, which keeps everything else).
    pub installer: bool,
}

/// What [`finish_pending`] removes once the app has quit.
#[derive(Debug, Clone)]
struct Pending {
    data: Option<PathBuf>,
    app_data: Vec<PathBuf>,
}

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

struct Steps(Vec<UninstallStep>);

impl Steps {
    fn push(&mut self, what: impl Into<String>, result: Result<(), String>) {
        let what = what.into();
        match &result {
            Ok(()) => tracing::info!("uninstall: {what}"),
            Err(e) => tracing::warn!("uninstall: {what}: {e}"),
        }
        self.0.push(UninstallStep {
            what,
            ok: result.is_ok(),
            error: result.err(),
        });
    }
}

/// Removes Raptr from this computer. Servers must be stopped already (the engine that
/// ran them, too, unless it's the one calling); `link` is that engine's Cloud link, so
/// Cloud hears of the unlinking.
pub async fn run(
    paths: &Paths,
    places: &Places,
    options: Options,
    link: Option<&link::Link>,
) -> UninstallReport {
    let mut steps = Steps(Vec::new());
    let mut notes = Vec::new();

    if !options.installer {
        unlink(paths, link, &mut steps, &mut notes).await;
        sign_out(paths, options.delete_data, &mut steps, &mut notes).await;
        match github::disconnect(paths) {
            Ok(false) => {}
            done => steps.push(
                "Forgot the GitHub sign-in",
                done.map(|_| ()).map_err(|e| e.to_string()),
            ),
        }
        remove_service(places, &mut steps, &mut notes);
    }
    remove_login_item(places, &mut steps);
    for file in ai_entries(places) {
        let result = remove_ai_entry(places, &file);
        if let Err(e) = &result {
            notes.push(e.clone());
        }
        steps.push(format!("Removed Raptr from {}", file.tool), result);
    }
    if options.installer {
        return UninstallReport {
            steps: steps.0,
            app: app_removal(),
            ..Default::default()
        };
    }
    for (what, path) in commands(paths, places) {
        steps.push(
            format!("Removed {}", lower_first(&what)),
            remove_path(&path),
        );
    }

    let mut kept = Vec::new();
    let mut options = options;
    if options.delete_data && options.now && in_use(paths) {
        steps.push(
            "Deleted the data",
            Err(
                "Raptr is still running here (the app, or raptr serve), so nothing of the \
                 data was deleted"
                    .into(),
            ),
        );
        options.delete_data = false;
    }
    if options.delete_data {
        if places.system {
            remove_containers(paths, true, &mut steps, &mut notes).await;
        }
        if let Some(storage) = paths.custom_storage() {
            crate::storage::location::remove_parts(&storage, paths.root());
            let left = ["servers", "backups", "trash"]
                .iter()
                .any(|p| storage.join(p).exists());
            steps.push(
                format!("Deleted servers and backups in {}", storage.display()),
                if left {
                    Err("some files couldn't be deleted".into())
                } else {
                    Ok(())
                },
            );
        }
    } else {
        kept.push(paths.root().display().to_string());
        if let Some(storage) = paths.custom_storage() {
            kept.push(storage.display().to_string());
        }
    }

    let data = options
        .delete_data
        .then(|| paths.root().to_path_buf())
        .filter(|root| root.exists());
    let app_data: Vec<PathBuf> = places
        .app_data
        .iter()
        .filter(|p| present(p))
        .cloned()
        .collect();
    let pending = Pending { data, app_data };
    if options.now {
        for (what, result) in remove_pending(&pending) {
            steps.push(what, result);
        }
    } else {
        *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some(pending);
    }
    UninstallReport {
        steps: steps.0,
        kept,
        notes,
        app: app_removal(),
    }
}

/// After the app has quit: removes what [`run`] left for then (the data folder when it
/// was to go, the web view data). Nothing when nothing is pending.
pub fn finish_pending() {
    let Some(pending) = PENDING.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    for (what, result) in remove_pending(&pending) {
        if let Err(e) = result {
            eprintln!("Raptr: {what}: {e}");
        }
    }
}

/// Hands what [`run`] left over to someone else (the Windows app passes it to `raptr
/// uninstall --finish`, which waits for the app to have quit).
pub fn forget_pending() {
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).take();
}

/// `raptr uninstall --finish`: once the app that ran [`run`] has let go of the data
/// folder (up to `wait`), removes its web view data and, with `delete_data`, the data
/// folder. Windows keeps open files from being deleted, and a quitting app's web view
/// lingers a moment, so each is tried a few times.
pub fn finish_after_app(paths: &Paths, places: &Places, delete_data: bool, wait: Duration) {
    let until = std::time::Instant::now() + wait;
    while !owner_gone(paths.root()) && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(250));
    }
    let pending = Pending {
        // Never from under a Raptr that's still running.
        data: (delete_data && !in_use(paths)).then(|| paths.root().to_path_buf()),
        app_data: places.app_data.clone(),
    };
    for attempt in 0..5 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(1));
        }
        if remove_pending(&pending).iter().all(|(_, r)| r.is_ok()) {
            return;
        }
    }
}

/// Whether a Raptr (the app, `raptr serve`) holds the data folder.
pub fn in_use(paths: &Paths) -> bool {
    !owner_gone(paths.root())
}

/// Whether nothing holds the data folder's lock (the app has quit).
fn owner_gone(root: &Path) -> bool {
    match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(root.join("owner.lock"))
    {
        Ok(file) => file.try_lock().is_ok(),
        Err(_) => true,
    }
}

/// Whether [`run`] left something for [`finish_pending`], and whether it's the data.
pub fn pending() -> Option<bool> {
    PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|p| p.data.is_some())
}

fn remove_pending(pending: &Pending) -> Vec<(String, Result<(), String>)> {
    let mut done = Vec::new();
    if let Some(root) = &pending.data {
        done.push((
            format!("Deleted the data folder {}", root.display()),
            delete_data_folder(root),
        ));
    }
    let mut app_data = Ok(());
    for path in &pending.app_data {
        if let Err(e) = remove_path(path) {
            app_data = Err(e);
        }
    }
    if !pending.app_data.is_empty() {
        done.push(("Removed the app's window data and caches".into(), app_data));
    }
    done
}

/// Deletes the data folder, after checking it is one: never a home folder, a drive, or
/// a folder without Raptr's files in it (`RAPTR_HOME` can point anywhere).
fn delete_data_folder(root: &Path) -> Result<(), String> {
    let real = std::fs::canonicalize(root).map_err(|e| e.to_string())?;
    let home = crate::integrations::tools::home().and_then(|h| std::fs::canonicalize(h).ok());
    let too_wide = real.parent().is_none() || home.as_ref().is_some_and(|h| h.starts_with(&real));
    let ours = [
        "version.toml",
        "settings.toml",
        "owner.lock",
        "servers",
        "logs",
    ]
    .iter()
    .any(|f| real.join(f).symlink_metadata().is_ok());
    if too_wide || !ours {
        return Err(format!(
            "{} doesn't look like Raptr's data folder, so it was left alone",
            root.display()
        ));
    }
    remove_path(root)
}

fn remove_path(path: &Path) -> Result<(), String> {
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.to_string()),
    };
    let result = if meta.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    match result {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("couldn't remove {}: {e}", path.display()))
        }
        _ => Ok(()),
    }
}

fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

// Raptr Cloud ------------------------------------------------------------------------

async fn unlink(
    paths: &Paths,
    link: Option<&link::Link>,
    steps: &mut Steps,
    notes: &mut Vec<String>,
) {
    let linked = match link::file::load(paths) {
        Ok(Some(linked)) => linked,
        Ok(None) => return,
        // A damaged link file: it's forgotten all the same.
        Err(_) => {
            steps.push(
                "Unlinked from Raptr Cloud",
                link::file::remove(paths).map_err(|e| e.to_string()),
            );
            return;
        }
    };
    let told = match link {
        Some(link) => {
            let connected = link.status().connection.as_deref() == Some("connected");
            match link.unlink().await {
                Ok(_) => connected,
                Err(e) => {
                    steps.push("Unlinked from Raptr Cloud", Err(e.to_string()));
                    return;
                }
            }
        }
        None => false,
    };
    let _ = link::file::remove(paths);
    if !told {
        notes.push(format!(
            "Raptr Cloud wasn't told: remove this machine ({}) under Machines in the Raptr app \
             or at {}.",
            linked.machine_id, linked.cloud_url
        ));
    }
    steps.push("Unlinked from Raptr Cloud", Ok(()));
}

/// The desktop app's Cloud sign-in (`<data>/cloud.toml`): its URL and device token.
fn device_token(paths: &Paths) -> Option<(String, String)> {
    let text = std::fs::read_to_string(paths.root().join("cloud.toml")).ok()?;
    let table: toml::Table = toml::from_str(&text).ok()?;
    let token = table.get("token")?.as_str()?.to_string();
    let url = table
        .get("url")
        .and_then(|u| u.as_str())
        .unwrap_or("https://cloud.raptr.dev")
        .trim_end_matches('/')
        .to_string();
    Some((url, token))
}

/// Signs this computer out of Raptr Cloud (Cloud revokes it as a device), and forgets the
/// sign-in here.
async fn sign_out(paths: &Paths, deleting: bool, steps: &mut Steps, notes: &mut Vec<String>) {
    let Some((url, token)) = device_token(paths) else {
        return;
    };
    let told = async {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .user_agent(crate::USER_AGENT)
            .build()
            .ok()?;
        let res = http
            .post(format!("{url}/v1/auth/logout"))
            .header("X-Raptr", "1")
            .bearer_auth(&token)
            .json(&serde_json::json!({}))
            .send()
            .await
            .ok()?;
        // 401: already signed out there.
        (res.status().is_success() || res.status() == reqwest::StatusCode::UNAUTHORIZED)
            .then_some(())
    }
    .await
    .is_some();
    if !told {
        notes.push(format!(
            "Raptr Cloud couldn't be reached to sign this computer out: remove it under \
             Settings → Devices at {url}."
        ));
    }
    // Forgotten here either way (the whole file goes with the data folder).
    let forgot = if deleting {
        Ok(())
    } else {
        forget_sign_in(&paths.root().join("cloud.toml"))
    };
    steps.push("Signed this computer out of Raptr Cloud", forgot);
}

fn forget_sign_in(file: &Path) -> Result<(), String> {
    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    let mut doc = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|e| e.to_string())?;
    for key in ["token", "device_id", "device_key", "pins"] {
        doc.remove(key);
    }
    crate::storage::store::write_atomic_private(file, doc.to_string().as_bytes())
        .map_err(|e| e.to_string())
}

// The service, login item, AI tools, commands --------------------------------------

fn quiet(program: &str, args: &[&str]) -> bool {
    std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Stops install.sh's service (it stops its servers so they save) and keeps it from
/// starting again. Safe to call when there's none.
pub fn stop_service(places: &Places) {
    if !places.system || !places.service_file().is_some_and(|f| present(&f)) {
        return;
    }
    if cfg!(target_os = "macos") {
        let uid = uid();
        for domain in [format!("gui/{uid}"), format!("user/{uid}")] {
            let _ = quiet(
                "launchctl",
                &["bootout", &format!("{domain}/{SERVICE_LABEL}")],
            );
        }
    } else if cfg!(target_os = "linux") && places.service_file().is_some_and(|f| present(&f)) {
        let _ = quiet("systemctl", &["--user", "disable", "--now", SERVICE_UNIT]);
    }
}

/// This user's id, from `id -u`.
fn uid() -> String {
    std::process::Command::new("id")
        .arg("-u")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn remove_service(places: &Places, steps: &mut Steps, notes: &mut Vec<String>) {
    let Some(file) = places.service_file().filter(|f| present(f)) else {
        return;
    };
    stop_service(places);
    let mut result = remove_path(&file);
    if let Some(log) = places.service_log()
        && let Err(e) = remove_path(&log)
    {
        result = result.and(Err(e));
    }
    if cfg!(target_os = "linux") && places.system {
        let _ = quiet("systemctl", &["--user", "daemon-reload"]);
        let _ = quiet("systemctl", &["--user", "reset-failed", SERVICE_UNIT]);
        if let Some(user) = std::env::var_os("USER").filter(|u| !u.is_empty()) {
            let user = user.to_string_lossy();
            if Path::new("/var/lib/systemd/linger").join(&*user).exists() {
                notes.push(format!(
                    "Lingering is still on for {user} (it keeps their services running \
                     after they log out). If nothing else needs it: sudo loginctl \
                     disable-linger {user}"
                ));
            }
        }
    }
    steps.push("Removed the raptr service", result);
}

fn remove_login_item(places: &Places, steps: &mut Steps) {
    if let Some(file) = places.login_file() {
        if present(&file) {
            steps.push("Stopped opening at login", remove_path(&file));
        }
    } else if places.system && crate::storage::settings::open_at_login_registered() {
        steps.push(
            "Stopped opening at login",
            crate::storage::settings::set_open_at_login(false).map_err(|e| e.to_string()),
        );
    }
}

/// The AI tools' config files with Raptr's entry in them.
fn ai_entries(places: &Places) -> Vec<EntryFile> {
    ai_tools::entry_files(&places.tools)
        .into_iter()
        .filter(EntryFile::has_ours)
        .collect()
}

fn remove_ai_entry(places: &Places, file: &EntryFile) -> Result<(), String> {
    // Claude Code's own command first, so a running Claude Code doesn't put it back.
    if file.tool == "Claude Code"
        && places.system
        && let Some(cli) = crate::integrations::tools::detected().assistant_path("claude")
        && ai_tools::unregister_claude(cli)
        && !file.has_ours()
    {
        return Ok(());
    }
    match ai_tools::remove_entry(file) {
        Ok(Removal::Removed | Removal::Absent) => Ok(()),
        Ok(Removal::NotOurs(_)) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

/// The `raptr` commands to delete, with what each is.
fn commands(paths: &Paths, places: &Places) -> Vec<(String, PathBuf)> {
    let mut list = Vec::new();
    if let Some(command) = places.command.as_ref().filter(|c| c.is_file()) {
        list.push(("The raptr command".to_string(), command.clone()));
    }
    let copies = paths.root().join("bin");
    // An AppImage's link in ~/.local/bin to the copy for AI tools.
    let link = places.home.join(".local/bin/raptr");
    if std::fs::read_link(&link).is_ok_and(|to| to.starts_with(&copies))
        && places.command.as_ref() != Some(&link)
    {
        list.push(("The raptr link in ~/.local/bin".to_string(), link));
    }
    if copies.is_dir() {
        list.push(("The copy of raptr AI tools run".to_string(), copies));
    }
    list
}

// Containers -------------------------------------------------------------------------

async fn engine() -> Option<bollard::Docker> {
    tokio::time::timeout(
        Duration::from_secs(5),
        crate::runtime::docker::engine::connect_any(),
    )
    .await
    .ok()
    .flatten()
    .map(|(docker, _)| docker)
}

/// Raptr's containers, volumes and networks for one data folder, and Raptr's images.
#[derive(Debug, Default)]
struct Containers {
    containers: Vec<String>,
    volumes: Vec<String>,
    networks: Vec<String>,
    images: Vec<String>,
}

impl Containers {
    /// `images`: Raptr's images too (they're shared by every data folder here).
    async fn find(docker: &bollard::Docker, paths: &Paths, images: bool) -> Self {
        use bollard::query_parameters::{
            ListContainersOptionsBuilder, ListImagesOptionsBuilder, ListNetworksOptionsBuilder,
            ListVolumesOptionsBuilder,
        };
        let scope = format!("raptr.data={}", crate::databases::host::scope(paths));
        let by_scope = HashMap::from([("label".to_string(), vec![scope])]);
        // Databases' containers.
        let mut containers: Vec<String> = docker
            .list_containers(Some(
                ListContainersOptionsBuilder::default()
                    .all(true)
                    .filters(&by_scope)
                    .build(),
            ))
            .await
            .unwrap_or_default()
            .into_iter()
            .flat_map(|c| c.names.unwrap_or_default())
            .map(|n| n.trim_start_matches('/').to_string())
            .collect();
        // Servers' containers are named after them: only this data folder's.
        let ids = server_ids(paths);
        let servers = HashMap::from([(
            "label".to_string(),
            vec![crate::runtime::docker::LABEL.to_string()],
        )]);
        containers.extend(
            docker
                .list_containers(Some(
                    ListContainersOptionsBuilder::default()
                        .all(true)
                        .filters(&servers)
                        .build(),
                ))
                .await
                .unwrap_or_default()
                .into_iter()
                .flat_map(|c| c.names.unwrap_or_default())
                .map(|n| n.trim_start_matches('/').to_string())
                .filter(|n| {
                    let id = n
                        .strip_prefix("raptr-install-")
                        .or_else(|| n.strip_prefix("raptr-"));
                    id.is_some_and(|id| ids.contains(id))
                }),
        );
        let volumes = docker
            .list_volumes(Some(
                ListVolumesOptionsBuilder::default()
                    .filters(&by_scope)
                    .build(),
            ))
            .await
            .ok()
            .and_then(|v| v.volumes)
            .unwrap_or_default()
            .into_iter()
            .map(|v| v.name)
            .collect();
        let networks = docker
            .list_networks(Some(
                ListNetworksOptionsBuilder::default()
                    .filters(&by_scope)
                    .build(),
            ))
            .await
            .unwrap_or_default()
            .into_iter()
            .filter_map(|n| n.name)
            .collect();
        let images = if images {
            docker
                .list_images(Some(ListImagesOptionsBuilder::default().build()))
                .await
                .unwrap_or_default()
                .into_iter()
                .filter(|i| i.repo_tags.iter().any(|t| t.starts_with(IMAGE_PREFIX)))
                .map(|i| i.id)
                .collect()
        } else {
            Vec::new()
        };
        Containers {
            containers,
            volumes,
            networks,
            images,
        }
    }

    fn is_empty(&self) -> bool {
        self.containers.is_empty()
            && self.volumes.is_empty()
            && self.networks.is_empty()
            && self.images.is_empty()
    }

    fn describe(&self) -> String {
        let count = |n: usize, one: &str, many: &str| match n {
            0 => None,
            1 => Some(format!("1 {one}")),
            n => Some(format!("{n} {many}")),
        };
        let parts: Vec<String> = [
            count(self.containers.len(), "container", "containers"),
            count(
                self.volumes.len(),
                "volume (database data)",
                "volumes (database data)",
            ),
            count(self.networks.len(), "network", "networks"),
            count(self.images.len(), "image", "images"),
        ]
        .into_iter()
        .flatten()
        .collect();
        format!("Raptr's containers: {}", parts.join(", "))
    }
}

/// The servers in this data folder, by their folders' names.
fn server_ids(paths: &Paths) -> HashSet<String> {
    std::fs::read_dir(paths.servers())
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().is_dir())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

async fn remove_containers(
    paths: &Paths,
    images: bool,
    steps: &mut Steps,
    notes: &mut Vec<String>,
) {
    let Some(docker) = engine().await else {
        if crate::runtime::docker::engine_installed() {
            notes.push(
                "The container engine wasn't running, so Raptr's containers and database \
                 volumes (if any) are still there. Start it, then: docker ps -a --filter \
                 label=raptr.data and docker volume ls --filter label=raptr.data"
                    .into(),
            );
        }
        return;
    };
    let found = Containers::find(&docker, paths, images).await;
    if found.is_empty() {
        return;
    }
    use bollard::query_parameters::{RemoveContainerOptionsBuilder, RemoveImageOptionsBuilder};
    let mut failed = Vec::new();
    for name in &found.containers {
        let options = RemoveContainerOptionsBuilder::default()
            .force(true)
            .v(true)
            .build();
        if let Err(e) = docker.remove_container(name, Some(options)).await {
            failed.push(format!("{name}: {e}"));
        }
    }
    for name in &found.networks {
        crate::runtime::docker::db::remove_network(&docker, name).await;
    }
    for name in &found.volumes {
        if let Err(e) = crate::runtime::docker::db::remove_volume(&docker, name).await {
            failed.push(e.to_string());
        }
    }
    // An image another container still uses stays (no force).
    for id in &found.images {
        let options = RemoveImageOptionsBuilder::default().build();
        let _ = docker.remove_image(id, Some(options), None).await;
    }
    steps.push(
        format!("Deleted {}", lower_first(&found.describe())),
        if failed.is_empty() {
            Ok(())
        } else {
            Err(failed.join("; "))
        },
    );
}

#[cfg(test)]
mod tests;

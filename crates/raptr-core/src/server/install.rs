//! Installing a server: downloads (provider, Java, SteamCMD, Docker images) and
//! installers, plus finding containers left over from an earlier run.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::catalog::providers;
use crate::catalog::recipe::{ProviderKind, RuntimeKind};
use crate::model::BackendKind;
use crate::runtime::download::ProgressGate;
use crate::runtime::{archive, docker, java, steam, supervisor};
use crate::storage::files;
use crate::{Error, Installed, Result, ServerState};

use super::{Inner, lock};

/// More for a first install to do: an imported server's files to copy in first, a
/// preset's add-ons to add at the end.
#[derive(Debug, Default)]
pub(crate) struct Extras {
    /// Copy this folder's files in before installing (never moved or changed).
    pub copy_from: Option<PathBuf>,
    /// Raptr's own staging folder (an unpacked archive): removed afterwards.
    pub remove_after: Option<PathBuf>,
    /// Java for a server with nothing to download (a custom jar's Minecraft version).
    pub java_major: Option<u32>,
    pub addons: Vec<crate::catalog::presets::PresetAddon>,
    /// Minecraft players to put on the new server's whitelist (see
    /// [`crate::server::FirstPlayers`]).
    pub players: super::FirstPlayers,
}

/// Removes a folder when dropped: when the install finishes, fails or is aborted.
struct RemoveOnDrop(Option<PathBuf>);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

pub(super) async fn install(inner: &Arc<Inner>, id: &str, extras: &Extras) -> Result<()> {
    // Raptr's staging folder goes however the install ends, even when it's stopped.
    let staging = RemoveOnDrop(extras.remove_after.clone());
    let mut config = inner.config(id)?; // a snapshot for what the install needs
    let recipe = inner
        .recipe(&config.recipe)
        .ok_or_else(|| Error::Other(format!("the recipe {} isn't installed", config.recipe)))?;
    let folder = inner.paths.server(id);
    tokio::fs::create_dir_all(&folder)
        .await
        .map_err(Error::io("create folder", &folder))?;
    if let Some(source) = extras.copy_from.clone() {
        inner.say(
            id,
            format!("Copying the server's files from {}…", source.display()),
        );
        let dest = folder.clone();
        let copied =
            tokio::task::spawn_blocking(move || crate::server::import::copy_server(&source, &dest))
                .await
                .map_err(|e| Error::Other(e.to_string()))?;
        drop(staging);
        inner.say(id, format!("Copied {} files.", copied?));
    }

    let mut installed = Installed::default();
    if recipe.provider == ProviderKind::Steamcmd {
        let app = recipe
            .steam
            .clone()
            .expect("validated: steamcmd recipes have [steam]");
        let steamcmd = steam::ensure(&inner.http, &inner.paths, |line| inner.say(id, line)).await?;
        inner.say(
            id,
            format!(
                "Installing {} with SteamCMD (app {})…",
                recipe.name, app.app_id
            ),
        );
        steam::app_update(&steamcmd, &folder, &app, |line| inner.say(id, line)).await?;
        installed.build = Some("Steam".into());
    } else if recipe.provider != ProviderKind::None {
        let version = config.version.clone();
        inner.say(id, format!("Finding {} {version}…", recipe.name));
        let resolved = providers::resolve(
            &inner.http,
            recipe.provider,
            &version,
            config.loader_version.as_deref(),
        )
        .await?;
        let what = match &resolved.build {
            Some(build) => format!("{} {version} ({build})", recipe.name),
            None => format!("{} {version}", recipe.name),
        };
        inner.say(id, format!("Downloading {what}…"));
        let file = match (&resolved.extract, resolved.installer) {
            (Some(_), _) => "download.zip",
            (None, true) => "installer.jar",
            (None, false) => "server.jar",
        };
        let mut gate = ProgressGate::new();
        crate::runtime::download::download_inside(
            &inner.http,
            &resolved.url,
            resolved.checksum.as_ref(),
            &folder,
            &folder.join(file),
            |p| {
                if let Some(msg) = gate.step(&recipe.name, p) {
                    inner.say(id, msg);
                }
            },
        )
        .await?;
        if let Some(subfolder) = &resolved.extract {
            inner.say(id, "Unpacking…".into());
            let (archive, dest) = (folder.join(file), folder.clone());
            let staging = inner.paths.temp().join(format!("extract-{id}"));
            let (subfolder, keep) = (subfolder.clone(), recipe.keep_files.clone());
            tokio::task::spawn_blocking(move || {
                let result = archive::extract_into(&archive, &subfolder, &dest, &staging, &keep);
                let _ = std::fs::remove_file(&archive);
                result
            })
            .await
            .map_err(|e| Error::Other(e.to_string()))??;
        }
        if resolved.installer {
            // The installer is a Java program; it runs here even for Docker servers,
            // since what it builds works anywhere.
            let java = ensure_java(inner, id, resolved.java_major.unwrap_or(21)).await?;
            installed.args_dir = Some(run_installer(inner, id, &java, &folder).await?);
        }
        installed.build = resolved.build;
        installed.java_major = resolved.java_major;
        installed.jvm_flags = resolved.jvm_flags;
    }
    installed.java_major = installed.java_major.or(extras.java_major);
    if recipe.runtime == RuntimeKind::Java {
        let major = installed.java_major.unwrap_or(21);
        installed.java_major = Some(major);
        // In Docker, the image brings its own Java.
        if config.backend == BackendKind::Native {
            ensure_java(inner, id, major).await?;
        }
    }
    if config.backend == BackendKind::Docker {
        let docker = docker::connect().await?;
        let platform = docker::platform_for(&docker, &recipe.arch).await?;
        if let Some(script) = recipe.egg.as_ref().and_then(|e| e.install.clone()) {
            inner.say(id, "Running the egg's install script…".into());
            let env = supervisor::server_env(&recipe, &config);
            let scratch = inner.paths.temp().join(format!("install-{id}"));
            docker::run_install(
                &docker,
                &script,
                platform.as_deref(),
                &folder,
                &env,
                &scratch,
                &format!("raptr-install-{id}"),
                |line| inner.say(id, line),
            )
            .await?;
        }
        // Pull the image now, so the first start is quick.
        let image = supervisor::docker_image(&recipe, &config, installed.java_major)?;
        docker::ensure_image(
            &docker,
            &image,
            platform.as_deref(),
            docker::Pull::Always,
            |line| inner.say(id, line),
        )
        .await?;
    }
    // The egg's folders and programs, only inside the server's folder (and never
    // through a symlink something there left).
    let real_root = folder.canonicalize().map_err(Error::io("open", &folder))?;
    for dir in recipe.folders.iter().filter(|d| files::plain_rel(d)) {
        files::make_dir_inside(&real_root, &folder.join(dir))?;
    }
    for exe in recipe.executables.iter().filter(|e| files::plain_rel(e)) {
        let path = folder.join(exe);
        let plain = std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
        if plain && files::ensure_inside(&real_root, &path).is_ok() {
            archive::make_executable(&path);
        }
    }
    if config.modpack.is_some() {
        config.installed = Some(installed.clone());
        crate::minecraft::modpack::install(inner, id, &config).await?;
    }
    if !extras.addons.is_empty() {
        add_preset_addons(inner, id, &recipe, &config.version, &extras.addons).await;
    }
    if !extras.players.is_empty() {
        super::players::add_first_players(inner, id, &extras.players).await;
    }
    // Steam games: the build SteamCMD put in, so updates can tell when there's a newer one.
    if let Some(app) = recipe.steam_app(&config.values)
        && let Some(build) = steam::installed_build(&folder, app.app_id)
    {
        installed.build = Some(format!("build {build}"));
    }
    // Edits made during the install (name, settings) must survive: set only what it made.
    inner.modify_config(id, |config| {
        config.installed = Some(installed);
        // A safe update clears its own marker once the new build has run.
        if config.install_pending.as_ref().is_some_and(|p| !p.update) {
            config.install_pending = None;
        }
        Ok(())
    })?;
    inner.say(id, "Installed. Press Start to run the server.".into());
    inner.set_state(id, ServerState::Offline, None);
    Ok(())
}

/// A preset's add-ons from Modrinth, for this server's game version. One that has no
/// fitting version (or fails to download) is skipped, never failing the install.
async fn add_preset_addons(
    inner: &Arc<Inner>,
    id: &str,
    recipe: &crate::catalog::recipe::Recipe,
    version: &str,
    addons: &[crate::catalog::presets::PresetAddon],
) {
    inner.say(id, "Adding add-ons from Modrinth…".into());
    let folder = inner.paths.server(id);
    let lines = crate::catalog::presets::install_each(addons, |addon| {
        let target = recipe.addons.iter().find(|a| a.kind == addon.kind).cloned();
        let (http, folder, project) = (inner.http.clone(), folder.clone(), addon.project.clone());
        let version = version.to_string();
        async move {
            let target = target.ok_or_else(|| {
                Error::InvalidState("this server doesn't take that kind of add-on".into())
            })?;
            crate::minecraft::modrinth::install(&http, &target, &version, &project, None, &folder)
                .await
        }
    })
    .await;
    for line in lines {
        inner.say(id, line);
    }
}

/// Runs a Forge/NeoForge installer in the server folder and returns where it put the
/// arguments file.
async fn run_installer(inner: &Arc<Inner>, id: &str, java: &Path, folder: &Path) -> Result<String> {
    use tokio::io::AsyncBufReadExt;

    inner.say(id, "Running the installer (this takes a minute)…".into());
    let mut child = crate::runtime::backend::helper_command(java)
        .args(["-jar", "installer.jar", "--installServer"])
        .current_dir(folder)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(Error::io("start", java))?;
    if let Some(stdout) = child.stdout.take() {
        let mut lines = tokio::io::BufReader::new(stdout).lines();
        let mut count = 0u32;
        while let Ok(Some(line)) = lines.next_line().await {
            count += 1;
            // It prints a line per library; show progress, not hundreds of lines.
            if !line.starts_with("  ") && (count % 25 == 1 || line.contains("Successfully")) {
                inner.say(id, line);
            }
        }
    }
    let status = child.wait().await.map_err(Error::io("run", java))?;
    if !status.success() {
        return Err(Error::Other(format!(
            "the installer failed (exit code {})",
            status.code().unwrap_or(-1)
        )));
    }
    for leftover in ["installer.jar", "installer.jar.log", "run.sh", "run.bat"] {
        let _ = std::fs::remove_file(folder.join(leftover));
    }
    let root = folder.to_path_buf();
    let found = tokio::task::spawn_blocking(move || {
        walkdir::WalkDir::new(root.join("libraries"))
            .into_iter()
            .flatten()
            .find(|e| e.file_name() == "unix_args.txt")
            .and_then(|e| {
                let rel = e.path().parent()?.strip_prefix(&root).ok()?;
                Some(rel.to_string_lossy().replace('\\', "/"))
            })
    })
    .await
    .map_err(|e| Error::Other(e.to_string()))?;
    found
        .ok_or_else(|| Error::Other("the installer didn't produce the server's start files".into()))
}

pub(crate) async fn ensure_java(inner: &Arc<Inner>, id: &str, major: u32) -> Result<PathBuf> {
    if let Some(java) = java::installed(&inner.paths, major) {
        return Ok(java);
    }
    inner.say(id, format!("Downloading Java {major} (Eclipse Temurin)…"));
    let mut gate = ProgressGate::new();
    let label = format!("Java {major}");
    java::ensure(&inner.http, &inner.paths, major, |p| {
        if let Some(msg) = gate.step(&label, p) {
            inner.say(id, msg);
        }
    })
    .await
}

/// At startup: Docker servers whose container is still running from an earlier run of
/// Raptr are shown as crashed with `leftover` set (see [`crate::Core::end_leftover`]).
pub(super) async fn find_orphan_containers(inner: Arc<Inner>) {
    let docker_servers: Vec<String> = lock(&inner.servers)
        .iter()
        .filter(|(_, e)| e.config.backend == BackendKind::Docker && e.state == ServerState::Offline)
        .map(|(id, _)| id.clone())
        .collect();
    if docker_servers.is_empty() {
        return;
    }
    let Ok(docker) = docker::connect().await else {
        return;
    };
    let running = docker::running_labelled(&docker).await;
    for id in docker_servers {
        if !running.contains(&format!("raptr-{id}")) {
            continue;
        }
        let changed = {
            let mut servers = lock(&inner.servers);
            match servers.get_mut(&id) {
                // Only if nobody started it in the meantime.
                Some(entry) if entry.state == ServerState::Offline && entry.process.is_none() => {
                    entry.leftover = true;
                    entry.state = ServerState::Crashed;
                    entry.last_error = Some(
                        "Raptr closed while this server was running, and its Docker \
                         container is still running. End it before starting the server again."
                            .into(),
                    );
                    true
                }
                _ => false,
            }
        };
        if changed {
            inner.emit_state(&id);
        }
    }
}

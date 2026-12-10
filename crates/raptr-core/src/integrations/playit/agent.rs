//! The playit agent on disk and as a process: its folder, secret and saved tunnels,
//! the claim code, downloading the pinned `playitd`, and starting or ending it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};
use tokio::process::{Child, Command};

use crate::runtime::download::{self, Checksum};
use crate::storage::paths::Paths;
use crate::{Error, Result};

use super::AGENT_VERSION;

pub(super) fn dir(paths: &Paths) -> PathBuf {
    paths.root().join("playit")
}

pub(super) fn secret_path(paths: &Paths) -> PathBuf {
    dir(paths).join("secret")
}

fn state_path(paths: &Paths) -> PathBuf {
    dir(paths).join("state.toml")
}

pub(super) fn pid_path(paths: &Paths) -> PathBuf {
    dir(paths).join("playitd.pid")
}

/// Which servers are shared, and their tunnels. Lives in `<data>/playit/state.toml`.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Saved {
    #[serde(default)]
    pub(super) shared: BTreeSet<String>,
    #[serde(default)]
    pub(super) tunnels: BTreeMap<String, SavedTunnel>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct SavedTunnel {
    pub(super) id: String,
    pub(super) kind: String,
}

pub(super) fn load_saved(paths: &Paths) -> Saved {
    std::fs::read_to_string(state_path(paths))
        .ok()
        .and_then(|text| toml::from_str(&text).ok())
        .unwrap_or_default()
}

pub(super) fn save_saved(paths: &Paths, saved: &Saved) {
    let path = state_path(paths);
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(dir(paths))?;
        let text = toml::to_string_pretty(saved).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &path)
    };
    if let Err(e) = write() {
        tracing::warn!("couldn't save {}: {e}", path.display());
    }
}

/// The agent secret: hex, alone in the file (the format `playitd --secret-path` reads).
pub(super) fn parse_secret(text: &str) -> Option<String> {
    let secret = text.trim();
    (!secret.is_empty()
        && secret.len().is_multiple_of(2)
        && secret.chars().all(|c| c.is_ascii_hexdigit()))
    .then(|| secret.to_string())
}

pub(super) fn read_secret(paths: &Paths) -> Option<String> {
    parse_secret(&std::fs::read_to_string(secret_path(paths)).ok()?)
}

/// Writes the secret readable by this user only.
pub(super) fn write_secret(paths: &Paths, secret: &str) -> Result<()> {
    let folder = dir(paths);
    std::fs::create_dir_all(&folder).map_err(Error::io("create folder", &folder))?;
    let path = secret_path(paths);
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
        options.mode(0o600);
        let _ = std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700));
    }
    let mut file = options.open(&tmp).map_err(Error::io("write", &tmp))?;
    std::io::Write::write_all(&mut file, secret.as_bytes()).map_err(Error::io("write", &tmp))?;
    drop(file);
    std::fs::rename(&tmp, &path).map_err(Error::io("write", &path))
}

/// A claim code: 5 random bytes as hex, like playit's own tools make.
pub(super) fn claim_code() -> String {
    use std::hash::{BuildHasher as _, Hasher as _};
    // RandomState is keyed from the OS's random source.
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    );
    hex::encode(&hasher.finish().to_le_bytes()[..5])
}

// ---------------------------------------------------------------------------------------
// The agent binary
// ---------------------------------------------------------------------------------------

struct Asset {
    file: &'static str,
    sha256: &'static str,
    /// A `.tar.gz` holding `playitd` (macOS), rather than the program itself.
    archive: bool,
}

/// The release asset for this computer, with the SHA-256 GitHub publishes for it.
fn asset() -> Result<Asset> {
    let (file, sha256, archive) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", _) => (
            "playit-macos-universal.tar.gz",
            "f330bdb615b19b247f6149187eb03b2d4622ce60e6c1b0af6e87feb84366dc56",
            true,
        ),
        ("linux", "x86_64") => (
            "playit-linux-amd64",
            "86f36c295f281b575269c216d58268c4ebdb7efa7fe9d012542295cc7d043e24",
            false,
        ),
        ("linux", "aarch64") => (
            "playit-linux-aarch64",
            "b72725a627685e0064ba3c5ccf3ac5ba45278620e3fc1bba1bb5d9f8ec40a538",
            false,
        ),
        // Windows on ARM runs the x64 build.
        ("windows", "x86_64" | "aarch64") => (
            "playitd-windows-x86_64-signed.exe",
            "0d41b44091894fa9f4648264bf6a5dd3e11d17ba2ebcb9ebf7f5f5e0d7613fd6",
            false,
        ),
        (os, arch) => {
            return Err(Error::Other(format!(
                "playit.gg isn't available for {os} on {arch} yet."
            )));
        }
    };
    Ok(Asset {
        file,
        sha256,
        archive,
    })
}

fn agent_exe(paths: &Paths) -> PathBuf {
    paths
        .root()
        .join("runtimes")
        .join("playit")
        .join(AGENT_VERSION)
        .join(if cfg!(windows) {
            "playitd.exe"
        } else {
            "playitd"
        })
}

/// The `playitd` program, downloading it first if needed.
pub async fn ensure_agent(http: &reqwest::Client, paths: &Paths) -> Result<PathBuf> {
    // One download at a time (linking fetches it early, the agent loop may too).
    static INSTALLING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _installing = INSTALLING.lock().await;
    let exe = agent_exe(paths);
    if exe.is_file() {
        return Ok(exe);
    }
    let asset = asset()?;
    let url = format!(
        "https://github.com/playit-cloud/playit-agent/releases/download/v{AGENT_VERSION}/{}",
        asset.file
    );
    let temp = paths.temp().join(format!("playit-{AGENT_VERSION}"));
    let download_to = temp.join(asset.file);
    download::download(
        http,
        &url,
        Some(&Checksum::Sha256(asset.sha256.into())),
        &download_to,
        |_| {},
    )
    .await
    .map_err(|e| Error::Other(format!("Couldn't download playit: {e}")))?;

    let exe_for_task = exe.clone();
    tokio::task::spawn_blocking(move || -> Result<()> {
        let folder = exe_for_task.parent().expect("has a parent");
        std::fs::create_dir_all(folder).map_err(Error::io("create folder", folder))?;
        let program = if asset.archive {
            let staging = temp.join("extract");
            crate::runtime::java::extract(&download_to, &staging)?;
            walkdir::WalkDir::new(&staging)
                .into_iter()
                .flatten()
                .find(|e| e.file_type().is_file() && e.file_name() == "playitd")
                .map(|e| e.into_path())
                .ok_or_else(|| Error::Other("The playit download has no playitd in it.".into()))?
        } else {
            download_to
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
                .map_err(Error::io("set permissions on", &program))?;
        }
        std::fs::rename(&program, &exe_for_task)
            .or_else(|_| std::fs::copy(&program, &exe_for_task).map(|_| ()))
            .map_err(Error::io("install", &exe_for_task))?;
        let _ = std::fs::remove_dir_all(&temp);
        Ok(())
    })
    .await
    .map_err(|e| Error::Other(format!("installing playit failed: {e}")))??;
    Ok(exe)
}

/// The agent's control socket: its own, so it never meets an installed playit service.
fn socket_path(paths: &Paths) -> Result<String> {
    use std::hash::{Hash as _, Hasher as _};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    paths.root().hash(&mut h);
    if cfg!(windows) {
        return Ok(format!(r"\\.\pipe\raptr-playitd-{:x}", h.finish()));
    }
    let path = dir(paths).join("playitd.sock");
    // Unix sockets have a ~104 byte path limit.
    if path.as_os_str().len() <= 100 {
        return Ok(path.display().to_string());
    }
    // Too long: a folder only this user can open in the temp folder (on Linux,
    // `/tmp` is shared with every user).
    let folder = std::env::temp_dir().join(format!("raptr-playitd-{:x}", h.finish()));
    #[cfg(unix)]
    private_folder(&folder, paths.root())?;
    Ok(folder.join("playitd.sock").display().to_string())
}

/// Makes `folder` readable by its owner only, or checks one already there is ours
/// (owned like `ours`, not a symlink, closed to others).
#[cfg(unix)]
fn private_folder(folder: &Path, ours: &Path) -> Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    let _ = std::fs::DirBuilder::new().mode(0o700).create(folder);
    let uid = std::fs::metadata(ours)
        .map_err(Error::io("open", ours))?
        .uid();
    let meta = std::fs::symlink_metadata(folder).map_err(Error::io("create folder", folder))?;
    if !meta.is_dir() || meta.uid() != uid || meta.permissions().mode() & 0o077 != 0 {
        return Err(Error::Other(format!(
            "{} isn't a private folder of yours; delete it and try again.",
            folder.display()
        )));
    }
    Ok(())
}

pub(super) fn spawn_agent(paths: &Paths, exe: &Path) -> Result<Child> {
    let folder = dir(paths);
    std::fs::create_dir_all(&folder).map_err(Error::io("create folder", &folder))?;
    let log_path = folder.join("playitd.log");
    let log = std::fs::File::create(&log_path).map_err(Error::io("create", &log_path))?;
    let log2 = log.try_clone().map_err(Error::io("create", &log_path))?;
    let mut cmd = Command::new(exe);
    cmd.arg("--secret-path")
        .arg(secret_path(paths))
        .arg("--socket-path")
        .arg(socket_path(paths)?)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log2))
        .kill_on_drop(true);
    #[cfg(unix)]
    {
        // Its own process group: Ctrl-C in a terminal is Raptr's to handle.
        cmd.process_group(0);
        #[cfg(target_os = "linux")]
        // SAFETY: prctl is async-signal-safe; this runs between fork and exec.
        unsafe {
            cmd.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let child = cmd.spawn().map_err(Error::io("start", exe))?;
    if let Some(pid) = child.id() {
        let _ = std::fs::write(pid_path(paths), pid.to_string());
    }
    Ok(child)
}

/// Ends a `playitd` left running by a Raptr that didn't get to clean up.
pub(super) fn kill_leftover(paths: &Paths) {
    let path = pid_path(paths);
    let Some(pid) = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| t.trim().parse::<u32>().ok())
    else {
        return;
    };
    let _ = std::fs::remove_file(&path);
    let pid = sysinfo::Pid::from_u32(pid);
    let mut system = sysinfo::System::new();
    system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
    if let Some(process) = system.process(pid)
        && process.name().to_string_lossy().contains("playitd")
    {
        tracing::info!("ending a playit agent left from last time (PID {pid})");
        process.kill();
    }
}

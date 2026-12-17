//! The container backend: finding an engine, pulling images, and running servers and
//! egg install scripts as containers. Works with anything that speaks the Docker API:
//! Docker Desktop, Docker Engine, OrbStack, Colima, Rancher Desktop, Podman (see
//! [`engine`]).
//!
//! Containers are hardened the way Pterodactyl's Wings hardens them: `no-new-privileges`,
//! Docker's default capabilities minus a few no game needs, a PID limit, a memory limit,
//! and a tmpfs `/tmp`.

mod container;
pub(crate) mod db;
pub mod engine;
mod image;

use std::path::{Path, PathBuf};
use std::time::Duration;

use bollard::Docker;

use crate::{Error, Result};

pub(crate) use container::{
    DockerChild, is_running, remove, run_install, running_labelled, spawn, stats,
};
pub(crate) use image::platform_for;
pub use image::{Pull, ensure_image};

/// Where the server's folder appears inside the container (Pterodactyl's layout).
pub const CONTAINER_HOME: &str = "/home/container";
/// Label on every container Raptr makes (servers and installs), so leftovers
/// can be found: `docker ps -a --filter label=dev.raptr.server`.
pub const LABEL: &str = "dev.raptr.server";

/// Docker's default capabilities that game servers don't need, dropped as Raptr's
/// Wings drops them. The rest (CHOWN, SETUID, DAC_OVERRIDE, …) stay: eggs rely on them.
const DROPPED_CAPS: [&str; 4] = ["NET_RAW", "MKNOD", "AUDIT_WRITE", "SETFCAP"];
/// Enough for a busy Java server's threads, low enough to stop a fork bomb.
const PIDS_LIMIT: i64 = 512;
/// The memory limit for a server whose recipe has no memory setting.
const DEFAULT_MEMORY_MB: u64 = 4096;
/// Install scripts get at least this much (Java builds and SteamCMD need it).
const INSTALL_MIN_MEMORY_MB: u64 = 1024;
/// How long an egg's install script may run (SteamCMD downloads can be huge).
pub const DEFAULT_INSTALL_TIMEOUT: Duration = Duration::from_secs(2 * 60 * 60);
/// Tries per image pull; big pulls break off now and then.
const PULL_ATTEMPTS: u32 = 3;

#[derive(Debug, Clone)]
pub struct DockerInfo {
    pub version: String,
    /// "OrbStack", "Podman", … the engine in use.
    pub name: Option<String>,
}

/// Whether containers can run, for the UI to show before anything fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockerStatus {
    /// An engine is installed and answering.
    Running,
    /// One is installed (its app, socket or command is there) but not answering.
    NotRunning,
    NotInstalled,
}

impl DockerStatus {
    /// What's wrong and how to fix it, in plain words; `None` when an engine answers.
    pub fn problem(self) -> Option<String> {
        let os = std::env::consts::OS;
        match self {
            DockerStatus::Running => None,
            DockerStatus::NotRunning => Some(if os == "linux" {
                "Your container engine is installed but not answering. Start Docker \
                 (`sudo systemctl start docker`, with your user in the `docker` group) or \
                 Podman's socket (`systemctl --user enable --now podman.socket`), and try \
                 again."
                    .into()
            } else {
                format!(
                    "Your container engine is installed but not running. Open {} and try \
                     again once it has started.",
                    engine_app()
                )
            }),
            DockerStatus::NotInstalled => Some(match os {
                "macos" => "This server runs in a container, and no container engine is \
                            installed. Install OrbStack (orbstack.dev) or Podman Desktop \
                            (podman-desktop.io), open it, and try again."
                    .into(),
                "windows" => "This server runs in a container, and no container engine is \
                              installed. Install Docker Desktop \
                              (docker.com/products/docker-desktop) or Podman Desktop \
                              (podman-desktop.io), open it, and try again."
                    .into(),
                _ => "This server runs in a container, and no container engine is installed. \
                      Install Podman or Docker Engine from your package manager (for example \
                      `sudo apt install podman`), start it, and try again."
                    .into(),
            }),
        }
    }
}

/// The engine app to tell people to open: the one they have, OrbStack first.
fn engine_app() -> &'static str {
    let apps = [
        ("/Applications/OrbStack.app", "OrbStack"),
        ("/Applications/Docker.app", "Docker Desktop"),
        ("/Applications/Podman Desktop.app", "Podman Desktop"),
        ("/Applications/Rancher Desktop.app", "Rancher Desktop"),
    ];
    if cfg!(target_os = "macos") {
        for (path, name) in apps {
            if Path::new(path).exists() {
                return name;
            }
        }
    }
    "Docker Desktop"
}

/// Is an engine running, installed but stopped, or not installed? A quick probe of each
/// place one might be, then a look for an app or command.
pub async fn docker_status() -> DockerStatus {
    if engine::connect_any().await.is_some() {
        DockerStatus::Running
    } else if engine_installed() {
        DockerStatus::NotRunning
    } else {
        DockerStatus::NotInstalled
    }
}

pub(crate) fn engine_installed() -> bool {
    let env = engine::Env::system();
    if engine::candidates(&env)
        .iter()
        .any(|c| matches!(&c.address, engine::Address::Socket(_)) && engine::present(&c.address))
    {
        return true;
    }
    let suffix = if cfg!(windows) { ".exe" } else { "" };
    let commands = ["docker", "podman", "colima", "nerdctl"];
    if std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| {
            commands
                .iter()
                .any(|c| dir.join(format!("{c}{suffix}")).is_file())
        })
    }) {
        return true;
    }
    let mut apps = vec![
        PathBuf::from("/Applications/Docker.app"),
        PathBuf::from("/Applications/OrbStack.app"),
        PathBuf::from("/Applications/Podman Desktop.app"),
        PathBuf::from("/Applications/Rancher Desktop.app"),
    ];
    if let Some(home) = env.home.as_ref() {
        apps.push(home.join("Applications/Docker.app"));
        apps.push(home.join("Applications/OrbStack.app"));
    }
    if let Some(programs) = std::env::var_os("ProgramFiles").map(PathBuf::from) {
        apps.push(programs.join("Docker/Docker/Docker Desktop.exe"));
        apps.push(programs.join("RedHat/Podman/podman.exe"));
        apps.push(programs.join("Rancher Desktop/Rancher Desktop.exe"));
    }
    apps.iter().any(|p| p.exists())
}

/// Connects to the container engine (the one picked in Settings → Containers when it
/// answers, else the first that does). When none does, the error says why and how to
/// fix it ([`DockerStatus::problem`]).
pub async fn connect() -> Result<Docker> {
    if let Some((docker, _)) = engine::connect_any().await {
        return Ok(docker);
    }
    let status = if engine_installed() {
        DockerStatus::NotRunning
    } else {
        DockerStatus::NotInstalled
    };
    Err(Error::Other(status.problem().unwrap_or_default()))
}

pub async fn info() -> Result<DockerInfo> {
    connect().await?;
    let engine = engine::current()
        .ok_or_else(|| Error::Other("The container engine stopped answering.".into()))?;
    Ok(DockerInfo {
        version: engine.version,
        name: Some(engine.kind.name().to_string()),
    })
}

#[cfg(test)]
mod tests;

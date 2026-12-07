//! The Docker backend: finding Docker, pulling images, and running servers and egg
//! install scripts as containers. Works with anything that speaks the Docker API:
//! Docker Desktop, Docker Engine, OrbStack, Colima, Podman.
//!
//! Containers are hardened the way Pterodactyl's Wings hardens them: `no-new-privileges`,
//! Docker's default capabilities minus a few no game needs, a PID limit, a memory limit,
//! and a tmpfs `/tmp`.

mod container;
mod image;

use std::path::{Path, PathBuf};
use std::time::Duration;

use bollard::Docker;

use crate::{Error, Result};

use image::engine_emulates_intel;

pub(crate) use container::{DockerChild, remove, run_install, running_labelled, spawn, stats};
pub use image::ensure_image;
pub(crate) use image::platform_for;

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
    /// "OrbStack", "Docker Desktop", … when it can tell.
    pub name: Option<String>,
}

/// Whether Docker can be used, for the UI to show before anything fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockerStatus {
    /// Installed and answering.
    Running,
    /// Installed (its app, socket or `docker` command is there) but not answering.
    NotRunning,
    NotInstalled,
}

impl DockerStatus {
    /// What's wrong and how to fix it, in plain words; `None` when Docker is running.
    pub fn problem(self) -> Option<String> {
        let os = std::env::consts::OS;
        match self {
            DockerStatus::Running => None,
            DockerStatus::NotRunning => Some(if os == "linux" {
                "Docker is installed but not running. Start it (`sudo systemctl start docker`), \
                 make sure your user is in the `docker` group, and try again."
                    .into()
            } else {
                format!(
                    "Docker is installed but not running. Open {} and try again once it has \
                     started.",
                    docker_app()
                )
            }),
            DockerStatus::NotInstalled => Some(match os {
                "macos" => "This server runs in Docker, which isn't installed. Install Docker \
                            Desktop (docker.com/products/docker-desktop) or OrbStack \
                            (orbstack.dev), open it, and try again."
                    .into(),
                "windows" => "This server runs in Docker, which isn't installed. Install Docker \
                              Desktop (docker.com/products/docker-desktop), open it, and try \
                              again."
                    .into(),
                _ => "This server runs in Docker, which isn't installed. Install Docker Engine \
                      (docs.docker.com/engine/install), start it, and try again."
                    .into(),
            }),
        }
    }
}

/// The Docker app to tell people to open: OrbStack if they have it.
fn docker_app() -> &'static str {
    if cfg!(target_os = "macos") && Path::new("/Applications/OrbStack.app").exists() {
        "OrbStack"
    } else {
        "Docker Desktop"
    }
}

/// Is Docker running, installed but stopped, or not installed? Cheap: a ping with a
/// short timeout, then a look for its app, socket or `docker` command.
pub async fn docker_status() -> DockerStatus {
    if let Some(docker) = try_connect().await {
        // Whether Intel-only servers can run here (the library shows it).
        if let Ok(Ok(info)) = tokio::time::timeout(Duration::from_secs(5), docker.info()).await {
            crate::catalog::library::set_intel_emulation(engine_emulates_intel(&info));
        }
        DockerStatus::Running
    } else if docker_installed() {
        DockerStatus::NotRunning
    } else {
        DockerStatus::NotInstalled
    }
}

fn docker_installed() -> bool {
    #[cfg(unix)]
    if candidate_sockets().iter().any(|p| p.exists()) {
        return true;
    }
    let exe = if cfg!(windows) {
        "docker.exe"
    } else {
        "docker"
    };
    if std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(exe).is_file()))
    {
        return true;
    }
    let mut apps = vec![
        PathBuf::from("/Applications/Docker.app"),
        PathBuf::from("/Applications/OrbStack.app"),
    ];
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        apps.push(home.join("Applications/Docker.app"));
        apps.push(home.join("Applications/OrbStack.app"));
    }
    if let Some(programs) = std::env::var_os("ProgramFiles").map(PathBuf::from) {
        apps.push(programs.join("Docker/Docker/Docker Desktop.exe"));
    }
    apps.iter().any(|p| p.exists())
}

#[cfg(unix)]
fn candidate_sockets() -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        list.push(home.join(".orbstack/run/docker.sock"));
        list.push(home.join(".docker/run/docker.sock"));
        list.push(home.join(".colima/default/docker.sock"));
        list.push(home.join(".rd/docker.sock")); // Rancher Desktop
    }
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) {
        list.push(runtime.join("docker.sock"));
        list.push(runtime.join("podman/podman.sock"));
    }
    list.push(PathBuf::from("/var/run/docker.sock"));
    list
}

async fn ping(docker: Docker) -> Option<Docker> {
    match tokio::time::timeout(Duration::from_secs(5), docker.ping()).await {
        Ok(Ok(_)) => Some(docker),
        _ => None,
    }
}

/// `DOCKER_HOST` first, then the usual sockets.
async fn try_connect() -> Option<Docker> {
    if std::env::var_os("DOCKER_HOST").is_some() || cfg!(windows) {
        return ping(Docker::connect_with_local_defaults().ok()?).await;
    }
    // Windows uses the named pipe above; bollard has no Unix sockets there.
    #[cfg(unix)]
    for socket in candidate_sockets().into_iter().filter(|p| p.exists()) {
        let Some(path) = socket.to_str() else {
            continue;
        };
        if let Ok(docker) = Docker::connect_with_unix(path, 120, bollard::API_DEFAULT_VERSION)
            && let Some(docker) = ping(docker).await
        {
            return Some(docker);
        }
    }
    None
}

/// Connects to Docker. When it can't, the error says why and how to fix it
/// ([`DockerStatus::problem`]).
pub async fn connect() -> Result<Docker> {
    if let Some(docker) = try_connect().await {
        return Ok(docker);
    }
    let status = if docker_installed() {
        DockerStatus::NotRunning
    } else {
        DockerStatus::NotInstalled
    };
    Err(Error::Other(status.problem().unwrap_or_default()))
}

pub async fn info() -> Result<DockerInfo> {
    let docker = connect().await?;
    let version = docker
        .version()
        .await
        .map_err(|e| Error::Other(format!("Docker didn't answer: {e}")))?;
    let info = docker.info().await.ok();
    Ok(DockerInfo {
        version: version.version.unwrap_or_default(),
        name: info.and_then(|i| i.operating_system),
    })
}

#[cfg(test)]
mod tests;

//! Finding a container engine. Raptr talks to anything that speaks the Docker Engine
//! API: Docker Desktop, Docker Engine, OrbStack, Colima, Rancher Desktop and Podman. It
//! looks, in order, at `DOCKER_HOST`, the current Docker context, and each engine's usual
//! socket (or named pipe on Windows), and uses the first that answers, or the one picked
//! in Settings → Containers when several do.

use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::time::Duration;

use bollard::Docker;
use sha2::{Digest as _, Sha256};

/// A kind of container engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EngineKind {
    DockerDesktop,
    DockerEngine,
    OrbStack,
    Colima,
    RancherDesktop,
    Podman,
    /// Something else that speaks the Docker API (`DOCKER_HOST`, a context).
    Other,
}

impl EngineKind {
    pub const ALL: [EngineKind; 7] = [
        EngineKind::OrbStack,
        EngineKind::DockerDesktop,
        EngineKind::DockerEngine,
        EngineKind::Colima,
        EngineKind::RancherDesktop,
        EngineKind::Podman,
        EngineKind::Other,
    ];

    /// For settings and the command line: `orbstack`, `docker-desktop`, …
    pub fn id(self) -> &'static str {
        match self {
            EngineKind::DockerDesktop => "docker-desktop",
            EngineKind::DockerEngine => "docker-engine",
            EngineKind::OrbStack => "orbstack",
            EngineKind::Colima => "colima",
            EngineKind::RancherDesktop => "rancher-desktop",
            EngineKind::Podman => "podman",
            EngineKind::Other => "other",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            EngineKind::DockerDesktop => "Docker Desktop",
            EngineKind::DockerEngine => "Docker Engine",
            EngineKind::OrbStack => "OrbStack",
            EngineKind::Colima => "Colima",
            EngineKind::RancherDesktop => "Rancher Desktop",
            EngineKind::Podman => "Podman",
            EngineKind::Other => "Docker-compatible engine",
        }
    }

    pub fn from_id(id: &str) -> Option<EngineKind> {
        EngineKind::ALL.into_iter().find(|k| k.id() == id)
    }
}

/// Where an engine listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Address {
    /// A Unix socket.
    Socket(PathBuf),
    /// A Windows named pipe (`//./pipe/docker_engine`).
    Pipe(String),
    /// `tcp://host:port` without TLS.
    Tcp(String),
}

impl std::fmt::Display for Address {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Address::Socket(path) => write!(f, "unix://{}", path.display()),
            Address::Pipe(pipe) => write!(f, "npipe://{pipe}"),
            Address::Tcp(host) => write!(f, "tcp://{host}"),
        }
    }
}

/// A place an engine might be listening.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub kind: EngineKind,
    pub address: Address,
}

/// What Raptr knows about the machine, so [`candidates`] is a pure function.
#[derive(Debug, Clone, Default)]
pub struct Env {
    pub os: &'static str,
    pub home: Option<PathBuf>,
    /// `XDG_RUNTIME_DIR` (Linux).
    pub runtime_dir: Option<PathBuf>,
    /// `TMPDIR` (Podman machine's socket on macOS lives there).
    pub temp_dir: Option<PathBuf>,
    pub docker_host: Option<String>,
    /// The current Docker context's endpoint, when it isn't the default one.
    pub context_host: Option<String>,
}

impl Env {
    pub fn system() -> Env {
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
        let home = var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
        Env {
            os: std::env::consts::OS,
            context_host: home.as_deref().and_then(docker_context_host),
            home,
            runtime_dir: var("XDG_RUNTIME_DIR").map(PathBuf::from),
            temp_dir: var("TMPDIR").map(PathBuf::from),
            docker_host: var("DOCKER_HOST").map(|v| v.to_string_lossy().into_owned()),
        }
    }
}

/// `unix:///path`, `npipe:////./pipe/name`, `tcp://host:port` (no TLS).
pub fn parse_host(host: &str) -> Option<Address> {
    if let Some(path) = host.strip_prefix("unix://") {
        return Some(Address::Socket(PathBuf::from(path)));
    }
    if let Some(pipe) = host.strip_prefix("npipe://") {
        return Some(Address::Pipe(pipe.replace('\\', "/")));
    }
    if let Some(rest) = host.strip_prefix("tcp://") {
        return Some(Address::Tcp(rest.trim_end_matches('/').to_string()));
    }
    None
}

/// The current Docker context's endpoint (`docker context use …`), unless it's the
/// default one: `~/.docker/config.json` names it, and its metadata lives under
/// `~/.docker/contexts/meta/<sha256 of the name>/meta.json`.
fn docker_context_host(home: &Path) -> Option<String> {
    let docker = std::env::var_os("DOCKER_CONFIG")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".docker"));
    let config: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(docker.join("config.json")).ok()?).ok()?;
    let name = std::env::var("DOCKER_CONTEXT")
        .ok()
        .or_else(|| config.get("currentContext")?.as_str().map(str::to_string))
        .filter(|n| !n.is_empty() && n != "default")?;
    let digest = hex::encode(Sha256::digest(name.as_bytes()));
    let meta: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(docker.join("contexts/meta").join(digest).join("meta.json"))
            .ok()?,
    )
    .ok()?;
    meta.pointer("/Endpoints/docker/Host")?
        .as_str()
        .map(str::to_string)
}

/// Every place an engine might be, most likely first, without looking at the disk.
pub fn candidates(env: &Env) -> Vec<Candidate> {
    let mut list = Vec::new();
    let mut add = |kind: EngineKind, address: Address| {
        if !list.iter().any(|c: &Candidate| c.address == address) {
            list.push(Candidate { kind, address });
        }
    };
    // Set by hand: it wins, as it does for the docker command.
    if let Some(address) = env.docker_host.as_deref().and_then(parse_host) {
        add(EngineKind::Other, address);
    }
    if let Some(address) = env.context_host.as_deref().and_then(parse_host) {
        add(guess_kind(&address), address);
    }
    let home = |rel: &str| env.home.as_ref().map(|h| h.join(rel));
    let socket = |path: Option<PathBuf>| path.map(Address::Socket);
    let mut sockets: Vec<(EngineKind, Option<Address>)> = Vec::new();
    match env.os {
        "macos" => {
            sockets.push((
                EngineKind::OrbStack,
                socket(home(".orbstack/run/docker.sock")),
            ));
            sockets.push((
                EngineKind::DockerDesktop,
                socket(home(".docker/run/docker.sock")),
            ));
            sockets.push((
                EngineKind::Colima,
                socket(home(".colima/default/docker.sock")),
            ));
            sockets.push((EngineKind::Colima, socket(home(".colima/docker.sock"))));
            sockets.push((EngineKind::RancherDesktop, socket(home(".rd/docker.sock"))));
            sockets.push((
                EngineKind::Podman,
                socket(
                    env.temp_dir
                        .as_ref()
                        .map(|t| t.join("podman/podman-machine-default-api.sock")),
                ),
            ));
            sockets.push((
                EngineKind::Podman,
                socket(home(".local/share/containers/podman/machine/podman.sock")),
            ));
            sockets.push((
                EngineKind::Podman,
                socket(home(
                    ".local/share/containers/podman/machine/podman-machine-default/podman.sock",
                )),
            ));
            sockets.push((
                EngineKind::DockerDesktop,
                Some(Address::Socket("/var/run/docker.sock".into())),
            ));
        }
        "windows" => {
            sockets.push((
                EngineKind::DockerDesktop,
                Some(Address::Pipe("//./pipe/docker_engine".into())),
            ));
            sockets.push((
                EngineKind::Podman,
                Some(Address::Pipe("//./pipe/podman-machine-default".into())),
            ));
        }
        _ => {
            sockets.push((
                EngineKind::DockerEngine,
                Some(Address::Socket("/var/run/docker.sock".into())),
            ));
            sockets.push((
                EngineKind::DockerEngine,
                socket(env.runtime_dir.as_ref().map(|r| r.join("docker.sock"))),
            ));
            sockets.push((
                EngineKind::Podman,
                socket(
                    env.runtime_dir
                        .as_ref()
                        .map(|r| r.join("podman/podman.sock")),
                ),
            ));
            sockets.push((
                EngineKind::Podman,
                Some(Address::Socket("/run/podman/podman.sock".into())),
            ));
            sockets.push((
                EngineKind::DockerDesktop,
                socket(home(".docker/desktop/docker.sock")),
            ));
            sockets.push((
                EngineKind::Colima,
                socket(home(".colima/default/docker.sock")),
            ));
            sockets.push((EngineKind::RancherDesktop, socket(home(".rd/docker.sock"))));
        }
    }
    for (kind, address) in sockets {
        if let Some(address) = address {
            add(kind, address);
        }
    }
    list
}

/// What an address alone suggests about its engine.
fn guess_kind(address: &Address) -> EngineKind {
    let text = address.to_string();
    if text.contains("orbstack") {
        EngineKind::OrbStack
    } else if text.contains("colima") {
        EngineKind::Colima
    } else if text.contains("podman") {
        EngineKind::Podman
    } else if text.contains(".rd/") {
        EngineKind::RancherDesktop
    } else {
        EngineKind::Other
    }
}

/// Whether anything is at the address (a socket file; pipes and TCP can't be checked
/// without connecting).
pub fn present(address: &Address) -> bool {
    match address {
        Address::Socket(path) => path.exists(),
        Address::Pipe(_) | Address::Tcp(_) => true,
    }
}

/// A connected engine and what it is.
#[derive(Debug, Clone)]
pub struct Engine {
    pub kind: EngineKind,
    pub address: Address,
    pub version: String,
    /// Podman runs containers in the user's own user namespace: files are mapped back
    /// to the user with `keep-id`.
    pub rootless_podman: bool,
    /// Docker Engine running as the user (rootless mode): root in a container is the
    /// user, and any other id is one of their subordinate ids, so containers run as
    /// root and their files are already the user's.
    pub rootless_docker: bool,
}

fn open(address: &Address) -> Option<Docker> {
    let version = bollard::API_DEFAULT_VERSION;
    match address {
        #[cfg(unix)]
        Address::Socket(path) => Docker::connect_with_socket(path.to_str()?, 120, version).ok(),
        #[cfg(windows)]
        Address::Pipe(pipe) => {
            Docker::connect_with_socket(&pipe.replace('/', "\\"), 120, version).ok()
        }
        Address::Tcp(host) => Docker::connect_with_http(host, 120, version).ok(),
        #[allow(unreachable_patterns)]
        _ => None,
    }
}

/// Connects to `candidate` and finds out what's really there.
pub async fn probe(candidate: &Candidate) -> Option<(Docker, Engine)> {
    if !present(&candidate.address) {
        return None;
    }
    // Bollard asks for the newest API it knows, and engines refuse a version newer than
    // their own ("client version 1.57 is too new"): settle on the one both speak.
    let docker = tokio::time::timeout(
        Duration::from_secs(5),
        open(&candidate.address)?.negotiate_version(),
    )
    .await
    .ok()?
    .ok()?;
    let version = tokio::time::timeout(Duration::from_secs(5), docker.version())
        .await
        .ok()?
        .ok()?;
    let podman = version
        .components
        .iter()
        .flatten()
        .any(|c| c.name.to_lowercase().contains("podman"));
    let info = tokio::time::timeout(Duration::from_secs(5), docker.info())
        .await
        .ok()
        .and_then(Result::ok);
    let os = info
        .as_ref()
        .and_then(|i| i.operating_system.clone())
        .unwrap_or_default();
    let rootless = info
        .as_ref()
        .and_then(|i| i.security_options.clone())
        .unwrap_or_default()
        .iter()
        .any(|o| is_rootless(o));
    let kind = if podman {
        EngineKind::Podman
    } else if os.contains("OrbStack") {
        EngineKind::OrbStack
    } else if os.contains("Docker Desktop") {
        EngineKind::DockerDesktop
    } else if candidate.kind == EngineKind::Other {
        match guess_kind(&candidate.address) {
            EngineKind::Other => EngineKind::DockerEngine,
            kind => kind,
        }
    } else {
        candidate.kind
    };
    if let Some(info) = &info {
        crate::catalog::library::set_intel_emulation(super::image::engine_emulates_intel(info));
    }
    Some((
        docker,
        Engine {
            kind,
            address: candidate.address.clone(),
            version: version.version.unwrap_or_default(),
            rootless_podman: podman && rootless && cfg!(target_os = "linux"),
            rootless_docker: !podman && rootless && cfg!(target_os = "linux"),
        },
    ))
}

/// Whether one of `docker info`'s security options (`name=rootless`) says the engine
/// runs without root.
pub(super) fn is_rootless(option: &str) -> bool {
    option.split(',').any(|part| part.trim() == "name=rootless")
}

/// The engine picked in Settings → Containers; `None` is automatic.
static PREFERRED: RwLock<Option<EngineKind>> = RwLock::new(None);
/// The engine the last connection went to, so containers get its settings.
static CURRENT: RwLock<Option<Engine>> = RwLock::new(None);

pub fn set_preferred(kind: Option<EngineKind>) {
    *PREFERRED.write().unwrap() = kind;
}

pub fn preferred() -> Option<EngineKind> {
    *PREFERRED.read().unwrap()
}

/// The engine in use, once one has answered.
pub fn current() -> Option<Engine> {
    CURRENT.read().unwrap().clone()
}

/// Connects to the preferred engine if it answers, else the first that does.
pub async fn connect_any() -> Option<(Docker, Engine)> {
    let wanted = preferred();
    let mut first = None;
    for candidate in candidates(&Env::system()) {
        let Some((docker, engine)) = probe(&candidate).await else {
            continue;
        };
        if wanted.is_none_or(|k| k == engine.kind) {
            *CURRENT.write().unwrap() = Some(engine.clone());
            return Some((docker, engine));
        }
        first.get_or_insert((docker, engine));
    }
    if let Some((_, engine)) = &first {
        *CURRENT.write().unwrap() = Some(engine.clone());
    }
    first
}

/// Every engine that answers, for Settings → Containers and `raptr containers`.
pub async fn running() -> Vec<Engine> {
    let mut out: Vec<Engine> = Vec::new();
    for candidate in candidates(&Env::system()) {
        if let Some((_, engine)) = probe(&candidate).await
            && !out.iter().any(|e| e.kind == engine.kind)
        {
            out.push(engine);
        }
    }
    out
}

/// SELinux is enforcing, so bind mounts need a label (`:z`) for containers to use them.
pub fn selinux_enforcing() -> bool {
    cfg!(target_os = "linux")
        && std::fs::read_to_string("/sys/fs/selinux/enforce").is_ok_and(|s| s.trim() == "1")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rootless_engines_are_told_apart() {
        assert!(is_rootless("name=rootless"));
        assert!(is_rootless("name=seccomp,profile=builtin,name=rootless"));
        assert!(!is_rootless("name=seccomp,profile=builtin"));
        assert!(!is_rootless("name=cgroupns"));
    }

    fn env(os: &'static str) -> Env {
        Env {
            os,
            home: Some("/h".into()),
            runtime_dir: Some("/run/user/1000".into()),
            temp_dir: Some("/t".into()),
            docker_host: None,
            context_host: None,
        }
    }

    fn sockets(list: &[Candidate]) -> Vec<String> {
        // `/` throughout, so the paths read the same when the tests run on Windows.
        list.iter()
            .map(|c| c.address.to_string().replace('\\', "/"))
            .collect()
    }

    #[test]
    fn docker_host_and_the_context_come_first() {
        let mut e = env("macos");
        e.docker_host = Some("tcp://10.0.0.2:2375".into());
        e.context_host = Some("unix:///h/.colima/default/docker.sock".into());
        let list = candidates(&e);
        assert_eq!(list[0].address, Address::Tcp("10.0.0.2:2375".into()));
        assert_eq!(list[1].kind, EngineKind::Colima);
        // The context's socket isn't listed twice.
        assert_eq!(
            sockets(&list)
                .iter()
                .filter(|s| s.ends_with(".colima/default/docker.sock"))
                .count(),
            1
        );
    }

    #[test]
    fn each_os_knows_its_engines() {
        let mac = sockets(&candidates(&env("macos")));
        assert_eq!(mac[0], "unix:///h/.orbstack/run/docker.sock");
        assert!(mac.contains(&"unix:///t/podman/podman-machine-default-api.sock".to_string()));
        assert!(mac.contains(&"unix:///h/.rd/docker.sock".to_string()));
        let linux = candidates(&env("linux"));
        assert_eq!(linux[0].kind, EngineKind::DockerEngine);
        assert!(linux.iter().any(|c| c.kind == EngineKind::Podman
            && c.address == Address::Socket("/run/user/1000/podman/podman.sock".into())));
        let windows = sockets(&candidates(&env("windows")));
        assert_eq!(
            windows,
            [
                "npipe:////./pipe/docker_engine",
                "npipe:////./pipe/podman-machine-default"
            ]
        );
    }

    #[test]
    fn hosts_parse() {
        assert_eq!(
            parse_host("unix:///var/run/docker.sock"),
            Some(Address::Socket("/var/run/docker.sock".into()))
        );
        assert_eq!(
            parse_host("npipe:////./pipe/docker_engine"),
            Some(Address::Pipe("//./pipe/docker_engine".into()))
        );
        assert_eq!(parse_host("ssh://me@box"), None);
    }

    #[test]
    fn the_docker_context_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let docker = dir.path().join(".docker");
        let digest = hex::encode(Sha256::digest(b"orbstack"));
        std::fs::create_dir_all(docker.join("contexts/meta").join(&digest)).unwrap();
        std::fs::write(
            docker.join("config.json"),
            r#"{"currentContext": "orbstack"}"#,
        )
        .unwrap();
        std::fs::write(
            docker.join("contexts/meta").join(&digest).join("meta.json"),
            r#"{"Name":"orbstack","Endpoints":{"docker":{"Host":"unix:///x/docker.sock"}}}"#,
        )
        .unwrap();
        assert_eq!(
            docker_context_host(dir.path()).as_deref(),
            Some("unix:///x/docker.sock")
        );
        std::fs::write(
            docker.join("config.json"),
            r#"{"currentContext": "default"}"#,
        )
        .unwrap();
        assert_eq!(docker_context_host(dir.path()), None);
    }

    #[test]
    fn engine_ids_round_trip() {
        for kind in EngineKind::ALL {
            assert_eq!(EngineKind::from_id(kind.id()), Some(kind));
        }
    }
}

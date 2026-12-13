//! Containers: hardened host config, ports, the server and install containers,
//! running them, their stats, and following their logs.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Duration;

use bollard::Docker;
use bollard::container::LogOutput;
use bollard::models::{ContainerCreateBody, HostConfig, PortBinding};
use bollard::query_parameters::{
    AttachContainerOptionsBuilder, CreateContainerOptionsBuilder, KillContainerOptionsBuilder,
    LogsOptionsBuilder, RemoveContainerOptionsBuilder, StatsOptionsBuilder,
    WaitContainerOptionsBuilder,
};
use futures_util::StreamExt;
use tokio::io::AsyncWriteExt;

use crate::catalog::recipe::Protocol;
use crate::model::Stats;
use crate::runtime::backend::{Exit, Launch, ServerChild, Spawned};
use crate::{Error, Result};

use super::image::{Pull, canonical_image, ensure_image};
use super::{
    CONTAINER_HOME, DEFAULT_INSTALL_TIMEOUT, DEFAULT_MEMORY_MB, DROPPED_CAPS,
    INSTALL_MIN_MEMORY_MB, LABEL, PIDS_LIMIT,
};

/// A folder as Docker on this OS wants it in a bind mount.
fn host_path(path: &Path) -> String {
    let path = path.to_string_lossy().into_owned();
    if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path
    }
}

/// Servers never run as root, as on Pterodactyl's Wings (eggs are written for that,
/// and some servers, like InspIRCd, refuse to start as root). On Linux it's the user
/// who owns the files, so they don't end up owned by root; Docker Desktop and OrbStack
/// map ownership themselves, so Wings' own user id does. Rootless Docker is the
/// exception: there root in the container *is* the user (any other id would be one of
/// their subordinate ids, which they can't edit files as), so servers run as root.
fn container_user() -> String {
    if rootless_docker() {
        return "0:0".into();
    }
    #[cfg(target_os = "linux")]
    {
        // SAFETY: getuid/getgid can't fail.
        let (uid, gid) = unsafe { (libc::getuid(), libc::getgid()) };
        format!("{uid}:{gid}")
    }
    #[cfg(not(target_os = "linux"))]
    {
        "988:988".into()
    }
}

/// The limits and security settings every container gets. On Podman without root, the
/// user's id is kept inside (`keep-id`) so files stay theirs; with SELinux enforcing,
/// bind mounts get a shared label (`:z`) so containers may use them.
pub(super) fn hardened(memory_mb: u64, binds: Vec<String>) -> HostConfig {
    let memory = (memory_mb * 1024 * 1024) as i64;
    let label = super::engine::selinux_enforcing();
    let binds = binds
        .into_iter()
        .map(|b| match (label, b.ends_with(":ro")) {
            (false, _) => b,
            (true, true) => format!("{b},z"),
            (true, false) => format!("{b}:z"),
        })
        .collect();
    let keep_id = super::engine::current().is_some_and(|e| e.rootless_podman);
    HostConfig {
        binds: Some(binds),
        userns_mode: keep_id.then(|| "keep-id".to_string()),
        memory: Some(memory),
        // The same as the memory: no swap on top.
        memory_swap: Some(memory),
        pids_limit: Some(PIDS_LIMIT),
        cap_drop: Some(DROPPED_CAPS.iter().map(|c| c.to_string()).collect()),
        security_opt: Some(vec!["no-new-privileges".into()]),
        tmpfs: Some(HashMap::from([(
            "/tmp".to_string(),
            "rw,exec,nosuid,size=100M".to_string(),
        )])),
        privileged: Some(false),
        ..Default::default()
    }
}

/// The server's memory limit: the heap it was given plus room for the JVM itself
/// (Pterodactyl's rule), or a default when the recipe has no memory setting.
pub(super) fn runtime_memory_mb(memory_mb: Option<u64>) -> u64 {
    match memory_mb {
        Some(mb) => mb + (mb / 10).max(256),
        None => DEFAULT_MEMORY_MB,
    }
}

/// An install script's memory limit: the server's memory, but at least 1 GiB.
pub(super) fn install_memory_mb(env: &[(String, String)]) -> u64 {
    env.iter()
        .find(|(k, _)| k == "SERVER_MEMORY")
        .and_then(|(_, v)| v.trim().parse::<u64>().ok())
        .unwrap_or(0)
        .max(INSTALL_MIN_MEMORY_MB)
}

/// Publishes the server's own ports, and only those, on every interface (so friends on
/// the LAN can join); admin ports (`local`, RCON) on this computer only.
pub(super) fn port_config(
    ports: &[(u16, Protocol)],
    local: &[u16],
) -> (Vec<String>, HashMap<String, Option<Vec<PortBinding>>>) {
    let mut keys = BTreeMap::new();
    for (port, protocol) in ports {
        let protos: &[&str] = match protocol {
            Protocol::Tcp => &["tcp"],
            Protocol::Udp => &["udp"],
            Protocol::Both => &["tcp", "udp"],
        };
        for proto in protos {
            keys.insert(format!("{port}/{proto}"), *port);
        }
    }
    let exposed = keys.keys().cloned().collect();
    let bindings = keys
        .into_iter()
        .map(|(key, port)| {
            let host = if local.contains(&port) {
                "127.0.0.1"
            } else {
                "0.0.0.0"
            };
            let binding = PortBinding {
                host_ip: Some(host.into()),
                host_port: Some(port.to_string()),
            };
            (key, Some(vec![binding]))
        })
        .collect();
    (exposed, bindings)
}

/// The server container: the image runs `launch` in the server's folder.
pub(super) fn server_container(image: &str, name: &str, launch: &Launch) -> ContainerCreateBody {
    let mut env: Vec<String> = vec![
        format!("HOME={CONTAINER_HOME}"),
        "SERVER_IP=0.0.0.0".into(),
        format!(
            "TZ={}",
            std::env::var("TZ").unwrap_or_else(|_| "UTC".into())
        ),
    ];
    env.extend(launch.env.iter().map(|(k, v)| format!("{k}={v}")));
    let (exposed, bindings) = port_config(&launch.ports, &launch.local_ports);

    // With an argv we run it directly; otherwise the image's entrypoint runs `STARTUP`.
    let (entrypoint, cmd) = match launch.argv.split_first() {
        Some((program, args)) => (Some(vec![program.clone()]), Some(args.to_vec())),
        None => (None, None),
    };
    let mut binds = vec![format!("{}:{CONTAINER_HOME}", host_path(&launch.cwd))];
    binds.extend(settings_read_only(&launch.cwd, CONTAINER_HOME));
    let mut host_config = hardened(runtime_memory_mb(launch.memory_mb), binds);
    host_config.port_bindings = Some(bindings);
    host_config.publish_all_ports = Some(false);
    host_config.init = Some(true);
    ContainerCreateBody {
        image: Some(image.to_string()),
        env: Some(env),
        entrypoint,
        cmd,
        working_dir: Some(CONTAINER_HOME.into()),
        user: Some(container_user()),
        tty: Some(false),
        open_stdin: Some(true),
        stdin_once: Some(false),
        attach_stdin: Some(true),
        attach_stdout: Some(true),
        attach_stderr: Some(true),
        exposed_ports: Some(exposed),
        labels: Some(HashMap::from([(LABEL.to_string(), name.to_string())])),
        host_config: Some(host_config),
        ..Default::default()
    }
}

/// Raptr's settings for the server (`raptr.toml`), mounted read-only over the
/// folder's copy: what runs in the container can read them, but can't change, replace
/// or delete them, so it can't change how Raptr runs it (say, outside the container).
/// Nothing when there's no file (a mount of a missing file would make a folder).
fn settings_read_only(folder: &Path, at: &str) -> Option<String> {
    let settings = folder.join(crate::storage::store::CONFIG_FILE);
    std::fs::symlink_metadata(&settings)
        .is_ok_and(|m| m.is_file())
        .then(|| {
            format!(
                "{}:{at}/{}:ro",
                host_path(&settings),
                crate::storage::store::CONFIG_FILE
            )
        })
}

/// The install container: the egg's script runs as root (eggs expect it) with the
/// server's folder at `/mnt/server`, as Pterodactyl does it.
pub(super) fn install_container(
    install: &crate::catalog::recipe::InstallScript,
    folder: &Path,
    scratch: &Path,
    env: &[(String, String)],
    name: &str,
) -> ContainerCreateBody {
    ContainerCreateBody {
        image: Some(canonical_image(&install.container)),
        env: Some(env.iter().map(|(k, v)| format!("{k}={v}")).collect()),
        entrypoint: Some(vec![install.entrypoint.clone()]),
        cmd: Some(vec!["/mnt/install/install.sh".into()]),
        labels: Some(HashMap::from([(LABEL.to_string(), name.to_string())])),
        host_config: Some(hardened(
            install_memory_mb(env),
            [
                format!("{}:/mnt/server", host_path(folder)),
                format!("{}:/mnt/install", host_path(scratch)),
            ]
            .into_iter()
            .chain(settings_read_only(folder, "/mnt/server"))
            .collect(),
        )),
        ..Default::default()
    }
}

/// On Linux, who should own the server's files after an install: the user Raptr and
/// the server run as. Docker Engine there runs install scripts as root, so what they
/// write is root's until it's handed over, as Wings does. Elsewhere the engine maps
/// ownership itself.
fn host_owner() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        // Rootless Docker: root's files in a container are already the user's.
        (!rootless_docker()).then(container_user)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

fn rootless_docker() -> bool {
    super::engine::current().is_some_and(|e| e.rootless_docker)
}

/// A one-shot container (as root, on the install image) that gives the server's
/// folder to `owner` (`uid:gid`). Symlinks are changed themselves, never followed.
/// The settings (`raptr.toml`) are mounted read-only and left out, as for the install
/// script: nothing the image holds can change them. `None` when there's nothing to do.
pub(super) fn chown_container(
    image: &str,
    folder: &Path,
    owner: &str,
    name: &str,
) -> Option<ContainerCreateBody> {
    // What's at the top of the folder, but not the settings (chown would fail on the
    // read-only mount).
    let mut items: Vec<String> = std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !crate::storage::store::is_config_name(n))
        .map(|n| format!("/mnt/server/{n}"))
        .collect();
    if items.is_empty() {
        return None;
    }
    items.sort();
    let mut cmd = vec!["-R".to_string(), "-h".to_string(), owner.to_string()];
    cmd.extend(items);
    Some(ContainerCreateBody {
        image: Some(canonical_image(image)),
        user: Some("0:0".into()),
        entrypoint: Some(vec!["chown".into()]),
        cmd: Some(cmd),
        labels: Some(HashMap::from([(LABEL.to_string(), name.to_string())])),
        host_config: Some(hardened(
            256,
            std::iter::once(format!("{}:/mnt/server", host_path(folder)))
                .chain(settings_read_only(folder, "/mnt/server"))
                .collect(),
        )),
        ..Default::default()
    })
}

/// Removes the install's containers and scratch folder if the install is cancelled
/// (its task aborted) before it got to do that itself.
pub(super) struct InstallCleanup {
    pub(super) docker: Docker,
    pub(super) names: Vec<String>,
    pub(super) scratch: std::path::PathBuf,
    pub(super) armed: bool,
    /// Files to give back to the user once the containers are gone (rootful Docker on
    /// Linux), when the install is cancelled.
    pub(super) chown: Option<ChownLater>,
}

/// A [`give_to_owner`] still to do.
pub(super) struct ChownLater {
    pub(super) image: String,
    pub(super) platform: Option<String>,
    pub(super) folder: std::path::PathBuf,
    pub(super) name: String,
}

impl Drop for InstallCleanup {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let _ = std::fs::remove_dir_all(&self.scratch);
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let docker = self.docker.clone();
            let names = std::mem::take(&mut self.names);
            let chown = self.chown.take();
            runtime.spawn(async move {
                for name in names {
                    remove_if_exists(&docker, &name).await;
                }
                if let Some(c) = chown
                    && let Some(owner) = host_owner()
                    && let Err(e) = give_to_owner(
                        &docker,
                        &c.image,
                        c.platform.as_deref(),
                        &c.folder,
                        &owner,
                        &c.name,
                    )
                    .await
                {
                    tracing::warn!("{e}");
                }
            });
        }
    }
}

/// Eggs are written on Linux; Windows (or old Mac) line endings would break bash.
pub(super) fn unix_line_endings(script: &str) -> String {
    script.replace("\r\n", "\n").replace('\r', "\n")
}

/// Names of Raptr's containers that are running right now (without the leading `/`).
pub(crate) async fn running_labelled(docker: &Docker) -> Vec<String> {
    let mut filters = HashMap::new();
    filters.insert("status".to_string(), vec!["running".to_string()]);
    filters.insert("label".to_string(), vec![LABEL.to_string()]);
    let options = bollard::query_parameters::ListContainersOptionsBuilder::default()
        .filters(&filters)
        .build();
    docker
        .list_containers(Some(options))
        .await
        .unwrap_or_default()
        .into_iter()
        .flat_map(|c| c.names.unwrap_or_default())
        .map(|n| n.trim_start_matches('/').to_string())
        .collect()
}

/// Whether the container exists and is running.
pub(crate) async fn is_running(docker: &Docker, name: &str) -> bool {
    docker
        .inspect_container(name, None)
        .await
        .ok()
        .and_then(|c| c.state?.running)
        .unwrap_or(false)
}

/// Force-removes a container (ending it if it runs).
pub(crate) async fn remove(docker: &Docker, name: &str) {
    remove_if_exists(docker, name).await;
}

async fn remove_if_exists(docker: &Docker, name: &str) {
    let options = RemoveContainerOptionsBuilder::default().force(true).build();
    let _ = docker.remove_container(name, Some(options)).await;
}

/// Starts the server's container and attaches to its console.
pub(crate) async fn spawn(
    docker: Docker,
    image: &str,
    platform: Option<&str>,
    name: &str,
    launch: &Launch,
) -> Result<Spawned> {
    // A stopped container left behind by a crash of Raptr would block the name. (A
    // running one is refused before this: see `supervisor::run_inner`.)
    remove_if_exists(&docker, name).await;

    let body = server_container(&canonical_image(image), name, launch);
    let options = create_options(name, platform);
    docker
        .create_container(Some(options), body)
        .await
        .map_err(|e| Error::Other(format!("couldn't create the container: {e}")))?;
    // Its databases' networks, on top of the default one its ports are published from.
    for network in &launch.networks {
        let request = bollard::models::NetworkConnectRequest {
            container: name.to_string(),
            endpoint_config: None,
        };
        if let Err(e) = docker.connect_network(network, request).await {
            remove_if_exists(&docker, name).await;
            return Err(Error::Other(format!(
                "couldn't join the database network {network}: {e}"
            )));
        }
    }

    // Attach before starting so no output is missed.
    let attach = AttachContainerOptionsBuilder::default()
        .stdin(true)
        .stdout(true)
        .stderr(true)
        .stream(true)
        .build();
    let attached = match docker.attach_container(name, Some(attach)).await {
        Ok(attached) => attached,
        Err(e) => {
            remove_if_exists(&docker, name).await;
            return Err(Error::Other(format!(
                "couldn't attach to the container: {e}"
            )));
        }
    };
    if let Err(e) = docker
        .start_container(
            name,
            None::<bollard::query_parameters::StartContainerOptions>,
        )
        .await
    {
        remove_if_exists(&docker, name).await;
        return Err(Error::Other(format!("couldn't start the container: {e}")));
    }

    // Split Docker's one output stream into stdout and stderr pipes.
    let (mut out_w, out_r) = tokio::io::duplex(64 * 1024);
    let (mut err_w, err_r) = tokio::io::duplex(64 * 1024);
    let mut output = attached.output;
    tokio::spawn(async move {
        while let Some(Ok(chunk)) = output.next().await {
            let ok = match chunk {
                LogOutput::StdErr { message } => err_w.write_all(&message).await,
                LogOutput::StdOut { message } | LogOutput::Console { message } => {
                    out_w.write_all(&message).await
                }
                LogOutput::StdIn { .. } => Ok(()),
            };
            if ok.is_err() {
                break;
            }
        }
    });

    Ok(Spawned {
        stdin: Box::new(attached.input),
        stdout: Box::new(out_r),
        stderr: Box::new(err_r),
        child: ServerChild::Docker(DockerChild {
            docker,
            name: name.to_string(),
        }),
    })
}

pub(super) fn create_options(
    name: &str,
    platform: Option<&str>,
) -> bollard::query_parameters::CreateContainerOptions {
    let mut options = CreateContainerOptionsBuilder::default().name(name);
    if let Some(platform) = platform {
        options = options.platform(platform);
    }
    options.build()
}

/// Waits for a container to stop; its exit code when Docker says.
async fn wait_exit(docker: &Docker, name: &str) -> std::io::Result<Option<i64>> {
    let options = WaitContainerOptionsBuilder::default()
        .condition("not-running")
        .build();
    let mut stream = docker.wait_container(name, Some(options));
    match stream.next().await {
        Some(Ok(response)) => Ok(Some(response.status_code)),
        // Docker reports a non-zero exit as an error carrying the code.
        Some(Err(bollard::errors::Error::DockerContainerWaitError { code, .. })) => Ok(Some(code)),
        Some(Err(e)) => Err(std::io::Error::other(e.to_string())),
        None => Ok(None),
    }
}

pub(crate) struct DockerChild {
    pub docker: Docker,
    pub name: String,
}

impl DockerChild {
    pub async fn wait(&mut self) -> std::io::Result<Exit> {
        let code = wait_exit(&self.docker, &self.name).await?;
        // The files live in the bind mount; the container itself isn't needed any more.
        remove_if_exists(&self.docker, &self.name).await;
        Ok(Exit { code })
    }

    pub fn kill(&mut self, signal: &str) {
        let docker = self.docker.clone();
        let name = self.name.clone();
        let signal = signal.to_string();
        tokio::spawn(async move {
            let options = KillContainerOptionsBuilder::default()
                .signal(&signal)
                .build();
            let _ = docker.kill_container(&name, Some(options)).await;
        });
    }
}

/// One CPU and memory sample for a container.
pub(crate) async fn stats(docker: &Docker, name: &str) -> Option<Stats> {
    let options = StatsOptionsBuilder::default().stream(false).build();
    let sample = docker.stats(name, Some(options)).next().await?.ok()?;
    let cpu = sample.cpu_stats?;
    let pre = sample.precpu_stats?;
    let total = |c: &bollard::models::ContainerCpuStats| {
        c.cpu_usage
            .as_ref()
            .and_then(|u| u.total_usage)
            .unwrap_or(0)
    };
    let cpu_delta = total(&cpu).saturating_sub(total(&pre)) as f64;
    let system_delta = cpu
        .system_cpu_usage
        .unwrap_or(0)
        .saturating_sub(pre.system_cpu_usage.unwrap_or(0)) as f64;
    let cpu_percent = if system_delta > 0.0 {
        (cpu_delta / system_delta * 100.0) as f32
    } else {
        0.0
    };
    let memory = sample.memory_stats?;
    // Page cache doesn't count as used, matching `docker stats`.
    let cache = memory
        .stats
        .as_ref()
        .and_then(|s| s.get("inactive_file").or_else(|| s.get("cache")).copied())
        .unwrap_or(0);
    Some(Stats {
        cpu_percent: cpu_percent.min(100.0),
        memory_bytes: memory.usage.unwrap_or(0).saturating_sub(cache),
    })
}

/// Runs a Pterodactyl egg's install script: the server's folder is `/mnt/server`, as
/// Pterodactyl does it. Output goes to `say`. The container is always removed
/// afterwards, and the script is stopped after the egg's install timeout, or
/// [`DEFAULT_INSTALL_TIMEOUT`]. `platform` as for [`ensure_image`].
#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_install(
    docker: &Docker,
    install: &crate::catalog::recipe::InstallScript,
    platform: Option<&str>,
    folder: &Path,
    env: &[(String, String)],
    scratch: &Path,
    name: &str,
    mut say: impl FnMut(String),
) -> Result<()> {
    ensure_image(docker, &install.container, platform, Pull::Always, &mut say).await?;
    // Stop or Kill aborts this task; the container and scratch folder still go.
    let mut cleanup = InstallCleanup {
        docker: docker.clone(),
        names: vec![name.to_string()],
        scratch: scratch.to_path_buf(),
        armed: true,
        chown: None,
    };
    std::fs::create_dir_all(scratch).map_err(Error::io("create folder", scratch))?;
    let script_path = scratch.join("install.sh");
    std::fs::write(&script_path, unix_line_endings(&install.script))
        .map_err(Error::io("write", &script_path))?;

    remove_if_exists(docker, name).await;
    let body = install_container(install, folder, scratch, env, name);
    let timeout = install
        .timeout_secs
        .map_or(DEFAULT_INSTALL_TIMEOUT, Duration::from_secs);
    let owner = host_owner();
    if owner.is_some() {
        // A cancelled install (Stop or Kill) still gives back what the script wrote.
        cleanup.chown = Some(ChownLater {
            image: install.container.clone(),
            platform: platform.map(str::to_string),
            folder: folder.to_path_buf(),
            name: format!("{name}-chown"),
        });
    }
    let outcome = tokio::time::timeout(timeout, async {
        let options = create_options(name, platform);
        docker
            .create_container(Some(options), body)
            .await
            .map_err(|e| Error::Other(format!("couldn't create the install container: {e}")))?;
        docker
            .start_container(
                name,
                None::<bollard::query_parameters::StartContainerOptions>,
            )
            .await
            .map_err(|e| Error::Other(format!("couldn't start the install container: {e}")))?;
        follow_logs(docker, name, &mut say).await;
        wait_exit(docker, name)
            .await
            .map_err(|e| Error::Other(e.to_string()))
    })
    .await;
    // Always: success, failure or timeout.
    remove_if_exists(docker, name).await;
    let _ = std::fs::remove_dir_all(scratch);

    let result = match outcome {
        Err(_) => Err(Error::Other(format!(
            "the install script didn't finish within {} minutes and was stopped",
            timeout.as_secs().div_ceil(60)
        ))),
        Ok(Err(e)) => Err(e),
        Ok(Ok(Some(0))) => Ok(()),
        Ok(Ok(code)) => Err(Error::Other(format!(
            "the install script failed (exit code {})",
            code.map_or("unknown".into(), |c| c.to_string())
        ))),
    };
    // Whatever the outcome: a failed or timed-out script leaves files too, and they
    // mustn't stay root's.
    if let Some(owner) = owner {
        let chown_name = format!("{name}-chown");
        // Cancelled during the handover, it's started again once this one is gone.
        cleanup.names = vec![chown_name.clone()];
        let given = give_to_owner(
            docker,
            &install.container,
            platform,
            folder,
            &owner,
            &chown_name,
        )
        .await;
        cleanup.armed = false;
        // The script's own failure says more than the handover's.
        return result.and(given);
    }
    cleanup.armed = false;
    result
}

/// Hands the files an install script (running as root) made to `owner`.
async fn give_to_owner(
    docker: &Docker,
    image: &str,
    platform: Option<&str>,
    folder: &Path,
    owner: &str,
    name: &str,
) -> Result<()> {
    remove_if_exists(docker, name).await;
    let Some(body) = chown_container(image, folder, owner, name) else {
        return Ok(());
    };
    let outcome = async {
        docker
            .create_container(Some(create_options(name, platform)), body)
            .await
            .map_err(|e| Error::Other(e.to_string()))?;
        docker
            .start_container(
                name,
                None::<bollard::query_parameters::StartContainerOptions>,
            )
            .await
            .map_err(|e| Error::Other(e.to_string()))?;
        wait_exit(docker, name)
            .await
            .map_err(|e| Error::Other(e.to_string()))
    }
    .await;
    remove_if_exists(docker, name).await;
    match outcome {
        Ok(Some(0)) => Ok(()),
        Ok(code) => Err(Error::Other(format!(
            "couldn't give the installed files to your user (exit code {})",
            code.map_or("unknown".into(), |c| c.to_string())
        ))),
        Err(e) => Err(Error::Other(format!(
            "couldn't give the installed files to your user: {e}"
        ))),
    }
}

/// Sends a container's output to `say`, line by line, until it stops.
async fn follow_logs(docker: &Docker, name: &str, say: &mut impl FnMut(String)) {
    let logs = LogsOptionsBuilder::default()
        .follow(true)
        .stdout(true)
        .stderr(true)
        .build();
    let mut stream = docker.logs(name, Some(logs));
    let mut pending = String::new();
    while let Some(Ok(chunk)) = stream.next().await {
        pending.push_str(&String::from_utf8_lossy(&chunk.into_bytes()));
        while let Some(i) = pending.find('\n') {
            let line: String = pending.drain(..=i).collect();
            if let Some(line) = last_redraw(&line) {
                say(line);
            }
        }
    }
    if let Some(line) = last_redraw(&pending) {
        say(line);
    }
}

/// Progress bars redraw a line with `\r`; only the final drawing is worth showing.
pub(super) fn last_redraw(line: &str) -> Option<String> {
    line.trim_end_matches(['\n', '\r'])
        .rsplit('\r')
        .find(|part| !part.trim().is_empty())
        .map(|part| part.trim_end().to_string())
}

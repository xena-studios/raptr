//! Low-level pieces for database hosts (decision 0010): their networks, volumes and
//! containers, files put in or read from a container, commands run in one with input
//! on stdin, and its recent logs.

use std::collections::HashMap;

use bollard::Docker;
use bollard::container::LogOutput;
use bollard::exec::{CreateExecOptions, StartExecResults};
use bollard::models::{
    ContainerCreateBody, EndpointSettings, NetworkConnectRequest, NetworkCreateRequest,
    NetworkDisconnectRequest, NetworkingConfig, PortBinding, RestartPolicy, RestartPolicyNameEnum,
    VolumeCreateRequest,
};
use bollard::query_parameters::{
    DownloadFromContainerOptionsBuilder, LogsOptionsBuilder, RemoveVolumeOptionsBuilder,
    StopContainerOptionsBuilder, UploadToContainerOptionsBuilder,
};
use futures_util::StreamExt;
use tokio::io::AsyncWriteExt;

use crate::{Error, Result};

/// A database host's container, as Raptr makes it.
#[derive(Debug, Clone)]
pub(crate) struct DbContainer {
    pub name: String,
    pub image: String,
    pub labels: HashMap<String, String>,
    pub env: Vec<String>,
    pub cmd: Vec<String>,
    /// The named volume, and where it goes inside.
    pub volume: String,
    pub data_dir: String,
    /// Its network, and the name other containers on it reach it by.
    pub network: String,
    pub alias: String,
    /// The engine's port inside, and where it's published on 127.0.0.1.
    pub port: u16,
    pub host_port: u16,
    /// More ports inside, each published on 127.0.0.1 too (Valkey's TLS port).
    pub extra_ports: Vec<(u16, u16)>,
    pub memory_mb: u64,
    pub stop_timeout_secs: i64,
}

/// The container's settings: hardened like a server's, except that the engine's own
/// entrypoint must start as root to set up its files and then drops to its own user,
/// so the user isn't changed (nor kept as the person's, on rootless Podman).
pub(crate) fn container_body(c: &DbContainer) -> ContainerCreateBody {
    let mut host_config =
        super::container::hardened(c.memory_mb, vec![format!("{}:{}", c.volume, c.data_dir)]);
    host_config.userns_mode = None;
    // A thread per connection: room for the most connections Raptr allows, and more.
    host_config.pids_limit = Some(1024);
    let ports: Vec<(String, u16)> = std::iter::once((c.port, c.host_port))
        .chain(c.extra_ports.iter().copied())
        .map(|(inside, here)| (format!("{inside}/tcp"), here))
        .collect();
    host_config.port_bindings = Some(
        ports
            .iter()
            .map(|(key, here)| {
                let binding = PortBinding {
                    host_ip: Some("127.0.0.1".into()),
                    host_port: Some(here.to_string()),
                };
                (key.clone(), Some(vec![binding]))
            })
            .collect(),
    );
    host_config.publish_all_ports = Some(false);
    host_config.network_mode = Some(c.network.clone());
    // A crash is retried a few times; a stop Raptr asks for isn't.
    host_config.restart_policy = Some(RestartPolicy {
        name: Some(RestartPolicyNameEnum::ON_FAILURE),
        maximum_retry_count: Some(3),
    });
    ContainerCreateBody {
        image: Some(super::image::canonical_image(&c.image)),
        env: Some(c.env.clone()),
        cmd: Some(c.cmd.clone()),
        labels: Some(c.labels.clone()),
        exposed_ports: Some(ports.into_iter().map(|(key, _)| key).collect()),
        stop_timeout: Some(c.stop_timeout_secs),
        host_config: Some(host_config),
        networking_config: Some(NetworkingConfig {
            endpoints_config: Some(HashMap::from([(
                c.network.clone(),
                EndpointSettings {
                    aliases: Some(vec![c.alias.clone()]),
                    ..Default::default()
                },
            )])),
        }),
        ..Default::default()
    }
}

/// Makes the container (replacing a stopped one of the same name). Not started.
pub(crate) async fn create(docker: &Docker, c: &DbContainer) -> Result<()> {
    super::remove(docker, &c.name).await;
    docker
        .create_container(
            Some(super::container::create_options(&c.name, None)),
            container_body(c),
        )
        .await
        .map_err(|e| Error::Other(format!("couldn't create the container {}: {e}", c.name)))?;
    Ok(())
}

pub(crate) async fn start(docker: &Docker, name: &str) -> Result<()> {
    docker
        .start_container(
            name,
            None::<bollard::query_parameters::StartContainerOptions>,
        )
        .await
        .map(|_| ())
        .map_err(|e| Error::Other(format!("couldn't start the container {name}: {e}")))
}

/// Stops the container, giving it `timeout_secs` before a kill. Nothing to do when it
/// isn't there or isn't running.
pub(crate) async fn stop(docker: &Docker, name: &str, timeout_secs: i32) -> Result<()> {
    let options = StopContainerOptionsBuilder::default()
        .t(timeout_secs)
        .build();
    match docker.stop_container(name, Some(options)).await {
        Ok(_) => Ok(()),
        Err(bollard::errors::Error::DockerResponseServerError {
            status_code: 304 | 404,
            ..
        }) => Ok(()),
        Err(e) => Err(Error::Other(format!(
            "couldn't stop the container {name}: {e}"
        ))),
    }
}

/// Makes a bridge network unless it's there.
pub(crate) async fn ensure_network(
    docker: &Docker,
    name: &str,
    labels: &HashMap<String, String>,
) -> Result<()> {
    if docker.inspect_network(name, None).await.is_ok() {
        return Ok(());
    }
    let request = NetworkCreateRequest {
        name: name.to_string(),
        driver: Some("bridge".into()),
        labels: Some(labels.clone()),
        ..Default::default()
    };
    match docker.create_network(request).await {
        Ok(_) => Ok(()),
        // Made by someone else in between.
        Err(_) if docker.inspect_network(name, None).await.is_ok() => Ok(()),
        Err(e) => Err(Error::Other(format!(
            "couldn't create the network {name}: {e}"
        ))),
    }
}

/// Removes a network, first taking off whatever is still on it.
pub(crate) async fn remove_network(docker: &Docker, name: &str) {
    if let Ok(network) = docker.inspect_network(name, None).await {
        for (id, _) in network.containers.unwrap_or_default() {
            let request = NetworkDisconnectRequest {
                container: id,
                force: Some(true),
            };
            let _ = docker.disconnect_network(name, request).await;
        }
    }
    let _ = docker.remove_network(name).await;
}

/// The networks with all of `labels`.
pub(crate) async fn networks_of(docker: &Docker, labels: &HashMap<String, String>) -> Vec<String> {
    let filters = HashMap::from([(
        "label".to_string(),
        labels
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>(),
    )]);
    let options = bollard::query_parameters::ListNetworksOptionsBuilder::default()
        .filters(&filters)
        .build();
    docker
        .list_networks(Some(options))
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|n| n.name)
        .collect()
}

pub(crate) async fn network_exists(docker: &Docker, name: &str) -> bool {
    docker.inspect_network(name, None).await.is_ok()
}

/// Puts `container` on `network` as `alias` (nothing to do when it's there already).
pub(crate) async fn connect(
    docker: &Docker,
    network: &str,
    container: &str,
    alias: &str,
) -> Result<()> {
    let on = docker
        .inspect_container(container, None)
        .await
        .ok()
        .and_then(|c| c.network_settings?.networks)
        .is_some_and(|n| n.contains_key(network));
    if on {
        return Ok(());
    }
    let request = NetworkConnectRequest {
        container: container.to_string(),
        endpoint_config: Some(EndpointSettings {
            aliases: Some(vec![alias.to_string()]),
            ..Default::default()
        }),
    };
    docker
        .connect_network(network, request)
        .await
        .map_err(|e| Error::Other(format!("couldn't put {container} on {network}: {e}")))
}

/// Whether the container is running, and whether Docker is restarting it after a crash;
/// `None` when it isn't there.
pub(crate) async fn status(docker: &Docker, name: &str) -> Option<(bool, bool)> {
    let state = docker.inspect_container(name, None).await.ok()?.state?;
    Some((
        state.running.unwrap_or(false),
        state.restarting.unwrap_or(false),
    ))
}

pub(crate) async fn volume_exists(docker: &Docker, name: &str) -> Result<bool> {
    match docker.inspect_volume(name).await {
        Ok(_) => Ok(true),
        Err(bollard::errors::Error::DockerResponseServerError {
            status_code: 404, ..
        }) => Ok(false),
        Err(e) => Err(Error::Other(format!(
            "couldn't look at the volume {name}: {e}"
        ))),
    }
}

pub(crate) async fn create_volume(
    docker: &Docker,
    name: &str,
    labels: &HashMap<String, String>,
) -> Result<()> {
    let request = VolumeCreateRequest {
        name: Some(name.to_string()),
        labels: Some(labels.clone()),
        ..Default::default()
    };
    docker
        .create_volume(request)
        .await
        .map_err(|e| Error::Other(format!("couldn't create the volume {name}: {e}")))?;
    Ok(())
}

pub(crate) async fn remove_volume(docker: &Docker, name: &str) -> Result<()> {
    let options = RemoveVolumeOptionsBuilder::default().force(true).build();
    match docker.remove_volume(name, Some(options)).await {
        Ok(()) => Ok(()),
        Err(bollard::errors::Error::DockerResponseServerError {
            status_code: 404, ..
        }) => Ok(()),
        Err(e) => Err(Error::Other(format!(
            "couldn't remove the volume {name}: {e}"
        ))),
    }
}

/// Puts files (name, content, mode) in the existing folder `at` inside the container,
/// or in its new subfolder `sub` (root's only), owned by root. Works before the
/// container starts, into its volumes too.
pub(crate) async fn put_files(
    docker: &Docker,
    container: &str,
    at: &str,
    sub: Option<&str>,
    files: &[(&str, &[u8], u32)],
) -> Result<()> {
    let mut tar = tar::Builder::new(Vec::new());
    let prefix = sub.map(|s| format!("{s}/")).unwrap_or_default();
    if let Some(sub) = sub {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::Directory);
        header.set_mode(0o700);
        header.set_uid(0);
        header.set_gid(0);
        header.set_size(0);
        tar.append_data(&mut header, format!("{sub}/"), std::io::empty())
            .map_err(|e| Error::Other(e.to_string()))?;
    }
    for (name, content, mode) in files {
        let mut header = tar::Header::new_gnu();
        header.set_mode(*mode);
        header.set_uid(0);
        header.set_gid(0);
        header.set_size(content.len() as u64);
        tar.append_data(&mut header, format!("{prefix}{name}"), *content)
            .map_err(|e| Error::Other(e.to_string()))?;
    }
    let bytes = tar.into_inner().map_err(|e| Error::Other(e.to_string()))?;
    let options = UploadToContainerOptionsBuilder::default().path(at).build();
    docker
        .upload_to_container(container, Some(options), bollard::body_full(bytes.into()))
        .await
        .map_err(|e| Error::Other(format!("couldn't put files in {container}: {e}")))
}

/// Puts files (name, content, mode) in a new folder `dir` (a full path, 0700) inside the
/// container, both owned by `uid`: for what the engine's own user must read (its TLS
/// key). Works before the container starts.
pub(crate) async fn put_owned_files(
    docker: &Docker,
    container: &str,
    dir: &str,
    uid: u64,
    files: &[(&str, &[u8], u32)],
) -> Result<()> {
    let (parent, sub) = dir
        .trim_end_matches('/')
        .rsplit_once('/')
        .unwrap_or(("", dir));
    let parent = if parent.is_empty() { "/" } else { parent };
    let mut tar = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(tar::EntryType::Directory);
    header.set_mode(0o700);
    header.set_uid(uid);
    header.set_gid(uid);
    header.set_size(0);
    tar.append_data(&mut header, format!("{sub}/"), std::io::empty())
        .map_err(|e| Error::Other(e.to_string()))?;
    for (name, content, mode) in files {
        let mut header = tar::Header::new_gnu();
        header.set_mode(*mode);
        header.set_uid(uid);
        header.set_gid(uid);
        header.set_size(content.len() as u64);
        tar.append_data(&mut header, format!("{sub}/{name}"), *content)
            .map_err(|e| Error::Other(e.to_string()))?;
    }
    let bytes = tar.into_inner().map_err(|e| Error::Other(e.to_string()))?;
    let options = UploadToContainerOptionsBuilder::default()
        .path(parent)
        .build();
    docker
        .upload_to_container(container, Some(options), bollard::body_full(bytes.into()))
        .await
        .map_err(|e| Error::Other(format!("couldn't put files in {container}: {e}")))
}

/// One of the container's labels, `None` when it or the container isn't there.
pub(crate) async fn label_of(docker: &Docker, name: &str, key: &str) -> Option<String> {
    docker
        .inspect_container(name, None)
        .await
        .ok()?
        .config?
        .labels?
        .remove(key)
}

/// A file from inside the container (running or not), or `None` when it isn't there.
pub(crate) async fn read_file(
    docker: &Docker,
    container: &str,
    path: &str,
) -> Result<Option<Vec<u8>>> {
    let options = DownloadFromContainerOptionsBuilder::default()
        .path(path)
        .build();
    let mut stream = docker.download_from_container(container, Some(options));
    let mut archive = Vec::new();
    while let Some(chunk) = stream.next().await {
        match chunk {
            Ok(bytes) => archive.extend_from_slice(&bytes),
            Err(bollard::errors::Error::DockerResponseServerError {
                status_code: 404, ..
            }) => return Ok(None),
            Err(e) => {
                return Err(Error::Other(format!(
                    "couldn't read {path} in {container}: {e}"
                )));
            }
        }
    }
    let mut tar = tar::Archive::new(archive.as_slice());
    let entries = tar.entries().map_err(|e| Error::Other(e.to_string()))?;
    for entry in entries {
        let mut entry = entry.map_err(|e| Error::Other(e.to_string()))?;
        if entry.header().entry_type().is_file() {
            let mut out = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut out)
                .map_err(|e| Error::Other(e.to_string()))?;
            return Ok(Some(out));
        }
    }
    Ok(None)
}

/// What a command run in a container did.
#[derive(Debug, Default)]
pub(crate) struct ExecOutput {
    pub code: Option<i64>,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

impl ExecOutput {
    pub fn ok(&self) -> bool {
        self.code == Some(0)
    }

    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
}

/// Where a command's input comes from.
pub(crate) enum Input<'a> {
    None,
    Bytes(&'a [u8]),
    /// Read in pieces (a large dump); a `Read` that blocks only briefly (a file).
    Reader(Box<dyn std::io::Read + Send + 'a>),
}

/// Where a command's standard output goes.
pub(crate) enum Output<'a> {
    Keep,
    /// Written as it comes (a large dump); not kept.
    Writer(&'a mut (dyn std::io::Write + Send)),
}

/// Runs `cmd` in the running container as its default user (root for the database
/// images), with `input` on stdin, never on the command line. Standard error is kept
/// (the last 64 KB) for errors.
pub(crate) async fn exec(
    docker: &Docker,
    container: &str,
    cmd: &[String],
    input: Input<'_>,
    output: Output<'_>,
) -> Result<ExecOutput> {
    exec_as(docker, container, None, cmd, input, output).await
}

/// [`exec`] as `user` (`uid:gid`), or the container's default user when `None`.
pub(crate) async fn exec_as(
    docker: &Docker,
    container: &str,
    user: Option<&str>,
    cmd: &[String],
    input: Input<'_>,
    mut output: Output<'_>,
) -> Result<ExecOutput> {
    let has_input = !matches!(input, Input::None);
    let created = docker
        .create_exec(
            container,
            CreateExecOptions::<String> {
                attach_stdin: Some(has_input),
                attach_stdout: Some(true),
                attach_stderr: Some(true),
                tty: Some(false),
                cmd: Some(cmd.to_vec()),
                user: user.map(str::to_string),
                ..Default::default()
            },
        )
        .await
        .map_err(|e| Error::Other(format!("couldn't run {} in {container}: {e}", cmd[0])))?;
    let started = docker
        .start_exec(&created.id, None)
        .await
        .map_err(|e| Error::Other(format!("couldn't run {} in {container}: {e}", cmd[0])))?;
    let StartExecResults::Attached {
        output: mut stream,
        input: mut stdin,
    } = started
    else {
        return Err(Error::Other("the command ran detached".into()));
    };

    let feed = async move {
        let result: std::io::Result<()> = async {
            match input {
                Input::None => {}
                Input::Bytes(bytes) => stdin.write_all(bytes).await?,
                Input::Reader(mut reader) => {
                    let mut buf = vec![0u8; 64 * 1024];
                    loop {
                        let n = reader.read(&mut buf)?;
                        if n == 0 {
                            break;
                        }
                        stdin.write_all(&buf[..n]).await?;
                    }
                }
            }
            stdin.flush().await?;
            stdin.shutdown().await
        }
        .await;
        result
    };
    let read = async {
        let mut out = ExecOutput::default();
        let mut stderr = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| Error::Other(format!("{} broke off: {e}", cmd[0])))?;
            match chunk {
                LogOutput::StdOut { message } | LogOutput::Console { message } => match &mut output
                {
                    Output::Keep => out.stdout.extend_from_slice(&message),
                    Output::Writer(w) => w
                        .write_all(&message)
                        .map_err(|e| Error::Other(format!("couldn't save the output: {e}")))?,
                },
                LogOutput::StdErr { message } => {
                    stderr.extend_from_slice(&message);
                    if stderr.len() > 128 * 1024 {
                        stderr.drain(..stderr.len() - 64 * 1024);
                    }
                }
                LogOutput::StdIn { .. } => {}
            }
        }
        out.stderr = String::from_utf8_lossy(&stderr).trim().to_string();
        Ok::<_, Error>(out)
    };
    let (fed, read) = tokio::join!(feed, read);
    let mut out = read?;
    let inspect = docker
        .inspect_exec(&created.id)
        .await
        .map_err(|e| Error::Other(format!("couldn't check how {} ended: {e}", cmd[0])))?;
    out.code = inspect.exit_code;
    // A command that ended before reading all its input breaks the pipe; its own exit
    // code and errors say more than that.
    if let Err(e) = fed
        && out.ok()
    {
        return Err(Error::Other(format!(
            "couldn't send input to {}: {e}",
            cmd[0]
        )));
    }
    Ok(out)
}

/// [`exec`], given up on after `limit` (a hung engine or command).
pub(crate) async fn exec_within(
    limit: std::time::Duration,
    docker: &Docker,
    container: &str,
    cmd: &[String],
    input: Input<'_>,
    output: Output<'_>,
) -> Result<ExecOutput> {
    tokio::time::timeout(limit, exec(docker, container, cmd, input, output))
        .await
        .unwrap_or_else(|_| {
            Err(Error::Other(format!(
                "{} in {container} didn't finish within {} seconds",
                cmd[0],
                limit.as_secs()
            )))
        })
}

/// The container's last `lines` log lines, oldest first.
pub(crate) async fn logs(docker: &Docker, name: &str, lines: usize) -> Result<Vec<String>> {
    let options = LogsOptionsBuilder::default()
        .stdout(true)
        .stderr(true)
        .tail(&lines.to_string())
        .build();
    let mut stream = docker.logs(name, Some(options));
    let mut text = String::new();
    while let Some(chunk) = stream.next().await {
        match chunk {
            Ok(chunk) => text.push_str(&String::from_utf8_lossy(&chunk.into_bytes())),
            Err(bollard::errors::Error::DockerResponseServerError {
                status_code: 404, ..
            }) => return Ok(Vec::new()),
            Err(e) => return Err(Error::Other(format!("couldn't read the logs: {e}"))),
        }
    }
    Ok(text
        .lines()
        .filter_map(super::container::last_redraw)
        .collect())
}

/// Whether nothing on this computer listens on `port` (on 127.0.0.1 or every address),
/// so a container can publish it.
pub(crate) fn port_free(port: u16) -> bool {
    use std::net::{Ipv4Addr, TcpListener};
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
        && TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).is_ok()
}

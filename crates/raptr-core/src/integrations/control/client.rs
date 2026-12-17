//! A small blocking client for the control API (used by the CLI and the MCP server).

use std::io::{BufRead as _, BufReader, Write as _};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::integrations::link::session::{ApiToken, BlockingSession, SessionRecv};
use crate::integrations::machines::{BlockingProxy, RecvError};
use crate::protocol::SshTarget;
use crate::storage::paths::Paths;

#[cfg(not(unix))]
use super::ENDPOINT_FILE;
use super::{ControlError, RpcError};
#[cfg(unix)]
use super::{socket_folder, socket_path};

#[cfg(unix)]
type Stream = std::os::unix::net::UnixStream;
#[cfg(not(unix))]
type Stream = std::net::TcpStream;

/// How a [`Client`] reaches the engine.
enum Link {
    /// This computer's control endpoint.
    Socket(BufReader<Stream>),
    /// Another machine, through `ssh … raptr proxy`.
    Ssh(BlockingProxy),
    /// A machine through Raptr Cloud, signed in with an API token.
    Cloud(BlockingSession),
}

/// A blocking client for the control API. Used by the CLI and the MCP server.
pub struct Client {
    link: Link,
    next_id: u64,
    /// What the owner said in `hello`.
    pub hello: Value,
}

/// One console line from [`Client::console_tail`].
#[derive(Debug, Clone, Deserialize)]
pub struct TailLine {
    pub seq: u64,
    pub source: String,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Tail {
    pub lines: Vec<TailLine>,
    /// Pass back as `since` to get only newer lines.
    pub cursor: u64,
}

/// The control endpoint's raw stream (a Unix socket, or localhost TCP on Windows).
pub type RawStream = Stream;

/// Opens the data folder's control endpoint without saying hello, for `raptr proxy`.
/// Also returns the token the first `hello` must carry (Windows), or
/// [`ControlError::NotRunning`].
pub fn open_raw(paths: &Paths) -> Result<(RawStream, Option<String>), ControlError> {
    open(paths)
}

/// How long a guest engine gets to let go of the data folder after `handoff`.
const HANDOFF_RELEASE: Duration = Duration::from_secs(15);

impl Client {
    /// When a guest engine (`raptr serve --guest <app>`) owns this data folder, asks it
    /// to hand its servers over and waits until it has let go, so this process can own
    /// the folder next. Returns the servers it stopped (the next owner starts them
    /// again), or `None` when no guest owns the folder.
    pub fn take_over_from_guest(paths: &Paths) -> Result<Option<Vec<String>>, ControlError> {
        let Ok(mut client) = Client::connect(paths) else {
            return Ok(None);
        };
        if !client.hello["guest"].is_string() {
            return Ok(None);
        }
        let handed = client.call("handoff", json!({}))?;
        drop(client);
        let deadline = std::time::Instant::now() + HANDOFF_RELEASE;
        while Client::connect(paths).is_ok() {
            if std::time::Instant::now() > deadline {
                return Err(ControlError::Io(
                    "the guest engine stopped its servers but didn't let go of the data folder"
                        .into(),
                ));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let resume = handed["resume"]
            .as_array()
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| id.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        Ok(Some(resume))
    }

    /// Connects to whoever serves this data folder, or [`ControlError::NotRunning`].
    pub fn connect(paths: &Paths) -> Result<Client, ControlError> {
        let (stream, token) = open(paths)?;
        let mut client = Client {
            link: Link::Socket(BufReader::new(stream)),
            next_id: 0,
            hello: Value::Null,
        };
        client.hello = client.call("hello", json!({ "token": token }))?;
        Ok(client)
    }

    /// [`Self::connect`], saying who's asking: `"mcp"` for AI tools, so the activity
    /// log credits their changes to an AI tool. An older Raptr that doesn't know
    /// `client` gets a plain hello.
    pub fn connect_as(paths: &Paths, client_name: &str) -> Result<Client, ControlError> {
        let (stream, token) = open(paths)?;
        let mut client = Client {
            link: Link::Socket(BufReader::new(stream)),
            next_id: 0,
            hello: Value::Null,
        };
        client.hello = match client.call("hello", json!({ "token": token, "client": client_name }))
        {
            Err(ControlError::Remote { .. }) => client.call("hello", json!({ "token": token }))?,
            other => other?,
        };
        Ok(client)
    }

    /// Connects to the engine on another machine over SSH (`raptr proxy` there; with
    /// `start`, `raptr proxy --start`, which starts it first). `client_name` says who's
    /// asking, like [`Self::connect_as`].
    pub fn connect_ssh(
        target: &SshTarget,
        start: bool,
        client_name: Option<&str>,
    ) -> Result<Client, ControlError> {
        let proxy = BlockingProxy::open(target, start).map_err(ControlError::Machine)?;
        let mut client = Client {
            link: Link::Ssh(proxy),
            next_id: 0,
            hello: Value::Null,
        };
        let mut params = json!({});
        if let Some(name) = client_name {
            params["client"] = json!(name);
        }
        client.hello = client.call("hello", params)?;
        Ok(client)
    }

    /// Connects to `machine` (its id or name) through the Raptr Cloud at `cloud_url`,
    /// signed in with an API token. `client_name` says who's asking, like
    /// [`Self::connect_as`] (the activity log credits the token's service account
    /// either way).
    pub fn connect_cloud(
        cloud_url: &str,
        token: ApiToken,
        machine: &str,
        client_name: Option<&str>,
    ) -> Result<Client, ControlError> {
        let session =
            BlockingSession::open(cloud_url, token, machine).map_err(ControlError::Cloud)?;
        let mut client = Client {
            link: Link::Cloud(session),
            next_id: 0,
            hello: Value::Null,
        };
        let mut params = json!({});
        if let Some(name) = client_name {
            params["client"] = json!(name);
        }
        client.hello = client.call("hello", params)?;
        Ok(client)
    }

    /// Who the engine says this connection is (`hello`'s `caller`); the owner when an
    /// older engine doesn't say.
    pub fn caller(&self) -> crate::protocol::CallerInfo {
        serde_json::from_value(self.hello["caller"].clone()).unwrap_or(
            crate::protocol::CallerInfo {
                kind: crate::protocol::CallerKind::Owner,
                perms: crate::protocol::CallerPerms::default(),
                role: None,
                name: None,
            },
        )
    }

    /// Writes one request line.
    fn send_line(&mut self, line: &[u8], timeout: Duration) -> Result<(), ControlError> {
        let not_sent = |e: std::io::Error| ControlError::NotSent(e.to_string());
        match &mut self.link {
            Link::Socket(stream) => {
                let stream = stream.get_mut();
                stream.set_read_timeout(Some(timeout)).map_err(not_sent)?;
                stream.write_all(line).map_err(not_sent)?;
                stream.flush().map_err(not_sent)
            }
            Link::Ssh(proxy) => {
                let text = std::str::from_utf8(line).unwrap_or_default();
                proxy.send(text.trim_end_matches('\n')).map_err(not_sent)
            }
            Link::Cloud(session) => {
                let text = std::str::from_utf8(line).unwrap_or_default();
                session.send(text).map_err(ControlError::NotSent)
            }
        }
    }

    /// Reads one line, or fails after `timeout`.
    fn read_line(&mut self, method: &str, timeout: Duration) -> Result<String, ControlError> {
        let late = || ControlError::Io(format!("no answer to {method} in time"));
        match &mut self.link {
            Link::Socket(stream) => {
                let mut reply = String::new();
                let read = stream.read_line(&mut reply).map_err(|e| match e.kind() {
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => late(),
                    _ => ControlError::Io(e.to_string()),
                })?;
                if read == 0 {
                    return Err(ControlError::Io("Raptr closed the connection".into()));
                }
                Ok(reply)
            }
            Link::Ssh(proxy) => match proxy.recv(timeout) {
                Ok(line) => Ok(line),
                Err(RecvError::Timeout) => Err(late()),
                Err(RecvError::Closed(e)) => Err(ControlError::Machine(e)),
            },
            Link::Cloud(session) => match session.recv(timeout) {
                Ok(line) => Ok(line),
                Err(SessionRecv::Timeout) => Err(late()),
                Err(SessionRecv::Closed(why)) => Err(ControlError::Io(why)),
            },
        }
    }

    /// Calls `method` and returns its result.
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, ControlError> {
        self.next_id += 1;
        let id = self.next_id;
        let request = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let mut line = request.to_string().into_bytes();
        line.push(b'\n');
        let timeout = if matches!(
            method,
            "create_server"
                | "eggs_search"
                | "delete_server"
                | "backup_create"
                | "backup_restore"
                | "addons_install"
                | "addons_search"
                | "addons_list"
                | "addon_project"
                | "addon_categories"
                | "versions"
                | "change_version"
                | "files_compress"
                | "file_extract"
                | "files_import"
                | "files_export"
                | "backup_delete"
                | "addon_update"
                | "connection_test"
                | "network_check"
                | "domain_check"
                | "upnp_mappings"
                | "upnp_forward"
                | "upnp_unforward"
                | "doctor"
                | "machine_add"
                | "machine_install"
                | "machine_update"
                | "file_upload_end"
        ) {
            Duration::from_secs(15 * 60)
        } else {
            Duration::from_secs(60)
        };
        self.send_line(&line, timeout)?;
        loop {
            let reply = self.read_line(method, timeout)?;
            let reply: Value = serde_json::from_str(&reply)
                .map_err(|e| ControlError::Io(format!("bad reply: {e}")))?;
            // A late answer to an earlier call that timed out.
            if reply.get("id").and_then(Value::as_u64) != Some(id) {
                continue;
            }
            if let Some(error) = reply.get("error") {
                return Err(ControlError::Remote {
                    code: error
                        .get("code")
                        .and_then(Value::as_i64)
                        .unwrap_or(RpcError::FAILED),
                    message: error
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("failed")
                        .to_string(),
                });
            }
            return Ok(reply.get("result").cloned().unwrap_or(Value::Null));
        }
    }

    fn id_call(&mut self, method: &str, id: &str) -> Result<Value, ControlError> {
        self.call(method, json!({ "id": id }))
    }

    pub fn list_servers(&mut self) -> Result<Value, ControlError> {
        self.call("list_servers", json!({}))
    }

    pub fn server_status(&mut self, id: &str) -> Result<Value, ControlError> {
        self.id_call("server_status", id)
    }

    pub fn start(&mut self, id: &str) -> Result<Value, ControlError> {
        self.id_call("start", id)
    }

    pub fn stop(&mut self, id: &str) -> Result<Value, ControlError> {
        self.id_call("stop", id)
    }

    pub fn restart(&mut self, id: &str) -> Result<Value, ControlError> {
        self.id_call("restart", id)
    }

    pub fn kill(&mut self, id: &str) -> Result<Value, ControlError> {
        self.id_call("kill", id)
    }

    pub fn send_command(&mut self, id: &str, command: &str) -> Result<Value, ControlError> {
        self.call("send_command", json!({ "id": id, "command": command }))
    }

    /// The last `lines` lines, or with `since`, the lines after that cursor.
    pub fn console_tail(
        &mut self,
        id: &str,
        lines: usize,
        since: Option<u64>,
    ) -> Result<Tail, ControlError> {
        let value = self.call(
            "console_tail",
            json!({ "id": id, "lines": lines, "since": since }),
        )?;
        serde_json::from_value(value).map_err(|e| ControlError::Io(format!("bad reply: {e}")))
    }
}

#[cfg(unix)]
fn open(paths: &Paths) -> Result<(Stream, Option<String>), ControlError> {
    let path = socket_path(paths);
    // A socket outside the data folder (its path is long) must be in this user's own
    // folder, so nobody else can stand in for the app.
    if path.parent().is_some_and(std::path::Path::exists) {
        socket_folder(paths, &path).map_err(|e| ControlError::Io(e.to_string()))?;
    }
    match Stream::connect(&path) {
        Ok(stream) => Ok((stream, None)),
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) =>
        {
            Err(ControlError::NotRunning(format!(
                "nothing is listening at {}",
                path.display()
            )))
        }
        Err(e) => Err(ControlError::Io(format!("{}: {e}", path.display()))),
    }
}

#[cfg(not(unix))]
fn open(paths: &Paths) -> Result<(Stream, Option<String>), ControlError> {
    let file = paths.root().join(ENDPOINT_FILE);
    let not_running =
        || ControlError::NotRunning(format!("no live endpoint in {}", file.display()));
    let text = std::fs::read_to_string(&file).map_err(|_| not_running())?;
    let endpoint: Value = serde_json::from_str(&text).map_err(|_| not_running())?;
    let port = endpoint
        .get("port")
        .and_then(Value::as_u64)
        .and_then(|p| u16::try_from(p).ok())
        .ok_or_else(not_running)?;
    let token = endpoint
        .get("token")
        .and_then(Value::as_str)
        .map(str::to_string);
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let stream =
        Stream::connect_timeout(&addr, Duration::from_secs(2)).map_err(|_| not_running())?;
    Ok((stream, token))
}

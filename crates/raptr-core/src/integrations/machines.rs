//! Machines reached over SSH: the list this computer knows (`<data>/machines.toml`) and
//! the transport to them.
//!
//! A machine is a Linux or macOS box running `raptr serve`. Raptr reaches it with the
//! system's own `ssh` (OpenSSH; `ssh.exe` on Windows), so people's keys, agent and
//! `~/.ssh/config` just work and Raptr never holds a password. The remote command is
//! `raptr proxy`, which joins the SSH session to that machine's control socket: the
//! same line-delimited JSON-RPC as the local socket.
//!
//! - [`open`] starts `ssh … raptr proxy` and gives a [`LineWriter`] and [`LineReader`];
//!   [`connect`] also says `hello` and returns its answer.
//! - [`run`] runs another command there (installing, starting or updating Raptr),
//!   streaming its output.
//! - [`BlockingProxy`] is the same for blocking code (the `raptr` command).
//!
//! Failures read as [`MachineError`]s that say what to do in plain words.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};

use crate::protocol::{MachineInfo, SshTarget};
use crate::storage::paths::Paths;
use crate::{Error, Result};

/// This computer's id among machines.
pub const LOCAL: &str = "local";
/// The list of machines, in the data folder.
pub const FILE: &str = "machines.toml";

/// Puts the usual install folders first on the remote `PATH` (a non-interactive SSH
/// session often lacks `~/.local/bin`, where install.sh puts `raptr`).
pub const REMOTE_PATH: &str = "PATH=\"$HOME/.local/bin:/usr/local/bin:$PATH\"";

/// Runs `raptr proxy` there.
pub fn proxy_command(start: bool) -> String {
    let start = if start { " --start" } else { "" };
    format!("{REMOTE_PATH} exec raptr proxy{start}")
}

/// Installs Raptr there with its service (install.sh), with curl or wget. With `user`
/// (signed in as root), install.sh makes that user, lets root's SSH keys sign in as it,
/// turns on lingering and sets Raptr up for it (`--user`); check the name first with
/// [`check_service_user`].
pub fn install_command(user: Option<&str>) -> String {
    let user = user.map(|u| format!(" --user {u}")).unwrap_or_default();
    format!(
        "f=\"$(mktemp)\" && {{ curl -fsSL https://raptr.dev/install.sh -o \"$f\" || wget -qO \"$f\" https://raptr.dev/install.sh; }} && sh \"$f\" --service{user}; s=$?; rm -f \"$f\"; exit $s"
    )
}

/// The exit code install.sh uses when it's asked for a service while signed in as root
/// without `--user` (Raptr runs game servers as a normal user).
pub const ROOT_EXIT: i32 = 20;

/// The user the app offers to make for Raptr on a machine reached as root.
pub const SERVICE_USER: &str = "raptr";

/// Refuses a `--user` name install.sh wouldn't take: lowercase letters, digits, `_` and
/// `-`, not starting with `-`, and not root.
pub fn check_service_user(user: &str) -> Result<()> {
    let plain = !user.is_empty()
        && user.len() <= 32
        && !user.starts_with('-')
        && user
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-'));
    if !plain || user == "root" {
        return Err(Error::InvalidState(format!(
            "{user:?} can't be the user Raptr runs as. Use a plain lowercase name other than \
             root, like {SERVICE_USER}."
        )));
    }
    Ok(())
}

/// Checks that systemd keeps the signed-in user's services running after they log out
/// (lingering), turning it on when it can. Prints `linger=yes`, or `linger=no <user>`
/// when it's off; nothing on a machine without a Raptr user service (macOS, or no
/// systemd).
pub const LINGER_CHECK: &str = "[ \"$(uname -s)\" = Linux ] || exit 0; \
     systemctl --user cat raptr.service >/dev/null 2>&1 || exit 0; \
     u=\"$(id -un)\"; \
     on() { [ -e \"/var/lib/systemd/linger/$u\" ] || loginctl show-user \"$u\" -p Linger 2>/dev/null | grep -qx Linger=yes; }; \
     if on || { loginctl enable-linger \"$u\" >/dev/null 2>&1 && on; }; then echo linger=yes; else echo \"linger=no $u\"; fi";

/// What to tell someone after [`LINGER_CHECK`] printed `output` on `host`: the one
/// command that keeps Raptr running there after they log out, when lingering is off.
pub fn linger_warning(host: &str, output: &[String]) -> Option<String> {
    let user = output
        .iter()
        .find_map(|line| line.trim().strip_prefix("linger=no "))?
        .trim();
    (!user.is_empty()).then(|| {
        format!(
            "Raptr stops on {host} when {user} logs out. To keep it running, sign in there \
             and run this once: sudo loginctl enable-linger {user}"
        )
    })
}

/// Starts Raptr there: its service when it has one, else `raptr serve` in the
/// background (`raptr proxy --start` does both, then exits as its input is closed).
pub fn start_command() -> String {
    format!("{REMOTE_PATH} exec raptr proxy --start </dev/null")
}

/// Updates Raptr there (`raptr update` restarts its service).
pub fn update_command() -> String {
    format!("{REMOTE_PATH} exec raptr update")
}

/// The exit code `raptr proxy` uses when nothing serves the machine's data folder.
pub const NOT_RUNNING_EXIT: i32 = 3;

// This computer ---------------------------------------------------------------------

/// The computer this runs on, for `hello`.
pub fn this_machine() -> MachineInfo {
    MachineInfo {
        name: sysinfo::System::host_name().unwrap_or_else(|| "this computer".into()),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
    }
}

// The list ---------------------------------------------------------------------------

/// A machine this computer knows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    pub id: String,
    pub name: String,
    pub ssh: SshTarget,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct MachinesFile {
    #[serde(default, rename = "machine")]
    machines: Vec<Machine>,
}

/// One change to machines.toml at a time (in this process).
static WRITE: Mutex<()> = Mutex::new(());

fn file(paths: &Paths) -> std::path::PathBuf {
    paths.root().join(FILE)
}

/// The machines added to this computer, in the order they were added.
pub fn list(paths: &Paths) -> Result<Vec<Machine>> {
    let path = file(paths);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(Error::io("read", &path)(e)),
    };
    let parsed: MachinesFile = toml::from_str(&text).map_err(|e| Error::Config {
        path: path.clone(),
        message: e.to_string(),
    })?;
    Ok(parsed.machines)
}

fn save(paths: &Paths, machines: Vec<Machine>) -> Result<()> {
    let text = toml::to_string(&MachinesFile { machines })
        .map_err(|e| Error::Other(format!("couldn't save the machines: {e}")))?;
    crate::storage::store::write_atomic_private(&file(paths), text.as_bytes())
}

/// The machine with this id.
pub fn get(paths: &Paths, id: &str) -> Result<Option<Machine>> {
    Ok(list(paths)?.into_iter().find(|m| m.id == id))
}

/// A machine's id, or a bare SSH host (`box`, `me@box`) that isn't in the list.
pub fn resolve(paths: &Paths, id_or_host: &str) -> Result<SshTarget> {
    if let Some(machine) = get(paths, id_or_host)? {
        return Ok(machine.ssh);
    }
    let target = parse_host(id_or_host, None);
    check(&target)?;
    Ok(target)
}

/// `user@host` split into its parts (a `user` given separately wins).
pub fn parse_host(host: &str, user: Option<String>) -> SshTarget {
    let host = host.trim();
    let (user_in_host, host) = match host.rsplit_once('@') {
        Some((u, h)) if !u.is_empty() => (Some(u.to_string()), h),
        _ => (None, host),
    };
    SshTarget {
        host: host.to_string(),
        user: user.filter(|u| !u.trim().is_empty()).or(user_in_host),
        port: None,
        identity: None,
    }
}

/// Refuses what `ssh` could read as an option, or that has spaces or control
/// characters in it.
pub fn check(target: &SshTarget) -> Result<()> {
    // Only plain names: OpenSSH before 9.6 hands %h and %r to a shell in ProxyCommand,
    // so a host or user with shell characters in it could run a command here.
    let word = |what: &str, value: &str, allowed: fn(char) -> bool| {
        if value.is_empty()
            || value.starts_with('-')
            || value.len() > 255
            || !value.chars().all(allowed)
        {
            Err(Error::InvalidState(format!(
                "That SSH {what} doesn't look right: {value:?}. Use letters, digits, dots and dashes \
                 (or a Host from ~/.ssh/config)."
            )))
        } else {
            Ok(())
        }
    };
    word("host", &target.host, |c| {
        c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '[' | ']' | '-')
    })?;
    if let Some(user) = &target.user {
        word("user", user, |c| {
            c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')
        })?;
    }
    if target.port == Some(0) {
        return Err(Error::InvalidState("The SSH port can't be 0.".into()));
    }
    if let Some(identity) = &target.identity
        && (identity.is_empty() || identity.chars().any(char::is_control))
    {
        return Err(Error::InvalidState(
            "That key file path doesn't look right.".into(),
        ));
    }
    Ok(())
}

/// A free id for a machine called `name`: lowercase letters, digits and dashes.
fn new_id(name: &str, taken: &[Machine]) -> String {
    let mut base = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            base.push(c);
        } else if !base.is_empty() && !base.ends_with('-') {
            base.push('-');
        }
    }
    let base = base.trim_end_matches('-');
    let base: String = base.chars().take(40).collect();
    let base = if base.is_empty() {
        "machine".to_string()
    } else {
        base
    };
    let free = |id: &str| id != LOCAL && !taken.iter().any(|m| m.id == id);
    if free(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|id| free(id))
        .expect("some number is free")
}

/// Adds a machine (its target already checked to work), named `name` or after its host.
pub fn add(paths: &Paths, ssh: SshTarget, name: Option<String>) -> Result<Machine> {
    check(&ssh)?;
    let _one = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut machines = list(paths)?;
    let name = name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| ssh.host.clone());
    let machine = Machine {
        id: new_id(&name, &machines),
        name,
        ssh,
    };
    machines.push(machine.clone());
    save(paths, machines)?;
    Ok(machine)
}

pub fn rename(paths: &Paths, id: &str, name: &str) -> Result<Machine> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::InvalidState("Give the machine a name.".into()));
    }
    let _one = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut machines = list(paths)?;
    let machine = machines
        .iter_mut()
        .find(|m| m.id == id)
        .ok_or_else(|| unknown(id))?;
    machine.name = name.to_string();
    let renamed = machine.clone();
    save(paths, machines)?;
    Ok(renamed)
}

/// Signs in to a machine as `user` from now on (after install.sh `--user` set Raptr up
/// for that user).
pub fn set_user(paths: &Paths, id: &str, user: &str) -> Result<Machine> {
    let _one = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut machines = list(paths)?;
    let machine = machines
        .iter_mut()
        .find(|m| m.id == id)
        .ok_or_else(|| unknown(id))?;
    machine.ssh.user = Some(user.to_string());
    check(&machine.ssh)?;
    let changed = machine.clone();
    save(paths, machines)?;
    Ok(changed)
}

/// Forgets a machine; false if there was none with that id.
pub fn remove(paths: &Paths, id: &str) -> Result<bool> {
    let _one = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let mut machines = list(paths)?;
    let before = machines.len();
    machines.retain(|m| m.id != id);
    if machines.len() == before {
        return Ok(false);
    }
    save(paths, machines)?;
    Ok(true)
}

fn unknown(id: &str) -> Error {
    Error::InvalidState(format!("There's no machine called {id:?}."))
}

// Errors ------------------------------------------------------------------------------

/// Why a machine couldn't be reached, or what it said instead of answering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MachineError {
    /// There's no `ssh` command on this computer.
    NoSsh,
    /// SSH couldn't sign in without a password prompt.
    Auth { host: String },
    /// The machine's host key isn't known yet, or it changed.
    HostKey { host: String },
    /// The name doesn't resolve.
    UnknownHost { host: String },
    /// Nothing accepts SSH connections there.
    Refused { host: String },
    /// No answer, or no route to it.
    Unreachable { host: String, why: String },
    /// SSH works, but there's no `raptr` command there.
    NotInstalled { host: String },
    /// `raptr` is there, but isn't running.
    NotRunning { host: String },
    /// It took too long to answer.
    Timeout { host: String },
    /// The connection ended for another reason (the last thing ssh said).
    Closed { host: String, why: String },
    /// The target can't be used (a host that looks like an option).
    Invalid(String),
}

impl std::fmt::Display for MachineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MachineError::NoSsh => f.write_str(
                "Raptr needs the `ssh` command to reach other machines, and couldn't find it. \
                 Install OpenSSH (on Windows: Settings → Optional features → OpenSSH Client).",
            ),
            MachineError::Auth { host } => write!(
                f,
                "SSH couldn't sign in to {host}. Raptr uses your SSH keys and agent; check \
                 `ssh {host}` works in a terminal without a password prompt."
            ),
            MachineError::HostKey { host } => write!(
                f,
                "{host}'s SSH host key doesn't match the one this computer knows. If the \
                 machine was reinstalled, check with its owner, then remove the old key with \
                 `ssh-keygen -R {host}`."
            ),
            MachineError::UnknownHost { host } => write!(
                f,
                "Couldn't find a machine called {host}. Check the name, or use its address."
            ),
            MachineError::Refused { host } => write!(
                f,
                "{host} refused the SSH connection. Is SSH turned on there (and on this port)?"
            ),
            MachineError::Unreachable { host, why } => write!(
                f,
                "Couldn't reach {host} ({why}). Is it on, and on a network this computer can reach?"
            ),
            MachineError::NotInstalled { host } => {
                write!(f, "Raptr isn't installed on {host}.")
            }
            MachineError::NotRunning { host } => write!(
                f,
                "Raptr isn't running on {host}. Start it with `raptr serve` there (or \
                 `systemctl --user start raptr`)."
            ),
            MachineError::Timeout { host } => {
                write!(f, "{host} didn't answer in time.")
            }
            MachineError::Closed { host, why } => {
                write!(f, "The connection to {host} closed: {why}")
            }
            MachineError::Invalid(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for MachineError {}

/// What a finished `ssh` meant, from what it wrote to stderr and its exit code.
pub fn classify(host: &str, stderr: &str, code: Option<i32>) -> MachineError {
    let host = host.to_string();
    let lower = stderr.to_ascii_lowercase();
    let has = |needle: &str| lower.contains(needle);
    if has("permission denied") || has("too many authentication failures") {
        MachineError::Auth { host }
    } else if has("host key verification failed") || has("remote host identification has changed") {
        MachineError::HostKey { host }
    } else if has("could not resolve hostname") || has("name or service not known") {
        MachineError::UnknownHost { host }
    } else if has("connection refused") {
        MachineError::Refused { host }
    } else if has("timed out")
        || has("no route to host")
        || has("network is unreachable")
        || has("host is down")
    {
        let why = last_line(stderr)
            .rsplit(": ")
            .next()
            .unwrap_or("no answer")
            .to_string();
        MachineError::Unreachable { host, why }
    } else if code == Some(127)
        || has("raptr: command not found")
        || has("raptr: not found")
        || has("command not found: raptr")
    {
        MachineError::NotInstalled { host }
    } else if code == Some(NOT_RUNNING_EXIT) || has("raptr isn't running") {
        MachineError::NotRunning { host }
    } else {
        let why = match last_line(stderr) {
            "" => match code {
                Some(code) => format!("ssh exited with code {code}"),
                None => "ssh stopped".into(),
            },
            line => line.to_string(),
        };
        MachineError::Closed { host, why }
    }
}

fn last_line(text: &str) -> &str {
    text.lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
}

// The ssh command ---------------------------------------------------------------------

/// The `ssh` to run: `RAPTR_SSH` if it's set (another ssh, or a wrapper), else `ssh`.
fn ssh_program() -> OsString {
    #[cfg(test)]
    if let Some(ssh) = tests::FAKE_SSH.with(|f| f.borrow().clone()) {
        return ssh;
    }
    std::env::var_os("RAPTR_SSH")
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "ssh".into())
}

/// The arguments for `ssh` to run `remote` (one shell command line) on `target`.
/// Never asks for anything: no password prompt (keys and agent only) and a new host's
/// key is accepted the first time, like answering "yes", but a changed one never is.
pub fn ssh_args(target: &SshTarget, remote: &str) -> Vec<OsString> {
    let mut args: Vec<OsString> = [
        "-T",
        "-o",
        "BatchMode=yes",
        "-o",
        "ConnectTimeout=10",
        "-o",
        "ServerAliveInterval=15",
        "-o",
        "StrictHostKeyChecking=accept-new",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    if let Some(port) = target.port {
        args.push("-p".into());
        args.push(port.to_string().into());
    }
    if let Some(user) = &target.user {
        args.push("-l".into());
        args.push(user.into());
    }
    if let Some(identity) = &target.identity {
        args.push("-i".into());
        args.push(identity.into());
    }
    args.push(target.host.clone().into());
    args.push("--".into());
    args.push(remote.into());
    args
}

/// `ssh` set up to run `remote` on `target`, for blocking code.
pub fn ssh_command(
    target: &SshTarget,
    remote: &str,
) -> Result<std::process::Command, MachineError> {
    check(target).map_err(|e| MachineError::Invalid(e.to_string()))?;
    let mut command = std::process::Command::new(ssh_program());
    command.args(ssh_args(target, remote));
    // No console window flashing up from the desktop app.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    Ok(command)
}

fn spawn_error(e: &std::io::Error) -> MachineError {
    if e.kind() == std::io::ErrorKind::NotFound {
        MachineError::NoSsh
    } else {
        MachineError::Closed {
            host: String::new(),
            why: format!("couldn't run ssh: {e}"),
        }
    }
}

/// How much of ssh's stderr is kept to explain a failure.
const STDERR_KEEP: usize = 16 * 1024;

fn keep_tail(text: &mut String) {
    if text.len() > STDERR_KEEP {
        let mut cut = text.len() - STDERR_KEEP;
        while !text.is_char_boundary(cut) {
            cut += 1;
        }
        text.drain(..cut);
    }
}

// The async transport -----------------------------------------------------------------

/// Writes lines to the remote end (the proxy's stdin). Dropping it closes the
/// connection's sending side, which ends the session.
pub struct LineWriter {
    stdin: tokio::process::ChildStdin,
}

impl LineWriter {
    /// Sends one line (a newline is added).
    pub async fn send(&mut self, line: &str) -> std::io::Result<()> {
        let mut bytes = Vec::with_capacity(line.len() + 1);
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(b'\n');
        self.stdin.write_all(&bytes).await?;
        self.stdin.flush().await
    }

    /// Sends a JSON value as one line.
    pub async fn send_json(&mut self, value: &Value) -> std::io::Result<()> {
        self.send(&value.to_string()).await
    }
}

/// The longest line read from a machine, as the control socket allows (a bigger one
/// ends the connection rather than fill memory).
pub const MAX_LINE: u64 = 32 * 1024 * 1024;

/// Reads lines from the remote end. It owns the `ssh` process: dropping it ends it.
pub struct LineReader {
    host: String,
    reader: BufReader<tokio::process::ChildStdout>,
    buf: Vec<u8>,
    child: tokio::process::Child,
    stderr: Arc<Mutex<String>>,
}

/// One line of at most `max` bytes from `reader`, without its newline: `Ok(None)` at
/// the end, an error for a longer line.
async fn read_capped(
    reader: &mut (impl tokio::io::AsyncBufRead + Unpin),
    buf: &mut Vec<u8>,
    max: u64,
) -> std::io::Result<Option<String>> {
    buf.clear();
    let n = reader.take(max).read_until(b'\n', buf).await?;
    if n == 0 {
        return Ok(None);
    }
    if buf.last() == Some(&b'\n') {
        buf.pop();
        if buf.last() == Some(&b'\r') {
            buf.pop();
        }
    } else if n as u64 >= max {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "a line was too long",
        ));
    }
    Ok(Some(String::from_utf8_lossy(buf).into_owned()))
}

impl LineReader {
    /// The next line, or once the connection has ended, why.
    pub async fn next_line(&mut self) -> Result<String, MachineError> {
        match read_capped(&mut self.reader, &mut self.buf, MAX_LINE).await {
            Ok(Some(line)) => Ok(line),
            Ok(None) => Err(self.failure().await),
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                let _ = self.child.start_kill();
                Err(MachineError::Closed {
                    host: self.host.clone(),
                    why: format!("it sent a line over {} MiB", MAX_LINE / (1024 * 1024)),
                })
            }
            Err(_) => Err(self.failure().await),
        }
    }

    /// Why the connection ended (waits briefly for ssh to exit).
    async fn failure(&mut self) -> MachineError {
        let code = match tokio::time::timeout(Duration::from_secs(5), self.child.wait()).await {
            Ok(Ok(status)) => status.code(),
            _ => {
                let _ = self.child.start_kill();
                None
            }
        };
        // Let the stderr reader catch up with what ssh wrote last.
        tokio::time::sleep(Duration::from_millis(50)).await;
        let stderr = self.stderr.lock().map(|s| s.clone()).unwrap_or_default();
        classify(&self.host, &stderr, code)
    }

    /// What ssh has written to stderr so far.
    pub fn stderr(&self) -> String {
        self.stderr.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

/// A connection to a machine's engine through `raptr proxy`.
pub struct Connection {
    pub writer: LineWriter,
    pub reader: LineReader,
}

impl Connection {
    /// Its writer and reader, to use from separate tasks.
    pub fn split(self) -> (LineWriter, LineReader) {
        (self.writer, self.reader)
    }
}

fn spawn_async(
    target: &SshTarget,
    remote: &str,
    stdin: bool,
) -> Result<tokio::process::Child, MachineError> {
    let mut command = tokio::process::Command::from(ssh_command(target, remote)?);
    command
        .stdin(if stdin { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command.spawn().map_err(|e| spawn_error(&e))
}

/// Collects a child's stderr (its last part) as it comes.
fn capture_stderr(stderr: Option<tokio::process::ChildStderr>) -> Arc<Mutex<String>> {
    let text = Arc::new(Mutex::new(String::new()));
    if let Some(mut stderr) = stderr {
        let text = text.clone();
        tokio::spawn(async move {
            let mut buf = [0u8; 4096];
            while let Ok(n) = stderr.read(&mut buf).await {
                if n == 0 {
                    break;
                }
                if let Ok(mut t) = text.lock() {
                    t.push_str(&String::from_utf8_lossy(&buf[..n]));
                    keep_tail(&mut t);
                }
            }
        });
    }
    text
}

/// Opens `ssh … raptr proxy` to `target` (with `start`, `raptr proxy --start`, which
/// starts Raptr there first if it isn't running). Nothing is sent yet: a failure to
/// sign in shows up as the reader's first error. Must run inside a Tokio runtime.
pub fn open(target: &SshTarget, start: bool) -> Result<Connection, MachineError> {
    let mut child = spawn_async(target, &proxy_command(start), true)?;
    let stdin = child.stdin.take().expect("stdin is piped");
    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = capture_stderr(child.stderr.take());
    Ok(Connection {
        writer: LineWriter { stdin },
        reader: LineReader {
            host: target.host.clone(),
            reader: BufReader::new(stdout),
            buf: Vec::new(),
            child,
            stderr,
        },
    })
}

/// How long the first answer (`hello`) may take, SSH sign-in included.
pub const HELLO_TIMEOUT: Duration = Duration::from_secs(30);

/// [`open`], then says `hello` (as `client`, e.g. `"mcp"`, when given) and returns the
/// connection and `hello`'s result. Events and other lines before the answer are skipped.
pub async fn connect(
    target: &SshTarget,
    start: bool,
    client: Option<&str>,
) -> Result<(Connection, Value), MachineError> {
    let mut connection = open(target, start)?;
    let mut params = json!({});
    if let Some(client) = client {
        params["client"] = json!(client);
    }
    let hello = json!({ "jsonrpc": "2.0", "id": 0, "method": "hello", "params": params });
    let host = target.host.clone();
    let answer = tokio::time::timeout(HELLO_TIMEOUT, async {
        if connection.writer.send_json(&hello).await.is_err() {
            return Err(connection.reader.failure().await);
        }
        loop {
            let line = connection.reader.next_line().await?;
            let Ok(reply) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if reply.get("id") != Some(&json!(0)) {
                continue;
            }
            if let Some(error) = reply.get("error") {
                let why = error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("it refused hello")
                    .to_string();
                return Err(MachineError::Closed {
                    host: host.clone(),
                    why,
                });
            }
            return Ok(reply.get("result").cloned().unwrap_or(Value::Null));
        }
    })
    .await
    .map_err(|_| MachineError::Timeout {
        host: target.host.clone(),
    })??;
    Ok((connection, answer))
}

/// How many of a command's last lines [`run`] returns.
const RUN_KEEP: usize = 40;

/// What [`run`] saw.
#[derive(Debug, Clone)]
pub struct RunOutcome {
    /// The command's exit code (ssh's own, 255, when SSH itself failed).
    pub code: Option<i32>,
    /// Its last lines (stdout and stderr together).
    pub output: Vec<String>,
    /// What went wrong, when it didn't exit with 0.
    pub error: Option<MachineError>,
}

/// Runs `remote` (a shell command line) on `target`, calling `on_line` with each line it
/// prints (stdout and stderr), and gives up after `limit`.
pub async fn run(
    target: &SshTarget,
    remote: &str,
    limit: Duration,
    mut on_line: impl FnMut(&str) + Send,
) -> Result<RunOutcome, MachineError> {
    let mut child = spawn_async(target, remote, false)?;
    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = child.stderr.take().expect("stderr is piped");
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(bool, String)>();
    for (is_err, reader) in [
        (
            false,
            Box::new(stdout) as Box<dyn tokio::io::AsyncRead + Send + Unpin>,
        ),
        (true, Box::new(stderr)),
    ] {
        let tx = tx.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if tx.send((is_err, line)).is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);
    let mut tail: VecDeque<String> = VecDeque::new();
    let mut stderr_text = String::new();
    let host = target.host.clone();
    let finished = tokio::time::timeout(limit, async {
        while let Some((is_err, line)) = rx.recv().await {
            on_line(&line);
            if is_err {
                stderr_text.push_str(&line);
                stderr_text.push('\n');
                keep_tail(&mut stderr_text);
            }
            if tail.len() == RUN_KEEP {
                tail.pop_front();
            }
            tail.push_back(line);
        }
        child.wait().await.ok().and_then(|s| s.code())
    })
    .await;
    let code = match finished {
        Ok(code) => code,
        Err(_) => {
            let _ = child.start_kill();
            return Ok(RunOutcome {
                code: None,
                output: tail.into(),
                error: Some(MachineError::Timeout { host }),
            });
        }
    };
    let error = (code != Some(0)).then(|| classify(&host, &stderr_text, code));
    Ok(RunOutcome {
        code,
        output: tail.into(),
        error,
    })
}

// The blocking transport ---------------------------------------------------------------

/// `ssh … raptr proxy` for blocking code: lines are read on a thread, so a read can
/// time out.
pub struct BlockingProxy {
    host: String,
    child: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
    lines: std::sync::mpsc::Receiver<String>,
    stderr: Arc<Mutex<String>>,
}

/// Why [`BlockingProxy::recv`] got no line.
#[derive(Debug)]
pub enum RecvError {
    Timeout,
    /// The connection ended.
    Closed(MachineError),
}

impl BlockingProxy {
    /// Starts `ssh … raptr proxy` (with `start`, `--start`).
    pub fn open(target: &SshTarget, start: bool) -> Result<BlockingProxy, MachineError> {
        let mut command = ssh_command(target, &proxy_command(start))?;
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|e| spawn_error(&e))?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("stdout is piped");
        let mut stderr_pipe = child.stderr.take().expect("stderr is piped");
        let (tx, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            use std::io::{BufRead as _, Read as _};
            let mut reader = std::io::BufReader::new(stdout);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                // As the async reader: a line over MAX_LINE ends the connection.
                match (&mut reader).take(MAX_LINE).read_until(b'\n', &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) if n as u64 >= MAX_LINE && buf.last() != Some(&b'\n') => break,
                    Ok(_) => {}
                }
                while matches!(buf.last(), Some(b'\n' | b'\r')) {
                    buf.pop();
                }
                if tx.send(String::from_utf8_lossy(&buf).into_owned()).is_err() {
                    break;
                }
            }
        });
        let stderr = Arc::new(Mutex::new(String::new()));
        let sink = stderr.clone();
        std::thread::spawn(move || {
            use std::io::Read as _;
            let mut buf = [0u8; 4096];
            while let Ok(n) = stderr_pipe.read(&mut buf) {
                if n == 0 {
                    break;
                }
                if let Ok(mut t) = sink.lock() {
                    t.push_str(&String::from_utf8_lossy(&buf[..n]));
                    keep_tail(&mut t);
                }
            }
        });
        Ok(BlockingProxy {
            host: target.host.clone(),
            child,
            stdin,
            lines,
            stderr,
        })
    }

    /// Sends one line (a newline is added).
    pub fn send(&mut self, line: &str) -> std::io::Result<()> {
        use std::io::Write as _;
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| std::io::Error::other("closed"))?;
        stdin.write_all(line.as_bytes())?;
        stdin.write_all(b"\n")?;
        stdin.flush()
    }

    /// The next line, waiting at most `timeout`.
    pub fn recv(&mut self, timeout: Duration) -> Result<String, RecvError> {
        match self.lines.recv_timeout(timeout) {
            Ok(line) => Ok(line),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(RecvError::Timeout),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                Err(RecvError::Closed(self.failure()))
            }
        }
    }

    /// Why the connection ended.
    pub fn failure(&mut self) -> MachineError {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let code = loop {
            match self.child.try_wait() {
                Ok(Some(status)) => break status.code(),
                Ok(None) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => {
                    let _ = self.child.kill();
                    break None;
                }
            }
        };
        std::thread::sleep(Duration::from_millis(50));
        let stderr = self.stderr.lock().map(|s| s.clone()).unwrap_or_default();
        classify(&self.host, &stderr, code)
    }
}

impl Drop for BlockingProxy {
    fn drop(&mut self) {
        // Closing stdin ends the proxy there; kill in case ssh hangs on.
        drop(self.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests;

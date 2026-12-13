//! `raptr proxy`: joins stdin and stdout to this machine's control endpoint, byte for
//! byte, so `ssh box raptr proxy` is a full protocol connection (the same
//! line-delimited JSON-RPC as the local socket). The desktop app, `raptr --machine` and
//! `raptr mcp --machine` reach other machines through it.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use raptr_core::integrations::control::{self, ControlError};
use raptr_core::integrations::machines::NOT_RUNNING_EXIT;
use raptr_core::storage::paths::Paths;

/// What `raptr proxy` says when nothing serves the data folder (and exits with 3).
pub(crate) const NOT_RUNNING: &str = "Raptr isn't running on this machine. Start it with `raptr serve` (or `systemctl --user start raptr`).";

/// How long `--start` waits for the engine to answer.
const START_WAIT: Duration = Duration::from_secs(15);

/// Runs the proxy until either side closes; returns the exit code.
pub(crate) fn proxy(paths: &Paths, args: &[String]) -> i32 {
    let start = args.iter().any(|a| a == "--start");
    let opened = match control::open_raw(paths) {
        Err(ControlError::NotRunning(_)) if start => start_engine(paths),
        other => other,
    };
    let (stream, token) = match opened {
        Ok(opened) => opened,
        Err(ControlError::NotRunning(_)) => {
            eprintln!("{NOT_RUNNING}");
            return NOT_RUNNING_EXIT;
        }
        Err(e) => {
            eprintln!("raptr proxy: {e}");
            return 1;
        }
    };
    match pipe(stream, token) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("raptr proxy: {e}");
            1
        }
    }
}

/// Starts the engine (its service when it has one, else `raptr serve` in the
/// background) and waits for it to answer.
fn start_engine(paths: &Paths) -> Result<(control::RawStream, Option<String>), ControlError> {
    let how = start_service().map_or_else(|| spawn_serve(paths).map(|()| "raptr serve"), Ok);
    let how = how.map_err(|e| ControlError::Io(format!("couldn't start Raptr: {e}")))?;
    eprintln!("Starting Raptr ({how})…");
    let deadline = Instant::now() + START_WAIT;
    loop {
        std::thread::sleep(Duration::from_millis(250));
        match control::open_raw(paths) {
            Err(ControlError::NotRunning(_)) if Instant::now() < deadline => {}
            other => return other,
        }
    }
}

/// Starts the service install.sh --service set up, if there is one and the data folder
/// is the default one (the service serves that). Says which.
fn start_service() -> Option<&'static str> {
    if std::env::var_os("RAPTR_HOME").is_some() {
        return None;
    }
    let quiet = |command: &mut Command| {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    if cfg!(target_os = "linux")
        && quiet(Command::new("systemctl").args(["--user", "cat", "raptr.service"]))
        && quiet(Command::new("systemctl").args(["--user", "start", "raptr.service"]))
    {
        return Some("systemctl --user start raptr");
    }
    if cfg!(target_os = "macos") {
        let plist = std::env::var_os("HOME").map(|h| {
            std::path::PathBuf::from(h).join("Library/LaunchAgents/dev.raptr.serve.plist")
        })?;
        if plist.is_file() {
            let uid = Command::new("id").arg("-u").output().ok()?;
            let uid = String::from_utf8_lossy(&uid.stdout).trim().to_string();
            for domain in [format!("gui/{uid}"), format!("user/{uid}")] {
                let service = format!("{domain}/dev.raptr.serve");
                if quiet(Command::new("launchctl").args(["kickstart", &service])) {
                    return Some("launchctl kickstart dev.raptr.serve");
                }
                if quiet(
                    Command::new("launchctl")
                        .args(["bootstrap", &domain])
                        .arg(&plist),
                ) {
                    return Some("launchctl bootstrap dev.raptr.serve");
                }
            }
        }
    }
    None
}

/// `raptr serve` in the background, detached, logging to `<data>/logs/serve.log`.
pub(crate) fn spawn_serve(paths: &Paths) -> std::io::Result<()> {
    let logs = paths.logs();
    std::fs::create_dir_all(&logs)?;
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(logs.join("serve.log"))?;
    let mut command = Command::new(std::env::current_exe()?);
    command
        .arg("serve")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    crate::commands::serve::detach(&mut command);
    command.spawn().map(|_| ())
}

/// Copies stdin to the endpoint and the endpoint to stdout until either closes. On
/// Windows it first says hello with the endpoint's token, so the client never needs it.
fn pipe(stream: control::RawStream, token: Option<String>) -> std::io::Result<()> {
    let mut from_engine = stream.try_clone()?;
    let mut to_engine = stream;
    if let Some(token) = token {
        let hello = serde_json::json!({
            "jsonrpc": "2.0", "id": "raptr-proxy", "method": "hello", "params": { "token": token },
        });
        to_engine.write_all(format!("{hello}\n").as_bytes())?;
        // Its answer is ours, not the client's: read it byte by byte, up to its newline.
        let mut byte = [0u8; 1];
        loop {
            if from_engine.read(&mut byte)? == 0 || byte[0] == b'\n' {
                break;
            }
        }
    }
    let out = std::thread::spawn(move || {
        let _ = copy(&mut from_engine, &mut std::io::stdout());
        // The engine closed: so do we, whatever stdin is doing.
        std::process::exit(0);
    });
    copy(&mut std::io::stdin(), &mut to_engine)?;
    // The client is done sending: tell the engine, which answers what it already has
    // and then closes, ending the copy above.
    to_engine.shutdown(std::net::Shutdown::Write)?;
    let _ = out.join();
    Ok(())
}

/// Copies until end of input, flushing after every read so nothing waits in a buffer.
fn copy(from: &mut impl Read, to: &mut impl Write) -> std::io::Result<()> {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match from.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        to.write_all(&buf[..n])?;
        to.flush()?;
    }
}

//! `raptr update`: the `raptr` command updates itself from the newest release (for
//! headless machines; the desktop app updates itself), then restarts its service.

use anyhow::{Result, bail};
use raptr_core::integrations::control::Client;
use raptr_core::integrations::release;
use raptr_core::protocol::is_newer;
use raptr_core::storage::paths::Paths;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(crate) fn update(paths: &Paths, args: &[String]) -> Result<()> {
    let check_only = args.iter().any(|a| a == "--check");
    let exe = std::env::current_exe()?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let current = env!("CARGO_PKG_VERSION");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let http = release::http()?;
    let latest = runtime.block_on(release::latest(&http))?;
    if !is_newer(&latest.version, current) {
        println!("raptr {current} is the newest version.");
        return Ok(());
    }
    if check_only {
        println!(
            "raptr {} is out (you have {current}). Update with `raptr update`.",
            latest.version
        );
        return Ok(());
    }
    if release::bundled_with_app(&exe) {
        bail!("This raptr comes with the Raptr app: update the app instead.");
    }
    println!("Downloading raptr {}…", latest.version);
    let binary = runtime.block_on(release::download(&http, &latest))?;
    release::replace_exe(&exe, &binary)?;
    println!("Updated {} to {}.", exe.display(), latest.version);
    restart_service();
    restart_engine(paths, &latest.version);
    Ok(())
}

/// After the service restarted (or when there's none): an engine still running the
/// old version, `raptr serve` started by hand or by `raptr proxy --start`, is asked to
/// stop and started again from the new binary. The Raptr app's own engine is left
/// alone (the app updates itself).
fn restart_engine(paths: &Paths, version: &str) {
    // A service that was just restarted takes a moment to answer.
    let Some(client) = connect_within(paths, Duration::from_secs(5)) else {
        return;
    };
    let hello = &client.hello;
    if hello["window"] == true || hello["version"].as_str() == Some(version) {
        return;
    }
    let pid = hello["pid"].as_u64().unwrap_or(0);
    drop(client);
    if pid == 0 || !stop_process(pid) {
        println!(
            "Raptr is still running the old version: restart `raptr serve` to use the new one."
        );
        return;
    }
    // Wait for it to save its servers and let go of the data folder.
    let until = Instant::now() + Duration::from_secs(60);
    while Client::connect(paths).is_ok() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(250));
    }
    if Client::connect(paths).is_ok() {
        println!("Raptr didn't stop in time: restart `raptr serve` to use the new version.");
        return;
    }
    match crate::commands::proxy::spawn_serve(paths) {
        Ok(()) if connect_within(paths, Duration::from_secs(15)).is_some() => {
            println!("Restarted raptr serve on the new version.");
        }
        _ => println!("Raptr stopped but didn't start again: run `raptr serve`."),
    }
}

/// The engine's connection, if one answers within `wait`.
fn connect_within(paths: &Paths, wait: Duration) -> Option<Client> {
    let until = Instant::now() + wait;
    loop {
        if let Ok(client) = Client::connect(paths) {
            return Some(client);
        }
        if Instant::now() >= until {
            return None;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Asks a process to stop (SIGTERM: `raptr serve` stops its servers first).
fn stop_process(pid: u64) -> bool {
    cfg!(unix) && quiet(Command::new("kill").args(["-TERM", &pid.to_string()]))
}

fn quiet(command: &mut Command) -> bool {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Restarts the service install.sh set up, if it's running, so the new version takes
/// over. Otherwise says how.
fn restart_service() {
    if cfg!(target_os = "linux")
        && quiet(Command::new("systemctl").args([
            "--user",
            "is-active",
            "--quiet",
            "raptr.service",
        ]))
    {
        if quiet(Command::new("systemctl").args(["--user", "restart", "raptr.service"])) {
            println!("Restarted the raptr service.");
        } else {
            println!("Restart the service to use it: systemctl --user restart raptr");
        }
        return;
    }
    if cfg!(target_os = "macos")
        && let Ok(uid) = Command::new("id").arg("-u").output()
    {
        let uid = String::from_utf8_lossy(&uid.stdout).trim().to_string();
        for domain in [format!("gui/{uid}"), format!("user/{uid}")] {
            let service = format!("{domain}/dev.raptr.serve");
            if quiet(Command::new("launchctl").args(["print", &service])) {
                if quiet(Command::new("launchctl").args(["kickstart", "-k", &service])) {
                    println!("Restarted the raptr service.");
                } else {
                    println!("Restart the service to use it: launchctl kickstart -k {service}");
                }
                return;
            }
        }
    }
    println!("If `raptr serve` is running, restart it to use the new version.");
}

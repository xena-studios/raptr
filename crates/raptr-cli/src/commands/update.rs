//! `raptr update`: the `raptr` command updates itself from the newest release (for
//! headless machines; the desktop app updates itself), then restarts its service.

use anyhow::{Result, bail};
use raptr_core::integrations::release;
use raptr_core::protocol::is_newer;
use std::process::{Command, Stdio};

pub(crate) fn update(args: &[String]) -> Result<()> {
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
    Ok(())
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

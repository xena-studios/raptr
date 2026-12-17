//! Raptr's doctor: checks that explain common problems and how to fix them. Nothing
//! here changes anything.

use std::future::Future;

use crate::{Core, ServerState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    Warn,
    Fail,
}

#[derive(Debug, Clone)]
pub struct Check {
    pub title: String,
    pub status: Status,
    pub detail: String,
    /// What to do about it, when it isn't OK.
    pub fix: Option<String>,
}

fn check(title: &str, status: Status, detail: impl Into<String>, fix: Option<&str>) -> Check {
    Check {
        title: title.into(),
        status,
        detail: detail.into(),
        fix: fix.map(str::to_string),
    }
}

impl Core {
    /// Runs every check. Takes a few seconds (it asks Docker and the router).
    pub fn doctor(&self) -> impl Future<Output = Vec<Check>> + 'static {
        let core = self.clone();
        self.spawn(async move {
            let mut checks = Vec::new();
            let paths = core.paths().clone();

            // The data folder can be written to.
            let probe = paths.root().join(".doctor-probe");
            let writable = std::fs::create_dir_all(paths.root()).is_ok()
                && std::fs::write(&probe, b"ok").is_ok()
                && std::fs::remove_file(&probe).is_ok();
            checks.push(if writable {
                check("Data folder", Status::Ok, paths.root().display().to_string(), None)
            } else {
                check(
                    "Data folder",
                    Status::Fail,
                    format!("{} can't be written to.", paths.root().display()),
                    Some("Check the folder's permissions, or that the disk isn't full or read-only."),
                )
            });

            // Each downloaded Java runs.
            let javas: Vec<u32> = std::fs::read_dir(paths.java_runtimes())
                .map(|d| d.flatten().filter_map(|e| e.file_name().to_string_lossy().parse().ok()).collect())
                .unwrap_or_default();
            if javas.is_empty() {
                checks.push(check("Java", Status::Ok, "None downloaded yet. Raptr downloads it when a server needs it.", None));
            }
            for major in javas {
                let Some(java) = crate::runtime::java::installed(&paths, major) else { continue };
                let ran = crate::runtime::backend::helper_command(&java).arg("-version").output().await;
                checks.push(match ran {
                    Ok(out) if out.status.success() => check(&format!("Java {major}"), Status::Ok, "Runs.", None),
                    _ => check(
                        &format!("Java {major}"),
                        Status::Fail,
                        "It's downloaded but doesn't run.",
                        Some("Delete its folder in runtimes/java (Settings → Storage → Data folder); Raptr downloads it again on the next start."),
                    ),
                });
            }

            // Apple Silicon: Intel-only servers need Rosetta.
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            {
                let rosetta = tokio::process::Command::new("/usr/bin/arch")
                    .args(["-x86_64", "/usr/bin/true"])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .await
                    .is_ok_and(|s| s.success());
                checks.push(if rosetta {
                    check("Rosetta", Status::Ok, "Installed: Intel-only servers can run.", None)
                } else {
                    check(
                        "Rosetta",
                        Status::Warn,
                        "Not installed. Terraria's Mac server and SteamCMD are built for Intel Macs and won't run without it.",
                        Some("Run `softwareupdate --install-rosetta` in Terminal."),
                    )
                });
            }

            // Docker (optional).
            checks.push(match core.docker_info().await {
                Ok(info) => check(
                    "Docker",
                    Status::Ok,
                    format!("{} {} is running.", info.name.unwrap_or_else(|| "Docker".into()), info.version),
                    None,
                ),
                Err(_) => check(
                    "Docker",
                    Status::Ok,
                    "Not running. That's fine unless you use Docker servers or Pterodactyl eggs.",
                    None,
                ),
            });

            // Servers: broken installs, and ports another program holds.
            for server in core.servers() {
                let name = server.config.name.clone();
                if server.state == ServerState::InstallFailed {
                    checks.push(check(
                        &name,
                        Status::Fail,
                        server.last_error.clone().unwrap_or_else(|| "The install didn't finish.".into()),
                        Some("Open the server and press INSTALL AGAIN."),
                    ));
                    continue;
                }
                let Some(recipe) = core.recipe(&server.config.recipe) else { continue };
                if server.state.can_kill() {
                    continue;
                }
                for (port, _) in recipe.ports(&server.config.values) {
                    if std::net::TcpListener::bind(("0.0.0.0", port)).is_err() {
                        checks.push(check(
                            &name,
                            Status::Warn,
                            format!("Port {port} is in use by another program, so this server can't start."),
                            Some("Stop the other program, or give this server another port in its Settings."),
                        ));
                    }
                }
            }

            // Database hosts.
            checks.extend(crate::databases::doctor::checks(&core.inner).await);

            // Network.
            checks.push(match crate::integrations::network::lan_ip() {
                Some(ip) => check("Network", Status::Ok, format!("This computer is {ip} on your network."), None),
                None => check(
                    "Network",
                    Status::Warn,
                    "No network connection found.",
                    Some("Connect to Wi-Fi or Ethernet so players can join."),
                ),
            });
            checks.push(match crate::integrations::network::router_info().await {
                Ok(info) if info.behind_cgnat => check(
                    "Router",
                    Status::Warn,
                    format!("Your internet provider shares your address ({}) with others (CGNAT).", info.external_ip),
                    Some("Players outside your network can't reach you directly. Ask your provider for a public address, or use a tunnel service."),
                ),
                Ok(info) => check("Router", Status::Ok, format!("Answers UPnP. Your internet address is {}.", info.external_ip), None),
                Err(_) => check(
                    "Router",
                    Status::Ok,
                    "Doesn't answer UPnP, so Raptr can't forward ports for you.",
                    None,
                ),
            });
            checks
        })
    }

    /// Sends a test message to the alerts webhook, saying why it couldn't.
    pub fn test_webhook(&self) -> impl Future<Output = crate::Result<()>> + 'static {
        let http = self.inner.http.clone();
        let settings = self.settings();
        self.spawn(async move {
            crate::integrations::alerts::try_send(&http, &settings, "Raptr alerts are working.")
                .await
        })
    }
}

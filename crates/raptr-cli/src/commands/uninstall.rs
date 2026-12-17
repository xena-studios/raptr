//! `raptr uninstall`: removes Raptr from this computer (see
//! [`raptr_core::integrations::uninstall`]). install.sh --uninstall runs it. Two forms
//! are for Raptr itself: `--installer` (the Windows uninstaller: opening at login and
//! the AI tools' entries only) and `--finish` (the Windows app, once it has quit after
//! "Remove Raptr from this computer…": its web view data, and the data folder with
//! `--purge`).

use std::io::{BufRead as _, IsTerminal as _, Write as _};
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use raptr_core::integrations::control::Client;
use raptr_core::integrations::release;
use raptr_core::integrations::uninstall::{self, Options, Places};
use raptr_core::protocol::{UninstallItem, UninstallKind, UninstallPlan, UninstallReport};
use raptr_core::storage::paths::Paths;
use serde_json::json;

use crate::print_json;

pub(crate) const HELP: &str = "\
raptr uninstall [--purge] [--yes]
  Removes Raptr from this computer: stops the engine and its servers, unlinks this
  machine from Raptr Cloud, and removes the raptr service, opening at login, Raptr in
  your AI tools and this raptr command. It shows what it will remove and asks first.

  Your servers, backups and settings stay in the data folder unless you add --purge.

  --purge   also delete the data folder, the folder servers were moved to, and Raptr's
            containers, database volumes and networks (and its images)
  --yes     don't ask (for scripts)
  --json    print what was done as JSON

The Raptr app removes itself from Settings → About → Remove Raptr from this computer.";

/// What the app being open means here.
const APP_OPEN: &str = "The Raptr app is open. Quit it first, or use Settings → About → \
                        Remove Raptr from this computer… in the app.";

pub(crate) fn uninstall(paths: &Paths, args: &[String], json_out: bool) -> Result<()> {
    let has = |name: &str| args.iter().any(|a| a == name);
    for arg in args {
        if !matches!(
            arg.as_str(),
            "--purge" | "--yes" | "-y" | "--installer" | "--finish" | "help" | "--help" | "-h"
        ) {
            bail!("unknown option {arg} (see `raptr uninstall --help`)");
        }
    }
    if has("help") || has("--help") || has("-h") {
        println!("{HELP}");
        return Ok(());
    }
    let purge = has("--purge");
    let mut places = Places::system();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;

    if has("--installer") {
        let options = Options {
            installer: true,
            now: true,
            ..Default::default()
        };
        let report = runtime.block_on(uninstall::run(paths, &places, options, None));
        return finish(report, json_out, false);
    }
    if has("--finish") {
        uninstall::finish_after_app(paths, &places, purge, Duration::from_secs(60));
        return Ok(());
    }

    // This `raptr`, unless it's the one inside the app (the app's own removal takes it).
    let exe = std::env::current_exe()?;
    let exe = exe.canonicalize().unwrap_or(exe);
    if !release::bundled_with_app(&exe) {
        places.command = Some(exe);
    }

    // Who runs the servers now: the app (it removes itself), or `raptr serve`.
    let engine = match Client::connect(paths) {
        Ok(client) if client.hello["window"] == true => bail!(APP_OPEN),
        Ok(client) => Some(client),
        Err(_) if uninstall::in_use(paths) => bail!(
            "Raptr is running here but not answering. Quit the app or stop `raptr serve`, \
             then run `raptr uninstall` again."
        ),
        Err(_) => None,
    };
    let mut plan = uninstall::plan(paths, &places);
    if purge {
        runtime.block_on(uninstall::add_containers(paths, &mut plan));
    }
    if engine.is_some() {
        plan.remove.insert(
            0,
            UninstallItem {
                kind: UninstallKind::Servers,
                what: "Stop raptr serve and its servers (they save first)".into(),
                path: None,
                bytes: None,
            },
        );
    }
    if !json_out {
        print!("{}", describe(&plan, purge));
    }
    if !has("--yes") && !has("-y") {
        let question = if purge {
            "Remove Raptr and delete all of its data? [y/N] "
        } else {
            "Remove Raptr? [y/N] "
        };
        if !ask(question)? {
            println!("Nothing was removed.");
            return Ok(());
        }
    }

    if let Some(mut client) = engine {
        // Raptr Cloud hears of the unlinking while the engine is still connected.
        if client
            .call("link_status", json!({}))
            .is_ok_and(|s| s["state"] == "linked")
        {
            let _ = client.call("unlink", json!({}));
        }
        let pid = client.hello["pid"].as_u64().unwrap_or(0);
        drop(client);
        stop_engine(paths, &places, pid)?;
    }

    let options = Options {
        delete_data: purge,
        now: true,
        installer: false,
    };
    let report = runtime.block_on(uninstall::run(paths, &places, options, None));
    finish(report, json_out, true)
}

/// Stops `raptr serve`: through its service, else by asking it to (SIGTERM), and waits
/// for it to save its servers and let go of the data folder.
fn stop_engine(paths: &Paths, places: &Places, pid: u64) -> Result<()> {
    println!("Stopping Raptr and its servers…");
    uninstall::stop_service(places);
    if Client::connect(paths).is_ok() && pid != 0 && cfg!(unix) {
        let _ = std::process::Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .status();
    }
    let until = Instant::now() + Duration::from_secs(150);
    while Client::connect(paths).is_ok() || uninstall::in_use(paths) {
        if Instant::now() > until {
            bail!(
                "Raptr didn't stop in time, so nothing was removed. Stop `raptr serve` (Ctrl-C \
                 in its terminal), then run `raptr uninstall` again."
            );
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(())
}

fn describe(plan: &UninstallPlan, purge: bool) -> String {
    let mut out = String::new();
    let line = |out: &mut String, item: &UninstallItem| {
        out.push_str(&format!("  - {}", item.what));
        if let Some(bytes) = item.bytes {
            out.push_str(&format!(" ({})", size(bytes)));
        }
        out.push('\n');
        if let Some(path) = &item.path {
            out.push_str(&format!("      {path}\n"));
        }
    };
    if plan.remove.is_empty() {
        out.push_str("Raptr has nothing else set up on this computer.\n");
    } else {
        out.push_str("This removes Raptr from this computer:\n");
        for item in &plan.remove {
            line(&mut out, item);
        }
    }
    if !plan.data.is_empty() {
        if purge {
            out.push_str("\nAnd DELETES for good, with every server, world and backup in them:\n");
        } else {
            out.push_str(
                "\nYour servers, backups and settings stay (raptr uninstall --purge deletes them):\n",
            );
        }
        for item in &plan.data {
            line(&mut out, item);
        }
    }
    out.push('\n');
    out
}

fn finish(report: UninstallReport, json_out: bool, app_hint: bool) -> Result<()> {
    if json_out {
        return print_json(&serde_json::to_value(&report)?);
    }
    for step in &report.steps {
        match &step.error {
            None => println!("  done    {}", step.what),
            Some(e) => println!("  FAILED  {}: {e}", step.what),
        }
    }
    if report.steps.is_empty() {
        println!("Nothing to remove.");
    }
    if !report.kept.is_empty() {
        println!("\nYour servers, backups and settings are still in:");
        for folder in &report.kept {
            println!("  {folder}");
        }
        println!("Delete those folders to remove them too.");
    }
    for note in &report.notes {
        println!("\nNote: {note}");
    }
    if app_hint && raptr_core::integrations::tools::desktop_app().is_some() {
        println!("\nThe Raptr app is still installed. {}", report.app);
    }
    if report.steps.iter().any(|s| !s.ok) {
        bail!("some things couldn't be removed (above)");
    }
    Ok(())
}

fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} bytes")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// A yes or no: on the terminal, or on /dev/tty when the input is a pipe (`curl … | sh`).
/// With neither, no (and how to say yes without one).
fn ask(question: &str) -> Result<bool> {
    let mut answer = String::new();
    if std::io::stdin().is_terminal() {
        print!("{question}");
        std::io::stdout().flush()?;
        std::io::stdin().lock().read_line(&mut answer)?;
    } else {
        #[cfg(unix)]
        let tty = std::fs::File::open("/dev/tty").ok();
        #[cfg(not(unix))]
        let tty: Option<std::fs::File> = None;
        let Some(tty) = tty else {
            bail!("No terminal to ask on. Run it again with --yes to remove Raptr.");
        };
        print!("{question}");
        std::io::stdout().flush()?;
        std::io::BufReader::new(tty).read_line(&mut answer)?;
    }
    Ok(matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_plainly() {
        assert_eq!(size(512), "512 bytes");
        assert_eq!(size(1_500_000), "1.5 MB");
        assert_eq!(size(12_300_000_000), "12.3 GB");
    }

    #[test]
    fn the_plan_says_what_stays_and_what_goes() {
        let plan = UninstallPlan {
            remove: vec![UninstallItem {
                kind: UninstallKind::Service,
                what: "The raptr service".into(),
                path: Some("/home/a/.config/systemd/user/raptr.service".into()),
                bytes: None,
            }],
            data: vec![UninstallItem {
                kind: UninstallKind::DataFolder,
                what: "The data folder".into(),
                path: Some("/home/a/.local/share/raptr".into()),
                bytes: Some(2_000_000),
            }],
            data_bytes: 2_000_000,
            app: String::new(),
        };
        let kept = describe(&plan, false);
        assert!(kept.contains("raptr.service"), "{kept}");
        assert!(kept.contains("stay"), "{kept}");
        assert!(kept.contains("2.0 MB"), "{kept}");
        assert!(describe(&plan, true).contains("DELETES"));
    }
}

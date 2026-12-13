//! `raptr link`, `raptr link status` and `raptr unlink`: this machine and Raptr Cloud.
//! Linking goes through the running engine (the app or `raptr serve`), which keeps the
//! connection; without one, `status` and `unlink` work on `<data>/link.toml` itself.

use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use raptr_core::integrations::control::{Client, ControlError};
use raptr_core::integrations::link::file;
use raptr_core::storage::paths::Paths;
use serde_json::{Value, json};

use crate::{flag, print_json};

pub(crate) const HELP: &str = "\
raptr link [--cloud <url>] [--name <name>]
                                  Link this machine to Raptr Cloud: shows a code to enter
                                  in the Raptr app (Add a machine, With a code)
raptr link status                 Whether it's linked, and connected
raptr unlink                      Forget the link (Raptr Cloud is told when connected)";

/// The running engine, if there is one.
fn owner(paths: &Paths) -> Result<Option<Client>> {
    match Client::connect(paths) {
        Ok(client) => Ok(Some(client)),
        Err(ControlError::NotRunning(_)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn link(paths: &Paths, args: &[String], json_out: bool) -> Result<()> {
    match args.first().map(String::as_str) {
        Some("status") => status(paths, json_out),
        Some("help" | "--help" | "-h") => {
            println!("{HELP}");
            Ok(())
        }
        Some(other) if !other.starts_with("--") => {
            bail!("no `raptr link {other}`; see `raptr link help`")
        }
        _ => pair(paths, args, json_out),
    }
}

fn pair(paths: &Paths, args: &[String], json_out: bool) -> Result<()> {
    let Some(mut client) = owner(paths)? else {
        bail!(
            "Raptr isn't running here. Start it first (`raptr serve`, or open the app): it keeps the link to Raptr Cloud."
        );
    };
    let started = client.call(
        "link_start",
        json!({ "cloud_url": flag(args, "--cloud"), "name": flag(args, "--name") }),
    )?;
    if json_out {
        return print_json(&started);
    }
    let code = started["code"].as_str().unwrap_or("");
    println!("To link this machine, enter this code in the Raptr app");
    println!("(Add a machine, then With a code from Raptr Cloud):\n");
    println!("    {code}\n");
    if let Some(url) = started["url"].as_str().filter(|u| !u.is_empty()) {
        println!("Or open {url}");
    }
    println!(
        "The code works for 10 minutes. Waiting for it… (Ctrl-C stops waiting here; linking carries on.)"
    );
    let deadline = Instant::now() + Duration::from_secs(11 * 60);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_secs(2));
        let status = client.call("link_status", json!({}))?;
        match status["state"].as_str() {
            Some("linked") => {
                println!(
                    "\nLinked to Raptr Cloud as {}.",
                    status["machine_id"].as_str().unwrap_or("this machine")
                );
                return Ok(());
            }
            Some("pairing") => {}
            _ => bail!(
                "{}",
                status["error"]
                    .as_str()
                    .unwrap_or("Linking stopped. Run `raptr link` again.")
            ),
        }
    }
    bail!("The code expired. Run `raptr link` again.")
}

fn status(paths: &Paths, json_out: bool) -> Result<()> {
    let status = match owner(paths)? {
        Some(mut client) => client.call("link_status", json!({}))?,
        None => match file::load(paths)? {
            Some(link) => json!({
                "state": "linked",
                "cloud_url": link.cloud_url,
                "machine_id": link.machine_id,
                "connection": "offline",
                "sessions": 0,
                "error": "Raptr isn't running here",
            }),
            None => json!({ "state": "not_linked", "sessions": 0 }),
        },
    };
    if json_out {
        return print_json(&status);
    }
    print!("{}", describe(&status));
    Ok(())
}

fn describe(status: &Value) -> String {
    let text = |key: &str| status[key].as_str().unwrap_or("");
    let mut out = match text("state") {
        "linked" => format!(
            "Linked to {} as {}: {}{}.\n",
            text("cloud_url"),
            text("machine_id"),
            match text("connection") {
                "off" => "the connection is off (Settings, Raptr Cloud)",
                "" => "offline",
                other => other,
            },
            match status["sessions"].as_u64() {
                Some(0) | None => String::new(),
                Some(1) => ", 1 session open".into(),
                Some(n) => format!(", {n} sessions open"),
            }
        ),
        "pairing" => format!(
            "Linking: enter {} in the Raptr app (until the code expires).\n",
            text("code")
        ),
        _ => "Not linked to Raptr Cloud. Link it with `raptr link`.\n".into(),
    };
    if let Some(error) = status["error"].as_str().filter(|e| !e.is_empty()) {
        out.push_str(&format!("Last problem: {error}\n"));
    }
    out
}

pub(crate) fn unlink(paths: &Paths) -> Result<()> {
    match owner(paths)? {
        Some(mut client) => {
            let before = client.call("link_status", json!({}))?;
            if before["state"] != "linked" {
                println!("This machine isn't linked to Raptr Cloud.");
                return Ok(());
            }
            client.call("unlink", json!({}))?;
            if before["connection"] == "connected" {
                println!("Unlinked from Raptr Cloud.");
            } else {
                println!(
                    "Unlinked here. Raptr Cloud wasn't connected, so remove this machine in the app too."
                );
            }
        }
        None => {
            if !paths.root().join(file::FILE).exists() {
                println!("This machine isn't linked to Raptr Cloud.");
                return Ok(());
            }
            file::remove(paths)?;
            println!(
                "Unlinked here. Raptr isn't running, so remove this machine in the Raptr app too."
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_read_plainly() {
        assert_eq!(
            describe(&json!({ "state": "not_linked" })),
            "Not linked to Raptr Cloud. Link it with `raptr link`.\n"
        );
        assert_eq!(
            describe(&json!({
                "state": "linked",
                "cloud_url": "https://api.raptr.dev",
                "machine_id": "mch_1",
                "connection": "connected",
                "sessions": 2,
            })),
            "Linked to https://api.raptr.dev as mch_1: connected, 2 sessions open.\n"
        );
        assert!(
            describe(&json!({ "state": "pairing", "code": "ABCD-EFGH" })).contains("ABCD-EFGH")
        );
        assert!(
            describe(&json!({ "state": "linked", "connection": "offline", "error": "no network" }))
                .contains("Last problem: no network")
        );
    }
}

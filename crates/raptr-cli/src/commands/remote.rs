//! Commands sent to the running app over the control socket (`status`, `start`,
//! `send`, `console`, `list`, `create` while the app is open).

use std::time::Duration;

use anyhow::{Context, Result, bail};
use raptr_core::integrations::control::{Client, ControlError};
use raptr_core::storage::paths::Paths;
use serde_json::{Value, json};

use crate::{DEFAULT_EGG, flag, print_json};

use super::create::set_values;

/// The running app's control client, or `None` when the app isn't running.
pub(crate) fn try_connect(paths: &Paths) -> Result<Option<Client>> {
    match Client::connect(paths) {
        Ok(client) => Ok(Some(client)),
        Err(ControlError::NotRunning(_)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn remote(paths: &Paths, cmd: &str, args: &[String], json_out: bool) -> Result<()> {
    let mut client = Client::connect(paths)?;
    let id = args
        .first()
        .filter(|a| !a.starts_with("--"))
        .context("which server? see `list`")?;
    match cmd {
        "status" => {
            let status = client.server_status(id)?;
            if json_out {
                return print_json(&status);
            }
            print_status(&status);
        }
        "start" | "stop" | "restart" | "kill" => {
            let status = client.call(cmd, json!({ "id": id }))?;
            if json_out {
                return print_json(&status);
            }
            println!("{id}: {}", status["state"].as_str().unwrap_or("?"));
        }
        "send" => {
            let command = args[1..].join(" ");
            if command.trim().is_empty() {
                bail!("which command? e.g. `send {id} say hello`");
            }
            let sent = client.send_command(id, &command)?;
            if json_out {
                return print_json(&sent);
            }
            // Show what the server answered.
            let since = sent["cursor"].as_u64();
            std::thread::sleep(Duration::from_millis(500));
            for line in client.console_tail(id, 50, since)?.lines {
                println!("{}", line.text);
            }
        }
        _ => {
            let tail: usize = match flag(args, "--tail") {
                Some(n) => n.parse().context("--tail needs a number")?,
                None => 50,
            };
            let follow = args.iter().any(|a| a == "--follow" || a == "-f");
            let mut page = client.console_tail(id, tail, None)?;
            loop {
                for line in &page.lines {
                    if json_out {
                        println!(
                            "{}",
                            json!({ "seq": line.seq, "source": line.source, "text": line.text })
                        );
                    } else {
                        println!("{}", line.text);
                    }
                }
                if !follow {
                    break;
                }
                std::thread::sleep(Duration::from_millis(250));
                page = client.console_tail(id, 2000, Some(page.cursor))?;
            }
        }
    }
    Ok(())
}

fn print_status(s: &Value) {
    let text = |v: &Value| match v {
        Value::String(s) => s.clone(),
        Value::Null => "-".into(),
        other => other.to_string(),
    };
    println!("{} ({})", text(&s["name"]), text(&s["id"]));
    println!(
        "  {} {} ({})",
        text(&s["game"]),
        text(&s["version"]),
        text(&s["recipe"])
    );
    println!("  state:   {}", text(&s["state"]));
    println!("  address: {}", text(&s["address"]));
    if let Some(p) = s["players"].as_object() {
        println!("  players: {}/{}", text(&p["online"]), text(&p["max"]));
    }
    if s["memory_mb"].is_number() {
        println!(
            "  usage:   {} MB, {}% CPU",
            text(&s["memory_mb"]),
            s["cpu_percent"]
                .as_f64()
                .map_or_else(|| "?".to_string(), |c| format!("{c:.1}"))
        );
    }
    if let Some(e) = s["last_error"].as_str() {
        println!("  error:   {e}");
    }
    if let Some(d) = s["diagnosis"].as_object() {
        println!("  problem: {}", text(&d["title"]));
        println!("           {}", text(&d["explanation"]));
        if let Some(fix) = d["fix_label"].as_str() {
            println!("  fix:     {fix} (a button in the app)");
        }
    }
    println!("  folder:  {}", text(&s["folder"]));
}

pub(crate) fn remote_list(mut client: Client, json_out: bool) -> Result<()> {
    let servers = client.list_servers()?;
    if json_out {
        return print_json(&servers);
    }
    for s in servers.as_array().map(Vec::as_slice).unwrap_or_default() {
        println!(
            "{:<24} {:<20} {:<10} [ {} ]",
            s["id"].as_str().unwrap_or(""),
            s["recipe"].as_str().unwrap_or(""),
            s["version"].as_str().unwrap_or(""),
            s["state"].as_str().unwrap_or("").to_uppercase()
        );
    }
    Ok(())
}

/// `create` through the running app, printing the install's console until it's done.
pub(crate) fn remote_create(mut client: Client, args: &[String], json_out: bool) -> Result<()> {
    let name = args
        .first()
        .filter(|a| !a.starts_with("--"))
        .context("give the server a name")?;
    let created = client.call(
        "create_server",
        json!({
            "name": name,
            "egg": flag(args, "--preset").is_none().then(|| flag(args, "--egg").unwrap_or(DEFAULT_EGG)),
            "version": flag(args, "--version"),
            "values": set_values(args)?,
            "accept_eula": args.iter().any(|a| a == "--accept-eula"),
            "backend": flag(args, "--backend"),
            "preset": flag(args, "--preset"),
        }),
    )?;
    let id = created["id"].as_str().unwrap_or_default().to_string();
    follow_install(client, &id, json_out)
}

/// `raptr import` through the owner.
pub(crate) fn remote_import(mut client: Client, args: &[String], json_out: bool) -> Result<()> {
    let path = crate::commands::create::import_source(args)?;
    let imported = client.call(
        "import_server",
        json!({
            "path": path,
            "name": flag(args, "--name"),
            "version": flag(args, "--version"),
            "accept_eula": args.iter().any(|a| a == "--accept-eula"),
        }),
    )?;
    if !json_out {
        println!(
            "Found {}.",
            imported["detected"].as_str().unwrap_or("a server")
        );
    }
    let id = imported["id"].as_str().unwrap_or_default().to_string();
    follow_install(client, &id, json_out)
}

/// Prints the install's console lines until it's done.
fn follow_install(mut client: Client, id: &str, json_out: bool) -> Result<()> {
    let id = id.to_string();
    let mut cursor = 0;
    loop {
        let page = client.console_tail(&id, 2000, Some(cursor))?;
        cursor = page.cursor;
        if !json_out {
            for line in page.lines {
                println!("{}", line.text);
            }
        }
        let status = client.server_status(&id)?;
        match status["state"].as_str() {
            Some("installing") => std::thread::sleep(Duration::from_millis(500)),
            Some("install_failed") => bail!(
                "{}",
                status["last_error"].as_str().unwrap_or("install failed")
            ),
            _ => {
                if json_out {
                    return print_json(&status);
                }
                println!("Created {id}. Start it with: raptr start {id}");
                return Ok(());
            }
        }
    }
}

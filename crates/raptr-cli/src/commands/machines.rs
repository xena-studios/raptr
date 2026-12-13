//! `raptr machines`: the machines this computer reaches over SSH (`<data>/machines.toml`),
//! for `--machine` and the app. Goes through the running app when there is one, so its
//! window sees the change.

use anyhow::{Context, Result, bail};
use raptr_core::integrations::control::{Client, ControlError};
use raptr_core::integrations::machines::{self as m, MachineError};
use raptr_core::storage::paths::Paths;
use serde_json::{Value, json};

use crate::{flag, print_json};

pub(crate) const HELP: &str = "\
raptr machines                    List the machines this computer reaches over SSH
raptr machines add <host> [--name <name>] [--user <user>] [--port <port>] [--identity <key file>]
                                  Add one (its SSH connection is tested first)
raptr machines rename <id> <name>
raptr machines remove <id>        Forget one (nothing on it changes)";

pub(crate) fn machines(paths: &Paths, args: &[String], json_out: bool) -> Result<()> {
    // The owner, when one runs here: the app's window hears about the change.
    let mut owner = match Client::connect(paths) {
        Ok(client) => Some(client),
        Err(ControlError::NotRunning(_)) => None,
        Err(e) => return Err(e.into()),
    };
    let mut call = |method: &str, params: Value| -> Result<Option<Value>> {
        match &mut owner {
            Some(client) => Ok(Some(client.call(method, params)?)),
            None => Ok(None),
        }
    };
    match args.first().map(String::as_str) {
        None | Some("list" | "ls") => {
            let list: Vec<Value> = m::list(paths)?
                .into_iter()
                .map(
                    |machine| json!({ "id": machine.id, "name": machine.name, "ssh": machine.ssh }),
                )
                .collect();
            if json_out {
                return print_json(&Value::Array(list));
            }
            if list.is_empty() {
                println!("No machines yet. Add one with `raptr machines add <ssh host>`.");
            }
            for machine in list {
                println!(
                    "{:<20} {:<24} {}",
                    machine["id"].as_str().unwrap_or(""),
                    machine["name"].as_str().unwrap_or(""),
                    machine["ssh"]["host"].as_str().unwrap_or("")
                );
            }
            Ok(())
        }
        Some("add") => {
            let host = args
                .get(1)
                .filter(|a| !a.starts_with("--"))
                .context("which SSH host? e.g. `raptr machines add box`")?;
            let port = flag(args, "--port")
                .map(str::parse::<u16>)
                .transpose()
                .context("--port needs a number")?;
            let params = json!({
                "host": host,
                "name": flag(args, "--name"),
                "user": flag(args, "--user"),
                "port": port,
                "identity": flag(args, "--identity"),
            });
            let added = match call("machine_add", params.clone())? {
                Some(added) => added,
                None => add_here(paths, &params)?,
            };
            if json_out {
                return print_json(&added);
            }
            let id = added["machine"]["id"].as_str().unwrap_or("");
            println!("Added {id}.");
            match added["status"].as_str() {
                Some("not_installed") => println!(
                    "Raptr isn't installed there yet: run this on it:\n  curl -fsSL https://raptr.dev/install.sh | sh -s -- --service"
                ),
                Some("not_running") => println!(
                    "Raptr is there but not running: start it with `raptr serve` there (or `systemctl --user start raptr`)."
                ),
                _ => println!(
                    "It runs Raptr {}. Try `raptr list --machine {id}`.",
                    added["version"].as_str().unwrap_or("?")
                ),
            }
            Ok(())
        }
        Some("rename") => {
            let (Some(id), Some(name)) = (args.get(1), args.get(2)) else {
                bail!("usage: raptr machines rename <id> <name>");
            };
            let params = json!({ "id": id, "name": args[2..].join(" ") });
            if call("machine_rename", params)?.is_none() {
                m::rename(paths, id, name)?;
            }
            println!("Renamed {id}.");
            Ok(())
        }
        Some("remove" | "rm") => {
            let id = args.get(1).context("which machine? see `raptr machines`")?;
            let removed = match call("machine_remove", json!({ "id": id }))? {
                Some(v) => v["removed"].as_bool().unwrap_or(false),
                None => m::remove(paths, id)?,
            };
            if !removed {
                bail!("there's no machine called {id:?}");
            }
            println!("Forgot {id}. Nothing on it changed.");
            Ok(())
        }
        _ => bail!("{HELP}"),
    }
}

/// `machine_add` without an owner running: tests the connection, then saves it.
fn add_here(paths: &Paths, params: &Value) -> Result<Value> {
    let mut target = m::parse_host(
        params["host"].as_str().unwrap_or_default(),
        params["user"].as_str().map(str::to_string),
    );
    target.port = params["port"].as_u64().and_then(|p| u16::try_from(p).ok());
    target.identity = params["identity"].as_str().map(str::to_string);
    m::check(&target)?;
    let (status, version) = match Client::connect_ssh(&target, false, None) {
        Ok(client) => (
            "ready",
            client.hello["version"].as_str().map(str::to_string),
        ),
        Err(ControlError::Machine(MachineError::NotInstalled { .. })) => ("not_installed", None),
        Err(ControlError::Machine(MachineError::NotRunning { .. })) => ("not_running", None),
        Err(e) => return Err(e.into()),
    };
    let machine = m::add(paths, target, params["name"].as_str().map(str::to_string))?;
    Ok(json!({
        "machine": { "id": machine.id, "name": machine.name, "local": false, "ssh": machine.ssh },
        "status": status,
        "version": version,
    }))
}

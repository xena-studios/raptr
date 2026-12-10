//! `raptr players` and `raptr worlds`: a Minecraft server's whitelist, operators, bans
//! and worlds. They go through the owner when one runs (so a running server gets
//! console commands), else through an engine of their own.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use raptr_core::Core;
use raptr_core::integrations::control;
use raptr_core::storage::backup::human_size;
use raptr_core::storage::paths::Paths;
use serde_json::{Value, json};

use super::remote::try_connect;
use crate::{flag, print_json};

/// Calls a players/worlds method on the owner, or on an engine started here.
fn call(paths: &Paths, method: &str, params: Value) -> Result<Value> {
    if let Some(mut client) = try_connect(paths)? {
        return Ok(client.call(method, params)?);
    }
    let core = Core::new(paths.clone())?;
    core.block_on(control::call_game(&core, method, params))
        .map_err(anyhow::Error::msg)
}

fn s(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "-".into(),
        other => other.to_string(),
    }
}

pub fn players(paths: &Paths, args: &[String], json_out: bool) -> Result<()> {
    let id = args.first().context("which server? see `list`")?;
    let rest: Vec<&str> = args[1..].iter().map(String::as_str).collect();
    let (action, player, reason) = match rest.as_slice() {
        [] | ["list"] => {
            let v = call(paths, "players_list", json!({ "id": id }))?;
            if json_out {
                return print_json(&v);
            }
            let names = |key: &str| {
                let list: Vec<String> = v[key]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                    .iter()
                    .map(|p| match p {
                        Value::String(name) => name.clone(),
                        p => match p["reason"].as_str() {
                            Some(r) => format!("{} ({r})", s(&p["name"])),
                            None => s(&p["name"]),
                        },
                    })
                    .collect();
                if list.is_empty() {
                    "none".to_string()
                } else {
                    list.join(", ")
                }
            };
            if v["running"] == true {
                println!(
                    "Online ({}/{}): {}",
                    s(&v["online_count"]),
                    s(&v["max"]),
                    names("online")
                );
            } else {
                println!("Online: the server is stopped");
            }
            let on = if v["whitelist_on"] == true {
                "on"
            } else {
                "off"
            };
            println!("Whitelist ({on}): {}", names("whitelist"));
            if v["edition"] == "java" {
                println!("Operators: {}", names("ops"));
                println!("Banned: {}", names("banned"));
            }
            return Ok(());
        }
        ["whitelist" | "allowlist", which @ ("on" | "off")] => {
            (format!("whitelist_{which}"), None, None)
        }
        ["whitelist" | "allowlist", which @ ("add" | "remove"), name] => {
            (format!("whitelist_{which}"), Some(*name), None)
        }
        [action @ ("kick" | "ban"), name, reason @ ..] => (
            action.to_string(),
            Some(*name),
            Some(reason.join(" ")).filter(|r| !r.is_empty()),
        ),
        [action @ ("unban" | "pardon" | "op" | "deop"), name] => {
            (action.to_string(), Some(*name), None)
        }
        _ => bail!(
            "usage: raptr players <id> [list | kick|ban <name> [reason] | unban|op|deop <name> \
             | whitelist add|remove <name> | whitelist on|off]"
        ),
    };
    let reply = call(
        paths,
        "player_action",
        json!({ "id": id, "action": action, "player": player, "reason": reason }),
    )?;
    if json_out {
        return print_json(&reply);
    }
    println!("{}", s(&reply["message"]));
    if reply["outcome"] == "failed" {
        std::process::exit(1);
    }
    Ok(())
}

pub fn worlds(paths: &Paths, args: &[String], json_out: bool) -> Result<()> {
    let id = args.first().context("which server? see `list`")?;
    let rest: Vec<&str> = args[1..].iter().map(String::as_str).collect();
    let done = |v: Value| -> Result<()> {
        if json_out {
            return print_json(&v);
        }
        println!("{}", s(&v["note"]));
        Ok(())
    };
    match rest.as_slice() {
        [] | ["list"] => {
            let v = call(paths, "worlds_list", json!({ "id": id }))?;
            if json_out {
                return print_json(&v);
            }
            let worlds = v["worlds"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            if worlds.is_empty() {
                println!(
                    "No worlds yet. The server makes {} at its first start.",
                    s(&v["active"])
                );
            }
            for w in worlds {
                println!(
                    "{} {:<24} {:>10}  last played {}",
                    if w["active"] == true { "*" } else { " " },
                    s(&w["name"]),
                    human_size(w["size"].as_u64().unwrap_or(0)),
                    w["last_played"]
                        .as_str()
                        .map_or("-".to_string(), |t| t.chars().take(16).collect())
                        .replace('T', " ")
                );
            }
            let seed = v["seed"].as_str().unwrap_or_default();
            println!(
                "Seed for new worlds: {}",
                if seed.is_empty() { "random" } else { seed }
            );
            Ok(())
        }
        ["switch", name] => done(call(
            paths,
            "world_switch",
            json!({ "id": id, "world": name }),
        )?),
        ["seed", seed @ ..] => done(call(
            paths,
            "world_seed",
            json!({ "id": id, "seed": seed.join(" ") }),
        )?),
        ["reset", more @ ..] => {
            let yes = more.contains(&"--yes");
            let seed = flag(&args[1..], "--seed");
            let world = more
                .iter()
                .find(|a| !a.starts_with("--") && Some(**a) != seed)
                .copied();
            if !yes {
                bail!(
                    "this deletes the world {} (after a backup) so a new one is made at the next start; add --yes to go ahead",
                    world.unwrap_or("the server plays")
                );
            }
            done(call(
                paths,
                "world_reset",
                json!({ "id": id, "world": world, "seed": seed, "confirm": true }),
            )?)
        }
        ["download", name, dest] => {
            if try_connect(paths)?.is_some() {
                bail!(crate::APP_IS_OPEN);
            }
            let core = Core::new(paths.clone())?;
            core.block_on(core.download_world(id, name, PathBuf::from(dest)))?;
            println!("Saved {name} to {dest}.");
            Ok(())
        }
        ["upload", source] => {
            if try_connect(paths)?.is_some() {
                bail!(crate::APP_IS_OPEN);
            }
            let core = Core::new(paths.clone())?;
            let name = core.block_on(core.upload_world(id, PathBuf::from(source)))?;
            println!("Added the world {name}. `raptr worlds {id} switch {name}` plays it.");
            Ok(())
        }
        _ => bail!(
            "usage: raptr worlds <id> [list | switch <world> | seed <seed> \
             | reset [<world>] [--seed <seed>] --yes | download <world> <file.zip> \
             | upload <file.zip|folder>]"
        ),
    }
}

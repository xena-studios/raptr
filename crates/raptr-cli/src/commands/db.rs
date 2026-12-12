//! `db`: database hosts and databases (decision 0010), through the app when it's open.

use anyhow::{Context, Result, bail};
use raptr_core::Core;
use raptr_core::integrations::control;
use raptr_core::storage::paths::Paths;
use serde_json::{Value, json};

use crate::{flag, print_json};

use super::remote::try_connect;

fn call(paths: &Paths, method: &str, params: Value) -> Result<Value> {
    if let Some(mut client) = try_connect(paths)? {
        return Ok(client.call(method, params)?);
    }
    let core = Core::new(paths.clone())?;
    core.block_on(control::call_databases(&core, method, params))
        .map_err(anyhow::Error::msg)
}

fn s(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "-".into(),
        other => other.to_string(),
    }
}

pub fn db(paths: &Paths, args: &[String], json_out: bool) -> Result<()> {
    match args.first().map(String::as_str) {
        None | Some("ls" | "list") => {
            let hosts = call(paths, "db_hosts_list", json!({}))?;
            let dbs = call(paths, "databases_list", json!({}))?;
            if json_out {
                return print_json(&json!({ "hosts": hosts, "databases": dbs }));
            }
            let hosts = hosts.as_array().cloned().unwrap_or_default();
            if hosts.is_empty() {
                println!("No databases yet. Make one: raptr db create <label> --server <id>");
                return Ok(());
            }
            for h in &hosts {
                println!(
                    "{:<16} {} {:<6} {:<10} 127.0.0.1:{}",
                    s(&h["id"]),
                    s(&h["engine"]),
                    s(&h["version"]),
                    s(&h["state"]),
                    s(&h["port"])
                );
                for d in dbs.as_array().into_iter().flatten() {
                    if d["host"] != h["id"] {
                        continue;
                    }
                    let used_by: Vec<String> = d["links"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|l| format!("{} as {}", s(&l["server"]), s(&l["label"])))
                        .collect();
                    println!(
                        "  {:<30} {}",
                        s(&d["id"]),
                        if used_by.is_empty() {
                            "not used by any server".to_string()
                        } else {
                            used_by.join(", ")
                        }
                    );
                }
            }
            Ok(())
        }
        Some("create") => {
            let label = args
                .get(1)
                .context("what is it for? e.g. raptr db create luckperms --server smp")?;
            let made = call(
                paths,
                "database_create",
                json!({ "label": label, "server": flag(args, "--server"), "host": flag(args, "--host") }),
            )?;
            if json_out {
                return print_json(&made);
            }
            println!("Made {}.", s(&made["id"]));
            Ok(())
        }
        Some("dump" | "backup") => {
            let host = args.get(1).context("which host? see `raptr db ls`")?;
            let made = call(paths, "db_host_backup", json!({ "id": host }))?;
            if json_out {
                return print_json(&made);
            }
            println!("Backed up {host}: {}.", s(&made["name"]));
            Ok(())
        }
        Some("shell") => {
            let id = args.get(1).context("which database? see `raptr db ls`")?;
            shell(paths, id)
        }
        Some(other) => bail!("no `db {other}`: try ls, create, dump or shell"),
    }
}

/// The engine's own client in the host's container, signed in as the database's user.
/// The password goes through this process's environment, never the command line.
fn shell(paths: &Paths, id: &str) -> Result<()> {
    let conn = call(paths, "database_connection", json!({ "id": id }))?;
    let password = call(
        paths,
        "database_password",
        json!({ "id": id, "confirm": true }),
    )?;
    let host = id.split('/').next().unwrap_or_default();
    let container = raptr_core::databases::host::docker_name(paths, host);
    let status = std::process::Command::new("docker")
        .env("MYSQL_PWD", s(&password["password"]))
        .args(["exec", "-it", "-e", "MYSQL_PWD", &container, "mariadb"])
        .arg(format!("-u{}", s(&conn["user"])))
        .arg(s(&conn["database"]))
        .status()
        .context("couldn't run docker")?;
    if !status.success() {
        bail!("the database shell ended with {status}");
    }
    Ok(())
}

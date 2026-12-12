//! `db`: database hosts and databases (decision 0010), through the app when it's open.

use anyhow::{Context, Result, bail};
use raptr_core::Core;
use raptr_core::databases::DbEngine;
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
            let engine = match flag(args, "--engine") {
                Some(e) => Some(
                    DbEngine::from_id(e)
                        .with_context(|| format!("no engine {e}: try mariadb, postgres or valkey"))?
                        .id(),
                ),
                None => None,
            };
            let made = call(
                paths,
                "database_create",
                json!({
                    "label": label,
                    "server": flag(args, "--server"),
                    "host": flag(args, "--host"),
                    "engine": engine,
                }),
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

/// How to open the engine's own client signed in as `user` on `database`: the variable
/// it reads the password from, and the command.
fn client(engine: DbEngine, user: &str, database: &str) -> (&'static str, Vec<String>) {
    match engine {
        DbEngine::Mariadb => (
            "MYSQL_PWD",
            vec!["mariadb".into(), format!("-u{user}"), database.into()],
        ),
        DbEngine::Postgres => (
            "PGPASSWORD",
            vec![
                "psql".into(),
                "-h".into(),
                "127.0.0.1".into(),
                "-U".into(),
                user.into(),
                database.into(),
            ],
        ),
        DbEngine::Valkey => (
            "REDISCLI_AUTH",
            vec!["valkey-cli".into(), "--user".into(), user.into()],
        ),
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
    let listed = call(paths, "databases_list", json!({}))?;
    let engine = listed
        .as_array()
        .into_iter()
        .flatten()
        .find(|d| d["id"] == id)
        .and_then(|d| d["engine"].as_str())
        .and_then(DbEngine::from_id)
        .unwrap_or(DbEngine::Mariadb);
    let host = id.split('/').next().unwrap_or_default();
    let container = raptr_core::databases::host::docker_name(paths, host);
    let (variable, command) = client(engine, &s(&conn["user"]), &s(&conn["database"]));
    let status = std::process::Command::new("docker")
        .env(variable, s(&password["password"]))
        .args(["exec", "-it", "-e", variable, &container])
        .args(&command)
        .status()
        .context("couldn't run docker")?;
    if !status.success() {
        bail!("the database shell ended with {status}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shells_never_take_the_password_as_an_argument() {
        for engine in [DbEngine::Mariadb, DbEngine::Postgres, DbEngine::Valkey] {
            let (variable, command) = client(engine, "smp_lp", "smp_lp");
            assert!(["MYSQL_PWD", "PGPASSWORD", "REDISCLI_AUTH"].contains(&variable));
            assert!(
                command
                    .iter()
                    .all(|a| !a.contains("-p") && !a.starts_with("-a"))
            );
            assert!(command.iter().any(|a| a.contains("smp_lp")));
        }
        assert_eq!(client(DbEngine::Postgres, "u", "d").1[0], "psql");
        assert_eq!(
            client(DbEngine::Valkey, "u", "d").1,
            ["valkey-cli", "--user", "u"]
        );
    }
}

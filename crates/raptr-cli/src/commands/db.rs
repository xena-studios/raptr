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
                        .with_context(|| {
                            format!(
                                "no engine {e}: try mariadb, mysql, postgres, valkey or mongodb"
                            )
                        })?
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
        Some("import") => {
            let id = args.get(1).context("which database? see `raptr db ls`")?;
            let file = args.get(2).context(
                "which file? raptr db import <database> <file.sql | file.sql.gz | file.rdb>",
            )?;
            let file = absolute(file)?;
            run_job(
                paths,
                "database_import",
                json!({ "id": id, "file": file, "confirm": true }),
                json_out,
            )
        }
        Some("export") => {
            let id = args.get(1).context("which database? see `raptr db ls`")?;
            let to = absolute(args.get(2).map_or(".", String::as_str))?;
            run_job(
                paths,
                "database_export",
                json!({ "id": id, "to": to }),
                json_out,
            )
        }
        Some("update") => {
            let host = args.get(1).context("which host? see `raptr db ls`")?;
            update(
                paths,
                host,
                flag(args, "--to"),
                args.iter().any(|a| a == "--yes"),
                json_out,
            )
        }
        Some("go-back") => {
            let host = args.get(1).context("which host? see `raptr db ls`")?;
            if !args.iter().any(|a| a == "--yes") {
                bail!(
                    "this puts {host} back on the version it had before its move; what was \
                     written since is backed up, then left behind. Add --yes to go ahead"
                );
            }
            let said = call(
                paths,
                "db_host_go_back",
                json!({ "id": host, "confirm": true }),
            )?;
            if json_out {
                return print_json(&said);
            }
            println!("{}", s(&said["message"]));
            Ok(())
        }
        Some("reach") => {
            let host = args.get(1).context("which host? see `raptr db ls`")?;
            match args.get(2).map(String::as_str) {
                None => {
                    let reach = call(paths, "db_host_reach", json!({ "id": host }))?;
                    if json_out {
                        return print_json(&reach);
                    }
                    print_reach(host, &reach);
                    Ok(())
                }
                Some(mode @ ("off" | "lan" | "internet")) => {
                    let saved = call(paths, "db_host_reach_set", reach_params(host, mode, args)?)?;
                    if json_out {
                        return print_json(&saved);
                    }
                    println!("{}", s(&saved["message"]));
                    print_reach(host, &saved["reach"]);
                    Ok(())
                }
                Some(other) => bail!("no `db reach {host} {other}`: try off, lan or internet"),
            }
        }
        Some("ca") => {
            let host = args.get(1).context("which host? see `raptr db ls`")?;
            let ca = call(paths, "db_host_ca", json!({ "id": host }))?;
            match flag(args, "--out") {
                Some(out) => {
                    std::fs::write(out, s(&ca["pem"]))
                        .with_context(|| format!("couldn't write {out}"))?;
                    println!("Saved the CA certificate of {host} to {out}.");
                }
                None if json_out => print_json(&ca)?,
                None => print!("{}", s(&ca["pem"])),
            }
            Ok(())
        }
        Some("query" | "sql") => {
            let id = args.get(1).context("which database? see `raptr db ls`")?;
            let sql = args
                .get(2)
                .filter(|s| !s.starts_with("--"))
                .context("what SQL? raptr db query <database> \"SELECT …\"")?;
            query(paths, id, sql, args, json_out)
        }
        Some("find") => {
            let id = args.get(1).context("which database? see `raptr db ls`")?;
            let collection = args.get(2).filter(|s| !s.starts_with("--")).context(
                "which collection? raptr db find <database> <collection> ['{\"name\": \"x\"}']",
            )?;
            let filter = args.get(3).filter(|s| !s.starts_with("--"));
            find(
                paths,
                id,
                collection,
                filter.map(String::as_str),
                args,
                json_out,
            )
        }
        Some(other) => {
            bail!(
                "no `db {other}`: try ls, create, dump, shell, query, find, import, export, \
                 update, go-back, reach or ca"
            )
        }
    }
}

/// Updates a host to its newer patch release, or (with `to`, after --yes) moves it to
/// another version, and follows it until it ends. Uses the app when it's open, else an
/// engine in this process kept for the whole update.
fn update(paths: &Paths, host: &str, to: Option<&str>, yes: bool, json_out: bool) -> Result<()> {
    let mut app = try_connect(paths)?;
    let here = match app {
        Some(_) => None,
        None => Some(Core::new(paths.clone())?),
    };
    let mut call = |method: &str, params: Value| -> Result<Value> {
        match (&mut app, &here) {
            (Some(client), _) => Ok(client.call(method, params)?),
            (None, Some(core)) => core
                .block_on(control::call_databases(core, method, params))
                .map_err(anyhow::Error::msg),
            (None, None) => unreachable!("one of them is there"),
        }
    };
    let options = call("db_host_updates", json!({ "id": host }))?;
    let major = to.is_some_and(|t| {
        let line = s(&options["version"]);
        !t.starts_with(&format!("{line}.")) && t != line
    });
    if major && !yes {
        bail!(
            "moving {host} from {} to {} is a major move: every server using it must be \
             stopped, its databases are backed up and put into a new volume, and the old one \
             is kept 7 days for `raptr db go-back {host}`. Add --yes to go ahead",
            s(&options["release"]),
            to.unwrap_or_default()
        );
    }
    let started = call(
        "db_host_update",
        json!({ "id": host, "to": to, "confirm": true }),
    )?;
    if !json_out {
        println!("{} → {}", s(&started["from"]), s(&started["to"]));
    }
    let mut shown = 0;
    let ended = loop {
        let now = call("db_host_updates", json!({ "id": host }))?;
        let progress = now["progress"].clone();
        if !json_out {
            let steps = progress["steps"].as_array().cloned().unwrap_or_default();
            for step in steps.iter().skip(shown) {
                println!("  {}", s(step));
            }
            shown = steps.len();
        }
        if progress["state"] != "running" {
            break progress;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    };
    if json_out {
        print_json(&ended)?;
    } else {
        println!("{}", s(&ended["message"]));
    }
    match ended["state"].as_str() {
        Some("done") => Ok(()),
        _ => bail!("{} wasn't updated", host),
    }
}

/// `raptr db reach <host> lan --allow 192.168.1.0/24=Home --port 33306 --no-tls
/// --upnp --name db.example.com --everyone`.
fn reach_params(host: &str, mode: &str, args: &[String]) -> Result<Value> {
    let all = |name: &str| -> Vec<&str> {
        args.windows(2)
            .filter(|w| w[0] == name)
            .map(|w| w[1].as_str())
            .collect()
    };
    let has = |name: &str| args.iter().any(|a| a == name);
    let allow = all("--allow");
    let allow = (!allow.is_empty()).then(|| {
        allow
            .iter()
            .map(|a| {
                let (address, note) = a.split_once('=').unwrap_or((a, ""));
                json!({ "address": address, "note": note })
            })
            .collect::<Vec<_>>()
    });
    let names = all("--name");
    let port = match flag(args, "--port") {
        Some(p) => Some(
            p.parse::<u16>()
                .with_context(|| format!("{p} isn't a port"))?,
        ),
        None => None,
    };
    let either = |on: &str, off: &str| {
        if has(on) {
            Some(true)
        } else if has(off) {
            Some(false)
        } else {
            None
        }
    };
    Ok(json!({
        "id": host,
        "mode": mode,
        "allow": allow,
        "port": port,
        "require_tls": either("--tls", "--no-tls"),
        "upnp": either("--upnp", "--no-upnp"),
        "names": (!names.is_empty()).then_some(names),
        "everyone": has("--everyone"),
        "confirm": true,
    }))
}

fn print_reach(host: &str, r: &Value) {
    let tls = if r["require_tls"] == true {
        "TLS required"
    } else {
        "TLS not required"
    };
    let state = if r["listening"] == true {
        "listening"
    } else {
        "not listening"
    };
    match r["mode"].as_str() {
        Some("lan") => println!(
            "{host}: open to the local network on port {} ({tls}), {state}",
            s(&r["port"])
        ),
        Some("internet") => println!(
            "{host}: open to the internet on port {} ({tls}), {state}",
            s(&r["port"])
        ),
        _ => {
            println!("{host}: only this computer and its linked servers can connect");
            return;
        }
    }
    for e in r["allow"].as_array().into_iter().flatten() {
        match e["note"].as_str().filter(|n| !n.is_empty()) {
            Some(note) => println!("  allow   {} ({note})", s(&e["address"])),
            None => println!("  allow   {}", s(&e["address"])),
        }
    }
    for a in r["addresses"].as_array().into_iter().flatten() {
        println!("  connect {}", s(a));
    }
    if let Some(problem) = r["problem"].as_str() {
        println!("  problem {problem}");
    }
    if let Some(router) = r["router"].as_str() {
        println!("  router  {router}");
    }
    println!("  refused {} connections", s(&r["refused"]));
    for c in r["connections"].as_array().into_iter().flatten() {
        println!("  {}: {}", s(&c["database"]), s(&c["command"]));
    }
    if r["require_tls"] == true {
        println!(
            "  Save the CA certificate for clients: raptr db ca {host} --out {}",
            s(&r["ca_file"])
        );
    }
}

/// Runs SQL as the database's user (or its read-only user, `--reader`), read-only unless
/// `--write`, and prints each statement's rows or how many it changed.
fn query(paths: &Paths, id: &str, sql: &str, args: &[String], json_out: bool) -> Result<()> {
    let write = args.iter().any(|a| a == "--write");
    let timeout = match flag(args, "--timeout") {
        Some(t) => Some(t.parse::<u32>().context("--timeout takes seconds")?),
        None => None,
    };
    let out = call(
        paths,
        "database_query",
        json!({
            "id": id,
            "sql": sql,
            "write": write,
            "confirm": write,
            "as_reader": args.iter().any(|a| a == "--reader"),
            "timeout_secs": timeout,
        }),
    )?;
    if json_out {
        return print_json(&out);
    }
    for r in out["results"].as_array().into_iter().flatten() {
        if let Some(n) = r["affected"].as_u64() {
            println!("{n} {} changed.", if n == 1 { "row" } else { "rows" });
            continue;
        }
        let columns: Vec<String> = r["columns"]
            .as_array()
            .into_iter()
            .flatten()
            .map(s)
            .collect();
        let rows: Vec<Vec<String>> = r["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|row| {
                row.as_array()
                    .into_iter()
                    .flatten()
                    .map(|v| {
                        if v.is_null() {
                            "NULL".into()
                        } else {
                            shown(&s(v))
                        }
                    })
                    .collect()
            })
            .collect();
        print!("{}", table(&columns, &rows));
        let n = rows.len();
        let more = match (r["more"] == true, r["total"].as_u64()) {
            (true, Some(total)) => format!(" of {total}; the rest left out"),
            (true, None) => " (more left out)".into(),
            _ => String::new(),
        };
        println!("({n} {}{more})", if n == 1 { "row" } else { "rows" });
    }
    if out["read_only"] == true && !write {
        eprintln!("Read-only; pass --write to allow changes.");
    }
    Ok(())
}

/// Looks for documents in a MongoDB collection (a filter, or `--pipeline`), read-only,
/// and prints each as extended JSON.
fn find(
    paths: &Paths,
    id: &str,
    collection: &str,
    filter: Option<&str>,
    args: &[String],
    json_out: bool,
) -> Result<()> {
    let number = |name: &str| -> Result<Option<u32>> {
        flag(args, name)
            .map(|t| {
                t.parse::<u32>()
                    .with_context(|| format!("{name} takes a number"))
            })
            .transpose()
    };
    let out = call(
        paths,
        "database_find",
        json!({
            "id": id,
            "collection": collection,
            "filter": filter,
            "projection": flag(args, "--projection"),
            "sort": flag(args, "--sort"),
            "pipeline": flag(args, "--pipeline"),
            "limit": number("--limit")?,
            "offset": flag(args, "--offset").map(|o| o.parse::<u64>()).transpose().context("--offset takes a number")?,
            "timeout_secs": number("--timeout")?,
            "as_reader": args.iter().any(|a| a == "--reader"),
        }),
    )?;
    if json_out {
        return print_json(&out);
    }
    let documents = out["documents"].as_array().cloned().unwrap_or_default();
    for d in &documents {
        println!("{}", s(&d["json"]));
    }
    let n = documents.len();
    let more = if out["more"] == true {
        format!(
            " (more: --offset {})",
            out["offset"].as_u64().unwrap_or(0) + n as u64
        )
    } else {
        String::new()
    };
    println!(
        "({n} {}{more}, read-only as {})",
        if n == 1 { "document" } else { "documents" },
        s(&out["user"])
    );
    Ok(())
}

/// A value on one line: its tabs and line breaks written out.
fn shown(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
        .replace('\r', "\\r")
}

/// Rows as an aligned table, each column at most 40 characters wide.
fn table(columns: &[String], rows: &[Vec<String>]) -> String {
    const WIDEST: usize = 40;
    let cut = |v: &str| -> String {
        if v.chars().count() > WIDEST {
            format!("{}…", v.chars().take(WIDEST - 1).collect::<String>())
        } else {
            v.to_string()
        }
    };
    let mut widths: Vec<usize> = columns.iter().map(|c| cut(c).chars().count()).collect();
    for row in rows {
        for (i, v) in row.iter().enumerate() {
            if let Some(w) = widths.get_mut(i) {
                *w = (*w).max(cut(v).chars().count());
            }
        }
    }
    let line = |values: &[String]| -> String {
        let cells: Vec<String> = values
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let w = widths.get(i).copied().unwrap_or(0);
                format!("{:<w$}", cut(v))
            })
            .collect();
        format!("{}\n", cells.join(" | ").trim_end())
    };
    let mut out = String::new();
    if !columns.is_empty() {
        out.push_str(&line(columns));
        let rule: Vec<String> = widths.iter().map(|w| "-".repeat(*w)).collect();
        out.push_str(&format!("{}\n", rule.join("-+-")));
    }
    for row in rows {
        out.push_str(&line(row));
    }
    out
}

/// A path as the engine wants it: from the top of the disk.
fn absolute(path: &str) -> Result<String> {
    let path = std::path::Path::new(path);
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    Ok(full.to_string_lossy().into_owned())
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_048_576.0)
}

/// Starts an import or export and follows it until it ends; Ctrl-C cancels it (an
/// import is then put back as it was). Uses the app when it's open, else an engine in
/// this process kept for the whole job.
fn run_job(paths: &Paths, method: &str, params: Value, json_out: bool) -> Result<()> {
    let mut app = try_connect(paths)?;
    let here = match app {
        Some(_) => None,
        None => Some(Core::new(paths.clone())?),
    };
    let mut call = |method: &str, params: Value| -> Result<Value> {
        match (&mut app, &here) {
            (Some(client), _) => Ok(client.call(method, params)?),
            (None, Some(core)) => core
                .block_on(control::call_databases(core, method, params))
                .map_err(anyhow::Error::msg),
            (None, None) => unreachable!("one of them is there"),
        }
    };
    let job = call(method, params)?["job"]
        .as_u64()
        .context("the engine didn't say which job")?;

    // Ctrl-C asks the job to stop instead of ending this process mid-way.
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    {
        let stop = stop.clone();
        std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async {
                while tokio::signal::ctrl_c().await.is_ok() {
                    stop.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            });
        });
    }
    let mut asked = false;
    let ended = loop {
        if stop.load(std::sync::atomic::Ordering::Relaxed) && !asked {
            asked = true;
            eprintln!("\nCancelling…");
            call("database_job_cancel", json!({ "job": job }))?;
        }
        let jobs = call("database_jobs", json!({}))?;
        let Some(j) = jobs
            .as_array()
            .into_iter()
            .flatten()
            .find(|j| j["job"].as_u64() == Some(job))
            .cloned()
        else {
            bail!("the job is gone");
        };
        if j["state"] != "running" {
            break j;
        }
        if !json_out {
            let done = j["done"].as_u64().unwrap_or(0);
            let of = j["total"]
                .as_u64()
                .map(|t| format!(" of {}", megabytes(t)))
                .unwrap_or_default();
            eprint!("\r{} {}{of}        ", s(&j["step"]), megabytes(done));
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    };
    if !json_out {
        eprintln!();
    }
    if json_out {
        print_json(&ended)?;
    }
    match ended["state"].as_str() {
        Some("done") => {
            if !json_out {
                match ended["kind"].as_str() {
                    Some("export") => println!("Exported to {}.", s(&ended["file"])),
                    _ => println!("Imported {}.", s(&ended["file"])),
                }
            }
            Ok(())
        }
        Some("cancelled") => bail!(
            "cancelled. {}",
            ended["error"].as_str().unwrap_or("Nothing was changed.")
        ),
        _ => bail!("{}", s(&ended["error"])),
    }
}

/// How to open the engine's own client signed in as `user` on `database`: the variable
/// it reads the password from, and the command.
fn client(engine: DbEngine, user: &str, database: &str) -> (&'static str, Vec<String>) {
    match engine {
        DbEngine::Mariadb | DbEngine::Mysql => (
            "MYSQL_PWD",
            vec![
                raptr_core::databases::engines::client(engine).into(),
                format!("-u{user}"),
                database.into(),
            ],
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
        // mongosh takes no password from its environment: the shell signs in with it
        // from there first (`process.env`), then stays open.
        DbEngine::Mongodb => (
            "RAPTR_DB_PASSWORD",
            vec![
                "env".into(),
                "HOME=/tmp".into(),
                "mongosh".into(),
                "--norc".into(),
                format!("mongodb://127.0.0.1:27017/{database}"),
                "--shell".into(),
                "--eval".into(),
                format!(
                    "db.auth({}, process.env.RAPTR_DB_PASSWORD)",
                    raptr_core::databases::engines::js_str(user)
                ),
            ],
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
        for engine in [
            DbEngine::Mariadb,
            DbEngine::Mysql,
            DbEngine::Postgres,
            DbEngine::Valkey,
            DbEngine::Mongodb,
        ] {
            let (variable, command) = client(engine, "smp_lp", "smp_lp");
            assert!(
                [
                    "MYSQL_PWD",
                    "PGPASSWORD",
                    "REDISCLI_AUTH",
                    "RAPTR_DB_PASSWORD"
                ]
                .contains(&variable)
            );
            assert!(
                command
                    .iter()
                    .all(|a| !a.contains("-p") && !a.starts_with("-a"))
            );
            assert!(command.iter().any(|a| a.contains("smp_lp")));
        }
        assert_eq!(client(DbEngine::Postgres, "u", "d").1[0], "psql");
        assert_eq!(client(DbEngine::Mysql, "u", "d").1[0], "mysql");
        assert_eq!(shown("a\tb\nc\\"), "a\\tb\\nc\\\\");
        let t = table(
            &["id".into(), "name".into()],
            &[
                vec!["1".into(), "NULL".into()],
                vec!["22".into(), "é".into()],
            ],
        );
        assert_eq!(t, "id | name\n---+-----\n1  | NULL\n22 | é\n");
        assert_eq!(
            client(DbEngine::Valkey, "u", "d").1,
            ["valkey-cli", "--user", "u"]
        );
    }
}

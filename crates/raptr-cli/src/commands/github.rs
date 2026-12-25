//! `raptr github`: this machine's GitHub sign-in, for blueprints and plugins in private
//! repos. It goes through the running engine (with `--machine`, another machine's), or
//! works on the data folder itself when none runs.

use std::io::{BufRead as _, IsTerminal as _, Write as _};
use std::process::{Command, Stdio};

use anyhow::{Result, bail};
use raptr_core::integrations::{control, github};
use raptr_core::storage::paths::Paths;
use serde_json::{Value, json};

use super::remote::{machine, try_connect};
use crate::print_json;

const NEW_TOKEN: &str = "https://github.com/settings/personal-access-tokens/new";

const HELP: &str = "\
raptr github                      Whether this machine is signed in to GitHub
raptr github login                Sign it in with a token you paste
raptr github login --with-token   The same, reading the token from standard input
raptr github logout               Forget the sign-in

Add --machine <id|ssh host> to sign in another machine.";

pub(crate) fn github(paths: &Paths, args: &[String], json_out: bool) -> Result<()> {
    match args.first().map(String::as_str) {
        None | Some("status" | "--json") => {
            let status = call(paths, "github_status", json!({}))?;
            show(&status, json_out)
        }
        Some("login") => {
            // On a command line, it would stay in the shell's history.
            if args[1..].iter().any(|a| !a.starts_with("--")) {
                bail!(
                    "Don't put the token on the command line. Run `raptr github login` and paste it."
                );
            }
            let token = read_token(args.iter().any(|a| a == "--with-token"))?;
            if token.is_empty() {
                bail!("No token given, so nothing changed.");
            }
            let status = call(paths, "github_connect", json!({ "access_token": token }))?;
            show(&status, json_out)
        }
        Some("logout") => {
            let before = call(paths, "github_status", json!({}))?;
            let after = call(paths, "github_disconnect", json!({}))?;
            if json_out {
                return print_json(&after);
            }
            if before["connected"] == true {
                println!(
                    "Signed out of GitHub here. The token still works until you delete it: https://github.com/settings/tokens"
                );
            } else {
                println!("There was no GitHub sign-in to forget.");
            }
            Ok(())
        }
        Some("help" | "--help" | "-h") => {
            println!("{HELP}");
            Ok(())
        }
        Some(other) => bail!("no `raptr github {other}`; see `raptr github help`"),
    }
}

/// Through the engine when one runs, else on the data folder.
fn call(paths: &Paths, method: &str, params: Value) -> Result<Value> {
    if let Some(mut client) = try_connect(paths)? {
        return Ok(client.call(method, params)?);
    }
    match method {
        "github_connect" => {
            let http = raptr_core::integrations::release::http()?;
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(github::connect(
                    paths,
                    &http,
                    params["access_token"].as_str().unwrap_or_default(),
                ))?;
        }
        "github_disconnect" => {
            github::disconnect(paths)?;
        }
        _ => {}
    }
    Ok(serde_json::to_value(control::github::status(paths)?)?)
}

fn show(status: &Value, json_out: bool) -> Result<()> {
    if json_out {
        return print_json(status);
    }
    print!("{}", describe(status));
    Ok(())
}

fn describe(status: &Value) -> String {
    let machine = status["machine"].as_str().unwrap_or("This machine");
    let login = status["login"].as_str().unwrap_or("someone");
    let day = |s: &Value| s.as_str().and_then(|t| t.get(..10)).map(str::to_string);
    if status["connected"] != true {
        return if status["other_token"] == true {
            format!(
                "{machine} uses a GitHub token from its environment or the gh command. `raptr github login` saves one in Raptr instead.\n"
            )
        } else {
            format!("{machine} isn't signed in to GitHub. Sign it in with `raptr github login`.\n")
        };
    }
    if status["expired"] == true {
        return format!(
            "{machine}'s GitHub sign-in ({login}) has expired. Make a new token and run `raptr github login`.\n"
        );
    }
    let mut out = format!("{machine} is signed in to GitHub as {login}");
    if let Some(day) = day(&status["expires"]) {
        out.push_str(&format!(", until {day}"));
    }
    out.push_str(".\n");
    if status["can_write"] == true {
        out.push_str(
            "Its token can also change your repos. A fine-grained one that can only read is safer.\n",
        );
    }
    out
}

/// The token, from a pipe or typed without showing it.
fn read_token(piped: bool) -> Result<String> {
    let stdin = std::io::stdin();
    let mut line = String::new();
    if piped || !stdin.is_terminal() {
        stdin.lock().read_line(&mut line)?;
        return Ok(line.trim().to_string());
    }
    let whose = machine().map_or("this machine".to_string(), |m| m.host.clone());
    println!("Make a token for {whose}: {NEW_TOKEN}");
    println!("  Repository access: only the repos it needs");
    println!("  Permissions: Contents (read-only) and Actions (read-only)\n");
    let hidden = echo(false);
    print!(
        "Paste the token{}: ",
        if hidden { " (it won't show)" } else { "" }
    );
    std::io::stdout().flush()?;
    let read = stdin.lock().read_line(&mut line);
    if hidden {
        echo(true);
        println!();
    }
    read?;
    Ok(line.trim().to_string())
}

/// Turns the terminal's echo on or off; whether it could.
fn echo(on: bool) -> bool {
    if cfg!(windows) {
        return false;
    }
    Command::new("stty")
        .arg(if on { "echo" } else { "-echo" })
        .stdin(Stdio::inherit())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_read_plainly() {
        let say = |v: Value| describe(&v);
        assert!(say(json!({ "machine": "vps", "connected": false })).contains("isn't signed in"));
        assert!(
            say(json!({ "machine": "vps", "connected": false, "other_token": true }))
                .contains("gh command")
        );
        assert_eq!(
            say(json!({
                "machine": "vps", "connected": true, "login": "ada",
                "expires": "2027-01-02T00:00:00+00:00",
            })),
            "vps is signed in to GitHub as ada, until 2027-01-02.\n"
        );
        assert!(
            say(json!({ "machine": "vps", "connected": true, "login": "ada", "expired": true }))
                .contains("has expired")
        );
    }
}

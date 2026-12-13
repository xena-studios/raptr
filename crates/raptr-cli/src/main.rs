//! `raptr`: the Raptr engine from a terminal. `raptr serve` runs it headless (owning the
//! servers), `raptr mcp` is the MCP server for AI tools, and the rest create, inspect and
//! drive servers, through whichever process owns them (the app or `raptr serve`) when
//! one is running.

mod commands;
mod mcp;

use anyhow::{Context, Result, bail};
use raptr_core::Core;
use raptr_core::integrations::control;
use raptr_core::storage::paths::Paths;
use serde_json::{Value, json};

use commands::addons::addons;
use commands::create::{create, import, library, modpack, presets, versions};
use commands::remote::{remote, remote_create, remote_import, remote_list, try_connect};
use commands::run::run;
use commands::schedules::schedules;
use commands::serve::serve;
use commands::share::share;

const USAGE: &str = "\
Usage:
  raptr serve                     Run the engine without a window: owns your servers (control
                                  socket, schedules, sharing) until Ctrl-C. Refuses if the app
                                  or another `raptr serve` already runs.
  raptr mcp                       The MCP server for AI tools: Claude Code, Codex, … (stdio)

  raptr versions [egg]            List versions of an egg that runs on this computer
                                  (default: minecraft/paper)
  raptr list                      List your servers
  raptr network                   Show this computer's addresses (asks the router via UPnP)
  raptr addons <id> <plugin|mod|datapack> [list | search <words> | info <project>
                | install <project> [version] | update <file> | remove <file> | disable <file> | enable <file>]
                                  Add-ons from Modrinth
  raptr doctor                    Check for common problems and how to fix them
  raptr players <id> [list | kick|ban <name> [reason] | unban|op|deop <name>
                | whitelist add|remove <name> | whitelist on|off]
                                  A Minecraft server's players, whitelist, operators and bans
  raptr worlds <id> [list | switch <world> | seed <seed> | reset [<world>] [--seed <s>] --yes
                | download <world> <file.zip> | upload <file.zip|folder>]
                                  A Minecraft server's worlds
  raptr schedules <id> [list | templates | add <template number> | run <schedule>
                | delete <schedule> | enable <schedule> | disable <schedule>]
                                  Multi-step schedules
  raptr db [ls | create <label> [--server <id>] [--host <host>] [--engine mariadb|mysql|postgres|valkey|mongodb]
                | dump <host> | shell <database> | import <database> <file> | export <database> [file|folder]
                | update <host> [--to <version>] [--yes] | go-back <host> --yes
                | reach <host> [off | lan | internet] [--allow <address|network>[=<note>]]...
                  [--port <n>] [--no-tls] [--upnp] [--name <dns name>]... [--everyone]
                | ca <host> [--out <file>]
                | query <database> <sql> [--write] [--reader] [--timeout <s>]
                | find <database> <collection> [<filter>] [--projection <json>] [--sort <json>]
                  [--pipeline <json>] [--limit <n>] [--offset <n>] [--reader] [--timeout <s>]]
                                  Databases for your servers (MariaDB, MySQL, PostgreSQL,
                                  Valkey or MongoDB, in a container); reach opens one to
                                  other computers
  raptr containers [use <engine|auto>]
                                  The container engines here (Docker, OrbStack, Podman, …),
                                  and which one Raptr uses
  raptr egg [import <file|folder|https url> | export <id|folder> [--plain] [--out <file>]
                | check <path>]   Import, export (as Pterodactyl JSON) or check an egg
  raptr blueprint [check [path] | lock [path] [--update]
                | apply <server> <folder> [path] [--locked] [--dry-run] [--take <file>]...
                | init <server-id> <folder> [--link] [--only-changes]
                | test [server] [path] [--accept-eula] [--dummy-secrets] [--timeout <minutes>]
                | schema]       Servers described in Git (raptr-blueprint.toml): check one,
                                  lock its plugins, put one of its servers into a folder,
                                  save one of yours as a blueprint, or boot-test it
                                  (`raptr blueprint` for details)
  raptr library [words]           Search the server library (every game and app Raptr can make)
  raptr library create <entry> <name> [--set KEY=VALUE]... [--accept-eula]
                                  Make a server from the library (e.g. minecraft/quilt)
  raptr create <name> [--egg <id> | --preset <id>] [--version <v>] [--set KEY=VALUE]...
                [--backend native|container] [--accept-eula] [--trust-native]
                                  Make a server from an egg (default: minecraft/paper)
  raptr presets                   List ready-made setups for `create --preset`
  raptr import <folder|.zip|.tar.gz> [--name <name>] [--version <v>] [--accept-eula]
                                  Bring in an existing server (copied, never moved): detects
                                  Paper, Fabric, Forge, Vanilla, Bedrock… or a Pterodactyl backup
  raptr modpack [search <words> [--sort popular|new] | versions <project> | plan <version>
                | create <name> <version> [--set KEY=VALUE]... [--accept-eula]]
                                  Make a server from a Modrinth modpack (.mrpack)
  raptr share [link | unlink | <id> [on|off]]
                                  Share a server online through playit.gg (no router changes)
  raptr run <id>                  Start a server here and attach to its console
                                  (type commands; Ctrl-C or Ctrl-D stops it)
  raptr tools                     List the editors, terminals and AI tools found here
  raptr open <id> [--editor <id> | --terminal [<id>]]
                                  Open a server's folder in your editor or a terminal

These drive the running owner (the Raptr app, or `raptr serve`):
  raptr status <id>               State, players, address, memory and CPU
  raptr start|stop|restart|kill <id>
  raptr send <id> <command...>    Type a command into the server's console
  raptr console <id> [--tail N] [--follow]
                                  Recent console lines; --follow keeps watching

Add --json to versions, list, doctor, tools, addons list/search/info, schedules list,
players, worlds and the commands above for machine-readable output.
Set RAPTR_HOME to use a different data folder.";

/// Why a command that changes servers here is refused while the app owns them.
pub(crate) const APP_IS_OPEN: &str = "Raptr is open: do this in the app, or quit it first.";

/// What `create` and `versions` use when no egg is given.
const DEFAULT_EGG: &str = "minecraft/paper";

fn main() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let json_out = take_flag(&mut args, "--json");
    let command = args.first().cloned().unwrap_or_default();
    // `serve` logs what it does; everything else stays quiet unless RUST_LOG says.
    let default_filter = if command == "serve" { "info" } else { "warn" };
    {
        use tracing_subscriber::layer::SubscriberExt as _;
        use tracing_subscriber::util::SubscriberInitExt as _;
        tracing_subscriber::registry()
            .with(
                tracing_subscriber::EnvFilter::try_from_default_env()
                    .unwrap_or_else(|_| default_filter.into()),
            )
            .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
            // The last lines, for a crash report (`raptr serve`).
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(|| raptr_core::crash::LogTail),
            )
            .init();
    }
    if matches!(command.as_str(), "" | "help" | "--help" | "-h") {
        println!("{USAGE}");
        return Ok(());
    }
    if matches!(command.as_str(), "version" | "--version" | "-V") {
        println!("raptr {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let paths = Paths::default_location()?;

    match command.as_str() {
        "serve" => return serve(paths),
        "mcp" => std::process::exit(mcp::run(paths)),
        _ => {}
    }

    match args.first().map(String::as_str) {
        // These go through the owner's control socket.
        Some(cmd @ ("status" | "start" | "stop" | "restart" | "kill" | "send" | "console")) => {
            return remote(&paths, cmd, &args[1..], json_out);
        }
        // Listing or making servers while the app runs goes through the app, so its
        // window sees the change.
        Some(cmd @ ("list" | "create" | "import")) => {
            if let Some(client) = try_connect(&paths)? {
                return match cmd {
                    "list" => remote_list(client, json_out),
                    "import" => remote_import(client, &args[1..], json_out),
                    _ => remote_create(client, &args[1..], json_out),
                };
            }
        }
        // Players and worlds go through the owner when one runs.
        Some("players") => return commands::game::players(&paths, &args[1..], json_out),
        // Databases go through the owner when one runs.
        Some("db") => return commands::db::db(&paths, &args[1..], json_out),
        Some("worlds") => return commands::game::worlds(&paths, &args[1..], json_out),
        // Blueprints work on folders, not the app's servers.
        Some("blueprint") => return commands::blueprint::blueprint(&args[1..]),
        // Editors, terminals and AI tools need no servers loaded.
        Some("tools") => return commands::tools::list(&paths, json_out),
        Some("open") => return commands::tools::open(&paths, &args[1..]),
        Some("run") if try_connect(&paths)?.is_some() => bail!(
            "Raptr is running and owns your servers. Use `start`, `console --follow` and `send`, or quit it first."
        ),
        // These would load a second copy of your servers beside the app's.
        Some("schedules" | "addons" | "modpack" | "share" | "egg" | "network")
            if try_connect(&paths)?.is_some() =>
        {
            bail!(APP_IS_OPEN)
        }
        _ => {}
    }

    let core = Core::new(paths)?;
    match args.first().map(String::as_str) {
        Some("versions") => versions(
            &core,
            args.get(1).map_or(DEFAULT_EGG, String::as_str),
            json_out,
        ),
        Some("list") => {
            if json_out {
                let servers: Vec<Value> = core
                    .servers()
                    .iter()
                    .map(|s| control::server_json(&core, s, false))
                    .collect();
                return print_json(&Value::Array(servers));
            }
            for s in core.servers() {
                println!(
                    "{:<24} {:<20} {:<10} [ {} ]",
                    s.config.id,
                    s.config.recipe,
                    s.config.version,
                    s.state.label()
                );
            }
            Ok(())
        }
        Some("create") => create(&core, &args[1..]),
        Some("import") => import(&core, &args[1..]),
        Some("presets") => presets(&core, json_out),
        Some("addons") => addons(&core, &args[1..], json_out),
        Some("doctor") => {
            let checks = core.block_on(core.doctor());
            let word = |status| match status {
                raptr_core::server::doctor::Status::Ok => "OK  ",
                raptr_core::server::doctor::Status::Warn => "WARN",
                raptr_core::server::doctor::Status::Fail => "FAIL",
            };
            if json_out {
                let checks: Vec<Value> = checks
                    .iter()
                    .map(|c| {
                        json!({
                            "status": word(c.status).trim().to_lowercase(),
                            "title": c.title,
                            "detail": c.detail,
                            "fix": c.fix,
                        })
                    })
                    .collect();
                return print_json(&Value::Array(checks));
            }
            for check in checks {
                println!("[{}] {}: {}", word(check.status), check.title, check.detail);
                if let Some(fix) = check.fix {
                    println!("       Fix: {fix}");
                }
            }
            Ok(())
        }
        Some("modpack") => modpack(&core, &args[1..]),
        Some("schedules") => schedules(&core, &args[1..], json_out),
        Some("containers" | "docker") => commands::tools::containers(&core, &args[1..]),
        Some("library") => library(&core, &args[1..]),
        Some("egg") => commands::egg::egg(&core, &args[1..]),
        Some("network") => {
            match raptr_core::integrations::network::lan_ip() {
                Some(ip) => println!("LAN address:    {ip}"),
                None => println!("LAN address:    not connected"),
            }
            match core.block_on(core.router_info()) {
                Ok(info) => {
                    println!("Router address: {}", info.external_ip);
                    if info.behind_cgnat {
                        println!(
                            "Your internet provider shares this address with others (CGNAT); port forwarding can't reach you."
                        );
                    }
                }
                Err(e) => println!("Router:         {e}"),
            }
            Ok(())
        }
        Some("share") => share(&core, &args[1..]),
        Some("run") => run(&core, args.get(1).context("which server? see `list`")?),
        _ => bail!("no command called {command}; see `raptr help`"),
    }
}

/// Removes `name` from `args`, saying whether it was there.
fn take_flag(args: &mut Vec<String>, name: &str) -> bool {
    let before = args.len();
    args.retain(|a| a != name);
    args.len() != before
}

fn print_json(value: &Value) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

#[cfg(test)]
mod tests {
    /// `raptr help` names every `raptr blueprint` subcommand its own help has.
    #[test]
    fn help_lists_every_blueprint_subcommand() {
        let usage = super::USAGE
            .split("raptr blueprint")
            .nth(1)
            .and_then(|s| s.split("raptr library").next())
            .expect("raptr blueprint in the help");
        for line in super::commands::blueprint::HELP.lines() {
            if let Some(sub) = line
                .strip_prefix("raptr blueprint ")
                .and_then(|r| r.split_whitespace().next())
            {
                assert!(usage.contains(sub), "`raptr help` lacks blueprint {sub}");
            }
        }
    }
}

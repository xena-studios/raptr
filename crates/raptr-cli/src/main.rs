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

  raptr recipes                   List the kinds of server you can make
  raptr versions [recipe]         List versions (default recipe: minecraft-paper)
  raptr list                      List your servers
  raptr network                   Show this computer's addresses (asks the router via UPnP)
  raptr addons <id> <plugin|mod|datapack> [list | search <words> | install <project>
                | update <file> | remove <file> | disable <file> | enable <file>]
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
  raptr docker                    Check whether Docker is running
  raptr import-egg <file.json>    Import a Pterodactyl egg as a recipe (runs in Docker)
  raptr library [words]           Search the server library (every game and app Raptr can make)
  raptr library create <entry> <name> [--set KEY=VALUE]... [--accept-eula]
                                  Make a server from the library (e.g. minecraft/quilt)
  raptr create <name> [--recipe <id> | --preset <id>] [--version <v>] [--set KEY=VALUE]...
                [--backend native|docker] [--accept-eula]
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

Add --json to recipes, versions, list, doctor, tools, addons list/search, schedules list,
players, worlds and the commands above for machine-readable output.
Set RAPTR_HOME to use a different data folder.";

const DEFAULT_RECIPE: &str = "minecraft-paper";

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
        Some("worlds") => return commands::game::worlds(&paths, &args[1..], json_out),
        // Editors, terminals and AI tools need no servers loaded.
        Some("tools") => return commands::tools::list(&paths, json_out),
        Some("open") => return commands::tools::open(&paths, &args[1..]),
        Some("run") if try_connect(&paths)?.is_some() => bail!(
            "Raptr is running and owns your servers. Use `start`, `console --follow` and `send`, or quit it first."
        ),
        _ => {}
    }

    let core = Core::new(paths)?;
    match args.first().map(String::as_str) {
        Some("recipes") => {
            if json_out {
                return print_json(&control::list_recipes(&core)["recipes"]);
            }
            for r in core.recipes() {
                println!("{:<20} {} ({})", r.id, r.name, r.game);
            }
            Ok(())
        }
        Some("versions") => versions(
            &core,
            args.get(1).map_or(DEFAULT_RECIPE, String::as_str),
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
        Some("docker") => {
            match core.block_on(core.docker_info()) {
                Ok(info) => println!(
                    "Docker {} ({})",
                    info.version,
                    info.name.unwrap_or_default()
                ),
                Err(e) => println!("{e}"),
            }
            Ok(())
        }
        Some("library") => library(&core, &args[1..]),
        Some("import-egg") => {
            let path = args.get(1).context("which egg file?")?;
            let recipe = core.import_egg(std::path::Path::new(path))?;
            println!("Imported {} as {}.", recipe.name, recipe.id);
            if let Some(egg) = &recipe.egg
                && !egg.skipped.is_empty()
            {
                println!(
                    "These config file rules weren't imported: {}",
                    egg.skipped.join(", ")
                );
            }
            Ok(())
        }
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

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
  raptr serve --guest <app>       The same, started by another app (Swoop) for itself: when the
                                  Raptr app opens, this engine hands its servers over to it.
  raptr mcp [--machine <id>] [--tools core,<group>,… | all]
                                  The MCP server for AI tools: Claude Code, Codex, … (stdio).
                                  It offers the core tools; --tools adds groups: games,
                                  databases, blueprints, network, advanced (or all)
  raptr mcp --cloud <machine> --token-file <path> [--cloud-url <url>]
                                  The same for a machine in a Raptr Cloud organisation,
                                  with an API token (or RAPTR_CLOUD_TOKEN): its tools are
                                  only what the token may do
  raptr proxy [--start]           Join stdin and stdout to this machine's engine, for
                                  `ssh <machine> raptr proxy` (--start starts it first)
  raptr update [--check]          Update this `raptr` to the newest release and restart
                                  its service (headless machines; the app updates itself)
  raptr uninstall [--purge] [--yes]
                                  Remove Raptr from this computer: the service, opening at
                                  login, Raptr in AI tools, the Cloud link and this command.
                                  Servers and backups stay unless --purge
  raptr machines [add <host> | rename <id> <name> | remove <id>]
                                  Machines this computer reaches over SSH
  raptr link [status] [--cloud <url>] [--name <name>]
                                  Link this machine to Raptr Cloud (shows a code to enter
                                  in the app), or show whether it's linked and connected
  raptr unlink                    Unlink this machine from Raptr Cloud
  raptr github [login [--with-token] | logout]
                                  Sign this machine in to GitHub, for blueprints and
                                  plugins in private repos, or show whether it is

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
                  [--profile <name>]
                | init <server-id> <folder> [--link] [--only-changes]
                | test [server] [path] [--accept-eula] [--dummy-secrets] [--timeout <minutes>]
                  [--profile <name>]
                | schema]       Servers described in Git (raptr-blueprint.toml): check one,
                                  lock its plugins, put one of its servers into a folder,
                                  save one of yours as a blueprint, or boot-test it
                                  (`raptr blueprint` for details)
  raptr library [words]           Search the server library (every game and app Raptr can make)
  raptr library create <entry> <name> [--set KEY=VALUE]... [--accept-eula]
                                  Make a server from the library (e.g. minecraft/quilt)
  raptr create <name> [--egg <id> | --preset <id>] [--version <v>] [--set KEY=VALUE]...
                [--backend native|container] [--accept-eula] [--trust-native]
                [--player <name>]... [--op <name>]...
                                  Make a server from an egg (default: minecraft/paper);
                                  --player/--op let people in with a whitelist preset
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

Add --machine <id|ssh host> to the commands above (and list, create, import, players,
worlds, db and github) to drive the engine on another machine over SSH.
Add --json to versions, list, doctor, tools, addons list/search/info, schedules list,
players, worlds and the commands above for machine-readable output.
Set RAPTR_HOME to use a different data folder (by default ~/Library/Application Support/Raptr,
%LOCALAPPDATA%\\Xena Studios\\Raptr or ~/.local/share/raptr).";

/// Why a command that changes servers here is refused while the app owns them.
pub(crate) const APP_IS_OPEN: &str = "Raptr is open: do this in the app, or quit it first.";

/// What `create` and `versions` use when no egg is given.
const DEFAULT_EGG: &str = "minecraft/paper";

fn main() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let json_out = take_flag(&mut args, "--json");
    let machine = take_value(&mut args, "--machine")?;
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
    if command == "mcp" {
        let tools = take_value(&mut args, "--tools")?;
        let groups = raptr_core::protocol::parse_tool_groups(
            tools.as_deref().unwrap_or_default().split(','),
        )
        .map_err(|e| anyhow::anyhow!("--tools: {e}"))?;
        mcp::offer(groups);
    }
    if command == "mcp"
        && let Some(cloud_machine) = take_value(&mut args, "--cloud")?
    {
        if machine.is_some() {
            bail!("use --machine (over SSH) or --cloud (through Raptr Cloud), not both");
        }
        let token_file = take_value(&mut args, "--token-file")?;
        let cloud_url = take_value(&mut args, "--cloud-url")?;
        std::process::exit(mcp::run_cloud(
            &cloud_machine,
            token_file.as_deref(),
            cloud_url.as_deref(),
        ));
    }
    let paths = Paths::default_location()?;
    // A data folder a newer Raptr wrote is left alone (`raptr update` still works, to
    // catch up).
    // (`raptr uninstall` removes one from a newer Raptr too.)
    if machine.is_none() && command != "update" && command != "uninstall" {
        raptr_core::storage::version::check(paths.root())?;
    }

    if let Some(machine) = &machine {
        let target = raptr_core::integrations::machines::resolve(&paths, machine)?;
        if command == "mcp" {
            std::process::exit(mcp::run_remote(target));
        }
        if let Some(why) = local_only(&args) {
            bail!(
                "`raptr {why}` works on this computer only. Run it on the machine: ssh {} raptr {why}",
                target.host
            );
        }
        commands::remote::use_machine(target);
    }

    match command.as_str() {
        "serve" => return serve(paths, &args[1..]),
        "mcp" => std::process::exit(mcp::run(paths)),
        "proxy" => std::process::exit(commands::proxy::proxy(&paths, &args[1..])),
        "update" => return commands::update::update(&paths, &args[1..]),
        "uninstall" => return commands::uninstall::uninstall(&paths, &args[1..], json_out),
        "machines" => return commands::machines::machines(&paths, &args[1..], json_out),
        "link" => return commands::link::link(&paths, &args[1..], json_out),
        "unlink" => return commands::link::unlink(&paths),
        "github" => return commands::github::github(&paths, &args[1..], json_out),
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

/// With `--machine`, the command (and subcommand) that can't go to another machine:
/// it reads or writes files here, or runs an engine of its own.
fn local_only(args: &[String]) -> Option<String> {
    let command = args.first().map(String::as_str).unwrap_or_default();
    let sub = args.get(2).map(String::as_str).unwrap_or_default();
    let ok = match command {
        "status" | "start" | "stop" | "restart" | "kill" | "send" | "console" | "list"
        | "create" | "import" | "players" | "github" => true,
        "worlds" => !matches!(sub, "download" | "upload"),
        "db" => matches!(
            args.get(1).map(String::as_str),
            None | Some(
                "ls" | "list" | "create" | "query" | "find" | "update" | "go-back" | "reach"
            )
        ),
        _ => false,
    };
    (!ok).then(|| {
        let mut words = vec![command];
        if command == "worlds" {
            words.extend(
                args.get(1..3)
                    .into_iter()
                    .flatten()
                    .map(String::as_str)
                    .skip(1),
            );
        } else if command == "db" {
            words.extend(args.get(1).map(String::as_str));
        }
        words.join(" ")
    })
}

/// Removes `name` and the value after it from `args`.
fn take_value(args: &mut Vec<String>, name: &str) -> Result<Option<String>> {
    let Some(i) = args.iter().position(|a| a == name) else {
        return Ok(None);
    };
    let value = args
        .get(i + 1)
        .filter(|v| !v.starts_with("--"))
        .cloned()
        .with_context(|| format!("{name} needs a value"))?;
    args.drain(i..=i + 1);
    Ok(Some(value))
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
    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    /// `--machine` goes with control commands only; the rest say they're local.
    #[test]
    fn machine_works_with_control_commands_only() {
        assert_eq!(super::local_only(&args("status smp")), None);
        assert_eq!(super::local_only(&args("worlds smp list")), None);
        assert_eq!(super::local_only(&args("db ls")), None);
        assert_eq!(
            super::local_only(&args("addons smp plugin")).as_deref(),
            Some("addons")
        );
        assert_eq!(
            super::local_only(&args("worlds smp upload w.zip")).as_deref(),
            Some("worlds upload")
        );
        assert_eq!(
            super::local_only(&args("db shell main")).as_deref(),
            Some("db shell")
        );
        assert_eq!(super::local_only(&args("serve")).as_deref(), Some("serve"));
    }

    #[test]
    fn values_are_taken_out_of_the_arguments() {
        let mut a = args("list --machine box --json");
        assert_eq!(
            super::take_value(&mut a, "--machine").unwrap().as_deref(),
            Some("box")
        );
        assert_eq!(a, args("list --json"));
        assert!(super::take_value(&mut args("list --machine"), "--machine").is_err());
        assert_eq!(super::take_value(&mut a, "--machine").unwrap(), None);
    }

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

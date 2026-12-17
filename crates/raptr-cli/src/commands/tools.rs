//! `tools` (the editors, terminals and AI tools on this computer) and `open` (a
//! server's folder in one of them).

use anyhow::{Result, bail};
use raptr_core::integrations::{ai_tools, tools};
use raptr_core::runtime::docker::engine::EngineKind;
use raptr_core::storage::paths::Paths;
use raptr_core::storage::settings;
use serde_json::{Value, json};

use crate::{flag, print_json};

pub fn list(paths: &Paths, json_out: bool) -> Result<()> {
    let found = tools::detected();
    let saved = settings::load(paths);
    let editor = found
        .editor(saved.preferred_editor.as_deref())
        .map(|f| f.id);
    let terminal = found
        .terminal(saved.preferred_terminal.as_deref())
        .map(|f| f.id);
    let ai = ai_tools::statuses(
        &found,
        &ai_tools::raptr_binary(),
        &ai_tools::mcp_args(&saved.mcp_tools),
    );
    if json_out {
        let rows = |list: &[tools::Found], chosen: Option<&str>| -> Vec<Value> {
            list.iter()
                .map(|f| json!({ "id": f.id, "name": f.name, "default": Some(f.id) == chosen }))
                .collect()
        };
        return print_json(&json!({
            "editors": rows(&found.editors, editor),
            "terminals": rows(&found.terminals, terminal),
            "ai_tools": ai.iter().map(|t| json!({
                "id": t.id,
                "name": t.name,
                "installed": t.installed,
                "set_up": t.registered,
                "outdated": t.outdated,
                "config": t.config,
            })).collect::<Vec<_>>(),
        }));
    }
    let print = |title: &str, list: &[tools::Found], chosen: Option<&str>| {
        println!("{title}:");
        if list.is_empty() {
            println!("  (none found)");
        }
        for f in list {
            let mark = if Some(f.id) == chosen { "*" } else { " " };
            println!("{mark} {:<20} {}", f.id, f.name);
        }
    };
    print("Editors", &found.editors, editor);
    print("Terminals", &found.terminals, terminal);
    println!("AI tools:");
    for t in ai.iter().filter(|t| t.installed) {
        let state = match (t.registered, t.outdated) {
            (true, false) => "set up",
            (true, true) => "set up, other tool groups (set it up again)",
            _ => "not set up",
        };
        println!("  {:<20} {:<20} {state}", t.id, t.name);
    }
    println!("\n* = used by default (Settings → Your tools in the app).");
    Ok(())
}

pub fn open(paths: &Paths, args: &[String]) -> Result<()> {
    let Some(id) = args.first().filter(|a| !a.starts_with("--")) else {
        bail!("which server? see `list`");
    };
    let folder = paths.server(id);
    if !paths.config(id).is_file() && !folder.join("raptr.toml").is_file() {
        bail!("no server with id {id}");
    }
    let found = tools::detected();
    let saved = settings::load(paths);
    let terminal = flag(args, "--terminal");
    if let Some(editor) = flag(args, "--editor") {
        tools::open_in_editor(
            &found,
            Some(editor),
            saved.preferred_terminal.as_deref(),
            &folder,
            None,
        )?;
    } else if args.iter().any(|a| a == "--terminal") {
        let terminal = terminal.or(saved.preferred_terminal.as_deref());
        tools::open_terminal(&found, terminal, &folder, None)?;
    } else {
        tools::open_in_editor(
            &found,
            saved.preferred_editor.as_deref(),
            saved.preferred_terminal.as_deref(),
            &folder,
            None,
        )?;
    }
    Ok(())
}

/// `raptr containers [use <engine|auto>]`: the container engines that answer here, which
/// one Raptr uses, and picking one.
pub fn containers(core: &raptr_core::Core, args: &[String]) -> Result<()> {
    if args.first().map(String::as_str) == Some("use") {
        let Some(which) = args.get(1) else {
            bail!("which engine? auto, or one of: {}", engine_ids());
        };
        let kind = match which.as_str() {
            "auto" => None,
            id => Some(EngineKind::from_id(id).ok_or_else(|| {
                anyhow::anyhow!("no engine called {id}; one of: auto, {}", engine_ids())
            })?),
        };
        let mut settings = core.settings();
        settings.container_engine = kind.map(|k| k.id().to_string());
        core.set_settings(&settings)?;
        println!(
            "Raptr uses {}.",
            kind.map_or("the first engine that answers", EngineKind::name)
        );
        return Ok(());
    }
    let engines = core.block_on(core.container_engines());
    if engines.is_empty() {
        let status = core.block_on(core.docker_status());
        println!("{}", status.problem().unwrap_or_default());
        return Ok(());
    }
    let preferred = core.settings().container_engine;
    let in_use = core.block_on(core.docker_info()).ok().and_then(|i| i.name);
    for engine in &engines {
        let mark = if in_use.as_deref() == Some(engine.kind.name()) {
            "*"
        } else {
            " "
        };
        println!(
            "{mark} {:<16} {:<24} {:<10} {}",
            engine.kind.id(),
            engine.kind.name(),
            engine.version,
            engine.address
        );
    }
    if let Some(kind) = preferred.as_deref().and_then(EngineKind::from_id)
        && !engines.iter().any(|e| e.kind == kind)
    {
        println!(
            "\n{} isn't answering, so Raptr uses another engine.",
            kind.name()
        );
    }
    println!(
        "\n* in use ({}). `raptr containers use <engine|auto>` picks one.",
        preferred.as_deref().unwrap_or("auto")
    );
    Ok(())
}

fn engine_ids() -> String {
    EngineKind::ALL
        .iter()
        .map(|k| k.id())
        .collect::<Vec<_>>()
        .join(", ")
}

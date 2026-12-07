//! `tools` (the editors, terminals and AI tools on this computer) and `open` (a
//! server's folder in one of them).

use anyhow::{Result, bail};
use raptr_core::integrations::{ai_tools, tools};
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
    let ai = ai_tools::statuses(&found, &ai_tools::raptr_binary());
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
        let state = if t.registered { "set up" } else { "not set up" };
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
    if !folder.join("raptr.toml").is_file() {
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

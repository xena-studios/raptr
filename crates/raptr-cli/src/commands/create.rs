//! Making servers: `versions`, `create`, `presets`, `import`, `library` and `modpack`.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use raptr_core::model::BackendKind;
use raptr_core::{Core, Event, NewServer, ServerState};
use serde_json::json;

use crate::{DEFAULT_EGG, flag, print_json};

/// `raptr versions [egg]`: the versions an egg that runs on this computer offers.
pub(crate) fn versions(core: &Core, egg: &str, json_out: bool) -> Result<()> {
    let recipe = core.egg_recipe(egg, Some(BackendKind::Native))?;
    let versions = core.block_on(core.versions(&recipe.id))?;
    let stable: Vec<&str> = versions
        .iter()
        .filter(|v| v.stable)
        .take(30)
        .map(|v| v.id.as_str())
        .collect();
    if json_out {
        return print_json(&json!(stable));
    }
    for v in stable {
        println!("{v}");
    }
    Ok(())
}

pub(crate) fn create(core: &Core, args: &[String]) -> Result<()> {
    let name = args
        .first()
        .filter(|a| !a.starts_with("--"))
        .context("give the server a name")?;
    let preset = match flag(args, "--preset") {
        Some(id) => Some(
            raptr_core::catalog::presets::get(id)
                .with_context(|| format!("no preset called {id}; see `presets`"))?,
        ),
        None => None,
    };
    let backend = backend_flag(args)?;
    let egg = preset
        .as_ref()
        .map(|p| p.egg.as_str())
        .or(flag(args, "--egg"))
        .unwrap_or(DEFAULT_EGG);
    let recipe = match &preset {
        Some(preset) => core
            .recipe(&preset.recipe())
            .with_context(|| format!("{} doesn't run on this computer", preset.name))?,
        None => core.egg_recipe(egg, backend)?,
    };
    let recipe_id = recipe.id.as_str();
    // An imported egg's own commands, run on this computer: say what they are first.
    let trust_native = match core.native_egg_warning(&recipe) {
        Some(warning) if !args.iter().any(|a| a == "--trust-native") => {
            bail!("{warning} If you do, add --trust-native.")
        }
        Some(_) => true,
        None => false,
    };
    let accepted = args.iter().any(|a| a == "--accept-eula");
    if let Some(eula) = recipe.eula.filter(|_| !accepted) {
        bail!(
            "{} needs the {} accepted. Read {}, then add --accept-eula.",
            recipe.name,
            eula.title(),
            eula.url()
        );
    }
    let version = match flag(args, "--version") {
        Some(v) => v.to_string(),
        None => core
            .block_on(core.versions(recipe_id))?
            .into_iter()
            .find(|v| v.stable)
            .map(|v| v.id)
            .unwrap_or_default(),
    };
    let values = set_values(args)?;
    let new = NewServer {
        name: name.clone(),
        recipe: recipe_id.to_string(),
        version,
        values,
        eula_accepted: accepted,
        backend,
        modpack: None,
        loader_version: None,
        trust_native,
    };
    let players = raptr_core::server::FirstPlayers {
        allow: every(args, "--player"),
        operators: every(args, "--op"),
    };
    let hint = preset
        .as_ref()
        .is_some_and(|p| p.turns_whitelist_on() && players.is_empty());
    let id = match preset {
        Some(preset) => core.create_from_preset_with(&preset.id, new, players)?,
        None if !players.is_empty() => {
            bail!("--player and --op come with a preset; add players with `raptr players` later")
        }
        None => core.create_from_egg(egg, new)?,
    };
    wait_installed(core, &id)?;
    if hint {
        empty_whitelist_hint(&id);
    }
    Ok(())
}

/// The folder or archive `raptr import` was given, as a full path.
pub(crate) fn import_source(args: &[String]) -> Result<std::path::PathBuf> {
    let path = args
        .first()
        .filter(|a| !a.starts_with("--"))
        .context("which server folder, .zip or .tar.gz?")?;
    std::fs::canonicalize(path).with_context(|| format!("can't find {path}"))
}

/// `raptr import <folder|archive>`: brings an existing server in (see `Core::import_path`).
pub(crate) fn import(core: &Core, args: &[String]) -> Result<()> {
    let path = import_source(args)?;
    let (id, plan) = core.block_on(core.import_path(
        &path,
        flag(args, "--name").map(str::to_string),
        flag(args, "--version").map(str::to_string),
        args.iter().any(|a| a == "--accept-eula"),
    ))?;
    if plan.raptr_export {
        println!("Imported {id}, a server exported from Raptr.");
        return Ok(());
    }
    println!("Found {}.", plan.summary());
    for note in &plan.detected.notes {
        println!("{note}");
    }
    wait_installed(core, &id)
}

/// `raptr presets`: the ready-made setups `create --preset` takes.
pub(crate) fn presets(core: &Core, json_out: bool) -> Result<()> {
    let presets = core.presets();
    if json_out {
        let list: Vec<_> = presets
            .iter()
            .map(|p| json!({ "id": p.id, "name": p.name, "description": p.description, "egg": p.egg }))
            .collect();
        return print_json(&json!(list));
    }
    for p in presets {
        println!("{:<24} {:<30} {}", p.id, p.name, p.description);
    }
    Ok(())
}

pub(crate) fn library(core: &Core, args: &[String]) -> Result<()> {
    if args.first().map(String::as_str) != Some("create") {
        let query = args.join(" ");
        for entry in core.library().iter().filter(|e| e.matches(&query)) {
            let how = match (entry.native.is_some(), entry.container) {
                (true, true) => "native, container",
                (true, false) => "native",
                _ => "container",
            };
            let note = entry.arch_fit().note().unwrap_or_default();
            println!(
                "{:<32} {:<28} {:<10} {how:<18} {note}",
                entry.id,
                entry.name,
                entry.category.label()
            );
        }
        return Ok(());
    }
    let id = args.get(1).context("which entry? see `library`")?;
    let name = args
        .get(2)
        .filter(|a| !a.starts_with("--"))
        .context("give the server a name")?;
    let backend = backend_flag(args)?;
    let recipe = core.library_recipe(id, backend)?;
    let accepted = args.iter().any(|a| a == "--accept-eula");
    if let Some(eula) = recipe.eula.filter(|_| !accepted) {
        bail!(
            "{} needs the {} accepted. Read {}, then add --accept-eula.",
            recipe.name,
            eula.title(),
            eula.url()
        );
    }
    let version = if recipe.provider.has_versions() {
        core.block_on(core.versions(&recipe.id))?
            .into_iter()
            .find(|v| v.stable)
            .map(|v| v.id)
            .unwrap_or_default()
    } else {
        String::new()
    };
    let new = NewServer {
        name: name.clone(),
        recipe: recipe.id.clone(),
        version,
        values: set_values(args)?,
        eula_accepted: accepted,
        backend,
        modpack: None,
        loader_version: None,
        trust_native: false,
    };
    let id = core.create_from_library(id, new)?;
    wait_installed(core, &id)
}

/// Prints the install's console lines until it finishes.
fn wait_installed(core: &Core, id: &str) -> Result<()> {
    let events = core.events();
    core.block_on(async {
        while let Ok(event) = events.recv().await {
            match event {
                Event::Console { line, .. } => println!("{}", line.text),
                Event::StateChanged {
                    state: ServerState::Offline,
                    ..
                } => {
                    println!("Created {id}. Start it with: raptr run {id}");
                    return Ok(());
                }
                Event::StateChanged {
                    state: ServerState::InstallFailed,
                    error,
                    ..
                } => {
                    bail!(error.unwrap_or_else(|| "install failed".into()))
                }
                _ => {}
            }
        }
        Ok(())
    })
}

/// Every value given with `name` (`--player Alex --player Steve`).
pub(crate) fn every(args: &[String], name: &str) -> Vec<String> {
    args.windows(2)
        .filter(|w| w[0] == name && !w[1].starts_with("--"))
        .map(|w| w[1].clone())
        .collect()
}

/// After making a server from a preset that turns the whitelist on with nobody on it.
pub(crate) fn empty_whitelist_hint(id: &str) {
    println!(
        "The whitelist is on and nobody is on it yet. Let players in with:\n  raptr players {id} whitelist add <name>"
    );
}

pub(crate) fn set_values(args: &[String]) -> Result<BTreeMap<String, String>> {
    let mut values = BTreeMap::new();
    for (i, arg) in args.iter().enumerate() {
        if arg == "--set" {
            let pair = args.get(i + 1).context("--set needs KEY=VALUE")?;
            let (k, v) = pair.split_once('=').context("--set needs KEY=VALUE")?;
            values.insert(k.to_string(), v.to_string());
        }
    }
    Ok(values)
}

pub(crate) fn modpack(core: &Core, args: &[String]) -> Result<()> {
    use raptr_core::minecraft::modpack::Sort;
    match args.first().map(String::as_str) {
        Some("versions") => {
            let project = args.get(1).context("which project id?")?;
            for v in core.block_on(core.modpack_versions(project))? {
                println!(
                    "{:<10} {:<24} MC {:<10} {:<10} {}",
                    v.id,
                    v.version_number,
                    v.game_versions.join(","),
                    v.loaders.join(","),
                    v.version_type
                );
            }
        }
        Some("plan") => {
            let plan =
                core.block_on(core.modpack_plan(args.get(1).context("which version id?")?))?;
            println!(
                "{} {}\n  recipe:    {}\n  minecraft: {}\n  loader:    {} {}\n  memory:    {} MB\n  files:     {} for the server ({} client-only skipped)",
                plan.modpack.title,
                plan.modpack.version_number,
                plan.recipe,
                plan.minecraft,
                plan.loader.label(),
                plan.loader_version,
                plan.memory,
                plan.server_files,
                plan.client_only
            );
        }
        Some("create") => {
            let name = args
                .get(1)
                .filter(|a| !a.starts_with("--"))
                .context("give the server a name")?;
            let version = args.get(2).context("which modpack version id?")?;
            let plan = core.block_on(core.modpack_plan(version))?;
            let mut values = set_values(args)?;
            values
                .entry("MEMORY".into())
                .or_insert_with(|| plan.memory.to_string());
            println!(
                "{} {}: {} {} on Minecraft {}",
                plan.modpack.title,
                plan.modpack.version_number,
                plan.loader.label(),
                plan.loader_version,
                plan.minecraft
            );
            let id = core.create(NewServer {
                name: name.clone(),
                recipe: plan.recipe.clone(),
                version: plan.minecraft.clone(),
                values,
                eula_accepted: args.iter().any(|a| a == "--accept-eula"),
                backend: None,
                modpack: Some(plan.modpack.clone()),
                loader_version: Some(plan.loader_version.clone()),
                trust_native: false,
            })?;
            wait_installed(core, &id)?;
        }
        Some("search") => search_modpacks(core, &args[1..], Sort::Relevance)?,
        _ => search_modpacks(core, args, Sort::Downloads)?,
    }
    Ok(())
}

fn search_modpacks(
    core: &Core,
    args: &[String],
    default: raptr_core::minecraft::modpack::Sort,
) -> Result<()> {
    use raptr_core::minecraft::modpack::Sort;
    let sort = match flag(args, "--sort") {
        None => default,
        Some("popular") => Sort::Downloads,
        Some("new") => Sort::Newest,
        Some("relevant") => Sort::Relevance,
        Some(other) => bail!("--sort is relevant, popular or new, not {other}"),
    };
    let mut words = Vec::new();
    let mut skip = false;
    for arg in args {
        if std::mem::take(&mut skip) {
            continue;
        }
        if arg == "--sort" {
            skip = true;
        } else {
            words.push(arg.as_str());
        }
    }
    for hit in core.block_on(core.search_modpacks(&words.join(" "), sort))? {
        let loaders: Vec<&str> = hit.loaders().iter().map(|l| l.label()).collect();
        println!(
            "{:<10} {:<36} {:>10} downloads  {:<18} {}",
            hit.project_id,
            hit.title,
            hit.downloads,
            loaders.join(","),
            hit.author
        );
    }
    Ok(())
}

/// `--backend native|container` (`docker` works too); unset lets Raptr pick.
fn backend_flag(args: &[String]) -> Result<Option<BackendKind>> {
    Ok(match flag(args, "--backend") {
        None => None,
        Some("native") => Some(BackendKind::Native),
        Some("container" | "docker") => Some(BackendKind::Docker),
        Some(other) => bail!("--backend is native or container, not {other}"),
    })
}

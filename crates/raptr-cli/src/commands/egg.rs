//! `raptr egg`: import, export and check eggs.

use std::path::Path;

use anyhow::{Context, Result, bail};
use raptr_core::Core;
use raptr_core::catalog::egg::{self, Egg, ptdl};

pub(crate) fn egg(core: &Core, args: &[String]) -> Result<()> {
    match args.first().map(String::as_str) {
        Some("import") => {
            let path = args
                .get(1)
                .context("which egg? a file, an egg's folder or an https:// address")?;
            let (recipe, notes) = if is_url(path) {
                core.block_on(core.import_egg_from_url(path))?
            } else {
                core.import_egg(Path::new(path))?
            };
            println!("Imported {} as {}.", recipe.name, recipe.id);
            for note in notes {
                println!("  {note}");
            }
            Ok(())
        }
        Some("export") => {
            let what = args.get(1).context(
                "which egg? a library id (minecraft/paper), an imported egg's id, or a folder",
            )?;
            let plain = args.iter().any(|a| a == "--plain");
            let out = flag(args, "--out");
            let (egg, install) = find(core, what)?;
            let json = ptdl::export(&egg, install.as_deref(), plain);
            match out {
                Some(file) => {
                    std::fs::write(&file, json).with_context(|| format!("writing {file}"))?;
                    println!("Wrote {} as PTDL_v2 to {file}.", egg.name);
                }
                None => print!("{json}"),
            }
            Ok(())
        }
        Some("check") => {
            let path = args
                .get(1)
                .context("which egg? a file or an egg's folder")?;
            check(Path::new(path))
        }
        _ => {
            println!(
                "raptr egg import <file|folder|url> Import a Pterodactyl, Pelican or Raptr egg\n\
                 raptr egg export <id|folder> [--plain] [--out <file.json>]\n\
                 \x20                                  Write it as Pterodactyl JSON (PTDL_v2)\n\
                 raptr egg check <file|folder>      Check an egg before sharing it"
            );
            Ok(())
        }
    }
}

/// A web address rather than a path. `http://` goes to the importer too, which says
/// why it must be https.
fn is_url(arg: &str) -> bool {
    let lower = arg.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

/// An egg by folder or file path, library id (`minecraft/paper`) or imported egg id.
fn find(core: &Core, what: &str) -> Result<(Egg, Option<String>)> {
    let path = Path::new(what);
    if path.exists() {
        let imported = egg::read_any(path).map_err(anyhow::Error::msg)?;
        return Ok((imported.egg, imported.install));
    }
    if let Ok(found) = raptr_core::catalog::library::egg(what) {
        let install =
            raptr_core::catalog::library::install_script(what, &found).map(str::to_string);
        return Ok((found, install));
    }
    let dir = core.paths().eggs().join(what);
    if dir.is_dir() {
        return egg::read_folder(&dir).map_err(anyhow::Error::msg);
    }
    bail!("no egg called {what}: try a library id like minecraft/paper, or a folder")
}

fn check(path: &Path) -> Result<()> {
    let imported = egg::read_any(path).map_err(anyhow::Error::msg)?;
    let recipe = egg::compile(&imported.egg, imported.install.as_deref(), None)
        .map_err(anyhow::Error::msg)?;
    let egg = &imported.egg;
    println!("{}: ok", egg.name);
    println!(
        "  {} image(s), {} variable(s), {}",
        egg.docker_images.len(),
        egg.variables.len(),
        match &imported.install {
            Some(script) => format!("an install script ({} lines)", script.lines().count()),
            None => "no install script".into(),
        }
    );
    let mut warnings = imported.notes.clone();
    if let Some(parts) = &recipe.egg
        && !parts.skipped.is_empty()
    {
        warnings.push(format!(
            "Config file rules Raptr can't apply: {}",
            parts.skipped.join(", ")
        ));
    }
    if egg.raptr.arch.is_empty() {
        warnings.push("raptr.arch is empty: say which CPUs it runs on (amd64, arm64).".into());
    }
    if path.is_dir()
        && let Some(file) = egg.install_file()
    {
        match std::process::Command::new("shellcheck")
            .args(["-S", "warning", "-s", "bash"])
            .arg(path.join(file))
            .output()
        {
            Ok(out) if !out.status.success() => warnings.push(format!(
                "shellcheck:\n{}",
                String::from_utf8_lossy(&out.stdout).trim_end()
            )),
            Ok(_) => {}
            Err(_) => {
                warnings.push("shellcheck isn't installed, so install.sh wasn't linted.".into())
            }
        }
    }
    for warning in &warnings {
        println!("  warning: {warning}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::is_url;

    #[test]
    fn web_addresses_go_to_the_url_importer() {
        assert!(is_url("https://example.com/egg-paper.json"));
        assert!(is_url("HTTPS://example.com/egg.json"));
        assert!(is_url("http://example.com/egg.json"));
        assert!(!is_url("egg-paper.json"));
        assert!(!is_url("./https/egg.json"));
        assert!(!is_url("C:\\eggs\\egg.json"));
    }
}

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
                .iter()
                .skip(1)
                .find(|a| !a.starts_with("--"))
                .context("which egg? a file or an egg's folder")?;
            let strict = args.iter().any(|a| a == "--strict");
            check(Path::new(path), strict)
        }
        _ => {
            println!(
                "raptr egg import <file|folder|url> Import a Pterodactyl, Pelican or Raptr egg\n\
                 raptr egg export <id|folder> [--plain] [--out <file.json>]\n\
                 \x20                                  Write it as Pterodactyl JSON (PTDL_v2)\n\
                 raptr egg check <file|folder> [--strict]\n\
                 \x20                                  Check an egg before sharing it; --strict\n\
                 \x20                                  also fails on warnings (shellcheck)"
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

/// Checks an egg the way the library test checks its own: both sides compile, start
/// commands only use values it has, images are image names, ports don't clash, and
/// install.sh passes shellcheck. Problems fail it; warnings (shellcheck's among them)
/// fail it with `--strict`.
fn check(path: &Path, strict: bool) -> Result<()> {
    let imported = egg::read_any(path).map_err(anyhow::Error::msg)?;
    let egg = &imported.egg;
    let folder = if path.is_dir() {
        Some(path.to_path_buf())
    } else if path.file_name().is_some_and(|n| n == egg::EGG_FILE) {
        path.parent().map(Path::to_path_buf)
    } else {
        None
    };
    let library_id = raptr_core::catalog::library::id_of(egg, folder.as_deref());
    let hints = library_id.map(raptr_core::catalog::library::hints);
    let problems = egg::lint::problems(egg, imported.install.as_deref(), hints);

    let mut warnings = imported.notes.clone();
    // Rules Pterodactyl has and Raptr doesn't (conditional ones): kept for exports.
    let mut notes = Vec::new();
    if !egg.docker_images.is_empty()
        && let Ok(recipe) = egg::compile(egg, imported.install.as_deref(), None)
        && let Some(parts) = &recipe.egg
        && !parts.skipped.is_empty()
    {
        notes.push(format!(
            "Config file rules Raptr can't apply (Pterodactyl still can): {}",
            parts.skipped.join(", ")
        ));
    }
    if egg.raptr.arch.is_empty() && !egg.docker_images.is_empty() {
        warnings.push("raptr.arch is empty: say which CPUs it runs on (amd64, arm64).".into());
    }
    if let (Some(dir), Some(file)) = (&folder, egg.install_file()) {
        match std::process::Command::new("shellcheck")
            .args(["-S", "warning", "-s", "bash"])
            .arg(dir.join(file))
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

    println!(
        "{}: {}",
        egg.name,
        if problems.is_empty() {
            "ok"
        } else {
            "problems"
        }
    );
    println!(
        "  {} image(s), {} variable(s), {}{}",
        egg.docker_images.len(),
        egg.variables.len(),
        match &imported.install {
            Some(script) => format!("an install script ({} lines)", script.lines().count()),
            None => "no install script".into(),
        },
        match (egg.native.is_some(), egg.docker_images.is_empty()) {
            (true, true) => ", runs on this computer only (native:)",
            (true, false) => ", runs on this computer too (native:)",
            _ => "",
        }
    );
    for problem in &problems {
        println!("  problem: {problem}");
    }
    for warning in &warnings {
        println!("  warning: {warning}");
    }
    for note in &notes {
        println!("  note: {note}");
    }
    if !problems.is_empty() {
        bail!("{} problem(s) to fix", problems.len());
    }
    if strict && !warnings.is_empty() {
        bail!("{} warning(s), and --strict was given", warnings.len());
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

    use super::*;

    fn library(id: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../eggs")
            .join(id)
    }

    #[test]
    fn native_only_eggs_and_egg_yaml_paths_pass() {
        check(&library("minecraft/custom-java"), true).unwrap();
        check(&library("minecraft/custom-java/egg.yaml"), false).unwrap();
    }

    #[test]
    fn a_native_command_through_a_shell_fails() {
        let dir = tempfile::tempdir().unwrap();
        let text = std::fs::read_to_string(library("minecraft/custom-java/egg.yaml"))
            .unwrap()
            .replace("command: '{{java}} -Xms", "command: 'cmd /c {{java}} -Xms");
        std::fs::write(dir.path().join("egg.yaml"), text).unwrap();
        let e = check(dir.path(), false).unwrap_err();
        assert!(e.to_string().contains("problem"), "{e}");
    }
}

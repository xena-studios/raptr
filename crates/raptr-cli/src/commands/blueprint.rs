//! `raptr blueprint`: check a blueprint, lock its plugins, and apply one of its
//! servers to a folder (for CI, a test machine, or a panel's install). Nothing here
//! needs the app's servers.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use raptr_core::blueprint::apply::{self, ChangeKind, Options, State, Target, What};
use raptr_core::blueprint::{self, Loaded, lock};

pub(crate) const HELP: &str = "\
raptr blueprint check [path]       Check a blueprint (raptr-blueprint.toml) and its lock
raptr blueprint lock [path] [--update]
                                   Pin every plugin to an exact file in raptr-blueprint.lock;
                                   --update looks for newer versions of each
raptr blueprint apply <server> <folder> [path] [--locked] [--dry-run] [--take <file>]...
                                   Put one of its servers into a folder: copies, merges,
                                   plugins and filled-in templates (values from the
                                   environment, or the folder's .env)
raptr blueprint init <server-id> <folder> [--link]
                                   Save one of your servers as a blueprint in a new folder:
                                   its egg, plugins (pinned), configs and secrets taken out
raptr blueprint schema             The JSON Schema, for editors

[path] is the repo or the blueprint file; default: here. The blueprint is looked for at
the top, then in server/ and deploy/.";

pub(crate) fn blueprint(args: &[String]) -> Result<()> {
    let rest: Vec<&String> = args
        .iter()
        .skip(1)
        .filter(|a| !a.starts_with("--"))
        .collect();
    match args.first().map(String::as_str) {
        Some("check") => check(rest.first().map(|s| s.as_str())),
        Some("lock") => lock_cmd(
            rest.first().map(|s| s.as_str()),
            args.iter().any(|a| a == "--update"),
        ),
        Some("apply") => {
            let server = rest
                .first()
                .context("which server? its name in the blueprint")?;
            let folder = rest.get(1).context("which folder? where the server goes")?;
            let take: BTreeSet<String> = args
                .windows(2)
                .filter(|w| w[0] == "--take")
                .map(|w| w[1].clone())
                .collect();
            let path = rest.get(2).map(|s| s.as_str());
            apply_cmd(
                server,
                Path::new(folder.as_str()),
                path,
                args.iter().any(|a| a == "--locked"),
                args.iter().any(|a| a == "--dry-run"),
                take,
            )
        }
        Some("init") => {
            let id = rest
                .first()
                .context("which server? its id, from `raptr list`")?;
            let folder = rest
                .get(1)
                .context("which folder? a new one for the blueprint")?;
            init(
                id,
                Path::new(folder.as_str()),
                args.iter().any(|a| a == "--link"),
            )
        }
        Some("schema") => {
            print!("{}", blueprint::schema());
            Ok(())
        }
        _ => {
            println!("{HELP}");
            Ok(())
        }
    }
}

fn load(path: Option<&str>) -> Result<Loaded> {
    let start = PathBuf::from(path.unwrap_or("."));
    let file = blueprint::find(&start).with_context(|| {
        format!(
            "no {} in {} (looked at the top, server/ and deploy/)",
            blueprint::FILE,
            start.display()
        )
    })?;
    Ok(Loaded::read(&file)?)
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?)
}

fn http() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .user_agent(raptr_core::USER_AGENT)
        .build()?)
}

fn check(path: Option<&str>) -> Result<()> {
    let loaded = load(path)?;
    let b = &loaded.blueprint;
    println!(
        "{}: ok ({} server{}, {} plugin{})",
        b.name.as_deref().unwrap_or(blueprint::FILE),
        b.servers.len(),
        if b.servers.len() == 1 { "" } else { "s" },
        b.plugins.len(),
        if b.plugins.len() == 1 { "" } else { "s" },
    );
    let mut stale = Vec::new();
    for (name, server) in &b.servers {
        let (_, fit) = loaded.fit(name);
        for plugin in &server.plugins {
            let Some(p) = b.plugins.get(plugin) else {
                continue;
            };
            if lock::lockable(p)
                && loaded
                    .lock
                    .get(name, plugin, &lock::wants(p, &fit))
                    .is_none()
            {
                stale.push(format!("{name}'s {plugin}"));
            }
        }
    }
    if !stale.is_empty() {
        println!(
            "Not in {} as asked for: {}. Run `raptr blueprint lock`.",
            lock::LOCK_FILE,
            stale.join(", ")
        );
        std::process::exit(1);
    }
    Ok(())
}

fn lock_cmd(path: Option<&str>, update: bool) -> Result<()> {
    let loaded = load(path)?;
    let http = http()?;
    let (lock, changes) = runtime()?.block_on(lock::lock(
        &http,
        &loaded.blueprint,
        &loaded.lock,
        |server| loaded.fit(server).1,
        update,
    ))?;
    let path = loaded.lock_path();
    if lock == loaded.lock && path.is_file() {
        println!("{} is up to date.", lock::LOCK_FILE);
        return Ok(());
    }
    std::fs::write(&path, lock.to_text()).with_context(|| format!("writing {}", path.display()))?;
    if changes.is_empty() {
        println!("Wrote {}.", path.display());
    } else {
        println!("Wrote {}:", path.display());
        for c in changes {
            println!("  {c}");
        }
    }
    Ok(())
}

/// What a folder applied by the CLI remembers between runs.
const STATE_FILE: &str = ".raptr-blueprint.json";

fn apply_cmd(
    server: &str,
    folder: &Path,
    path: Option<&str>,
    locked: bool,
    dry_run: bool,
    take: BTreeSet<String>,
) -> Result<()> {
    let loaded = load(path)?;
    std::fs::create_dir_all(folder).with_context(|| format!("making {}", folder.display()))?;
    let folder = folder.canonicalize()?;
    let state_path = folder.join(STATE_FILE);
    let old: State = match std::fs::read_to_string(&state_path) {
        Ok(text) => serde_json::from_str(&text).context("reading .raptr-blueprint.json")?,
        Err(_) => State::default(),
    };
    let env_file = read_env(&folder.join(".env"));
    let values = |name: &str| {
        std::env::var(name)
            .ok()
            .filter(|v| !v.is_empty())
            .or_else(|| {
                env_file
                    .iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.clone())
            })
    };
    let (plugin_dir, fit) = loaded.fit(server);
    let cache = std::env::temp_dir().join("raptr-blueprint-cache");
    let token = lock::github_token();
    let http = http()?;
    let plan = runtime()?.block_on(apply::plan(
        &http,
        &loaded.root,
        &loaded.blueprint,
        &loaded.lock,
        &Target {
            name: server,
            folder: &folder,
            plugin_dir,
            fit,
        },
        &old,
        &Options {
            cache,
            github_token: token,
            commit: checkout_commit(&loaded.root),
            locked,
            take,
            values: Some(&values),
        },
    ))?;
    for c in &plan.changes {
        let mark = match c.change {
            ChangeKind::Add => "+",
            ChangeKind::Update => "~",
            ChangeKind::Remove => "-",
            ChangeKind::ChangedOnServer => "!",
        };
        let from = match &c.from {
            What::Plugin { name, version } => match version {
                Some(v) => format!("  ({name} {v})"),
                None => format!("  ({name})"),
            },
            What::Merge => "  (merged)".into(),
            What::Seed => "  (seeded)".into(),
            What::Template => "  (filled in)".into(),
            _ => String::new(),
        };
        let note = if c.change == ChangeKind::ChangedOnServer {
            "  changed here since the last apply: kept (--take it to replace)"
        } else {
            ""
        };
        println!("{mark} {}{from}{note}", c.path);
    }
    for n in &plan.notes {
        println!("Note: {n}");
    }
    if plan.is_empty() {
        println!("Nothing to change.");
    } else if dry_run {
        println!("(dry run: nothing written)");
        return Ok(());
    } else {
        apply::apply(&plan, &folder, None)?;
    }
    if !dry_run {
        let text = serde_json::to_string_pretty(&plan.state)?;
        std::fs::write(&state_path, text)?;
    }
    if plan
        .changes
        .iter()
        .any(|c| c.change == ChangeKind::ChangedOnServer)
    {
        bail!("some files were changed here since the last apply and were kept");
    }
    Ok(())
}

/// `KEY=value` lines; `#` comments; quotes around the value are dropped.
fn read_env(path: &Path) -> Vec<(String, String)> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let (k, v) = l.trim_start_matches("export ").split_once('=')?;
            let v = v.trim();
            let v = v
                .strip_prefix('"')
                .and_then(|x| x.strip_suffix('"'))
                .or_else(|| v.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
                .unwrap_or(v);
            Some((k.trim().to_string(), v.to_string()))
        })
        .collect()
}

fn init(id: &str, folder: &Path, link: bool) -> Result<()> {
    let paths = raptr_core::storage::paths::Paths::default_location()?;
    if crate::commands::remote::try_connect(&paths)?.is_some() {
        bail!(crate::APP_IS_OPEN);
    }
    let core = raptr_core::Core::new(paths)?;
    let folder = std::path::absolute(folder)?;
    let saved = core.block_on(core.blueprint_save(id, folder, link))?;
    println!("Wrote {}", saved.file);
    println!("  {} config file(s)", saved.files.len());
    for p in &saved.plugins {
        println!("  plugin {p} (pinned)");
    }
    for j in &saved.jars {
        println!("  jar {j} (copied: not on Modrinth)");
    }
    for s in &saved.secrets {
        println!("  secret {s}");
    }
    if saved.linked {
        println!("{id} now follows it.");
    }
    Ok(())
}

/// The commit and GitHub repo of a checkout (CI's), for plugins built from it.
fn checkout_commit(root: &Path) -> Option<lock::Commit> {
    let git = |args: &[&str]| -> Option<String> {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(root)
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let sha = git(&["rev-parse", "HEAD"])?;
    let repo = std::env::var("GITHUB_REPOSITORY")
        .ok()
        .or_else(|| lock::github_repo_of(&git(&["remote", "get-url", "origin"])?))?;
    Some(lock::Commit { repo, sha })
}

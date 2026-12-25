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
                 [--profile <name>] [--dev]
                                   Put one of its servers into a folder: copies, merges,
                                   plugins and filled-in templates (values from the
                                   environment, or the folder's .env)
raptr blueprint init <server-id> <folder> [--link] [--only-changes]
                                   Save one of your servers as a blueprint in a new folder:
                                   its egg, plugins (pinned), configs and secrets taken out;
                                   --only-changes keeps only settings changed from the
                                   defaults (starts a throwaway copy once to compare)
raptr blueprint test [server] [path] [--accept-eula] [--dummy-secrets] [--timeout <minutes>]
                [--profile <name>] [--dev]
                                   Boot a throwaway copy of each server (or one) with the
                                   blueprint applied, and check it starts (its `check` lines);
                                   secrets from the environment or .env

--profile <name> uses one of the blueprint's [profiles]: what differs on some machines
(memory, heap, JVM flags, variables, port). Without it, the blueprint as written.
--dev takes each plugin that has a `dev` path from that file when it exists, as dev mode
does: for testing plugins this checkout has just built, before they're published.
raptr blueprint schema             The JSON Schema, for editors

[path] is the repo or the blueprint file; default: here. The blueprint is looked for at
the top, then in server/ and deploy/.";

/// Flags followed by a value (`--take <file>`, `--timeout <minutes>`).
const VALUE_FLAGS: &[&str] = &["--take", "--timeout", "--profile"];

/// The arguments after the subcommand that aren't flags or a flag's value.
fn positional(args: &[String]) -> Vec<&String> {
    let mut rest = Vec::new();
    let mut skip_value = false;
    for a in args.iter().skip(1) {
        if std::mem::take(&mut skip_value) {
            continue;
        }
        if a.starts_with("--") {
            skip_value = VALUE_FLAGS.contains(&a.as_str());
            continue;
        }
        rest.push(a);
    }
    rest
}

pub(crate) fn blueprint(args: &[String]) -> Result<()> {
    let rest = positional(args);
    let profile = args
        .windows(2)
        .find(|w| w[0] == "--profile")
        .map(|w| w[1].as_str());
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
                profile,
                args.iter().any(|a| a == "--dev"),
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
                args.iter().any(|a| a == "--only-changes"),
            )
        }
        Some("test") => {
            let timeout = args
                .windows(2)
                .find(|w| w[0] == "--timeout")
                .and_then(|w| w[1].parse::<u64>().ok())
                .unwrap_or(10);
            // `test <server>`, `test <path>` or `test <server> <path>`.
            let (server, path) = match rest.as_slice() {
                [] => (None, None),
                [one] if Path::new(one.as_str()).exists() => (None, Some(one.as_str())),
                [one] => (Some(one.as_str()), None),
                [one, two, ..] => (Some(one.as_str()), Some(two.as_str())),
            };
            test(
                server,
                path,
                args.iter().any(|a| a == "--accept-eula"),
                args.iter().any(|a| a == "--dummy-secrets"),
                std::time::Duration::from_secs(timeout * 60),
                profile,
                args.iter().any(|a| a == "--dev"),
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
    load_as(path, None)
}

/// [`load`], as a link with this profile sees the blueprint.
fn load_as(path: Option<&str>, profile: Option<&str>) -> Result<Loaded> {
    let start = PathBuf::from(path.unwrap_or("."));
    let file = blueprint::find(&start).with_context(|| {
        format!(
            "no {} in {} (looked at the top, server/ and deploy/)",
            blueprint::FILE,
            start.display()
        )
    })?;
    Ok(Loaded::read(&file)?.use_profile(profile)?)
}

/// This machine's GitHub sign-in (`raptr github login`), or the environment's token.
fn github_token() -> Option<String> {
    match raptr_core::storage::paths::Paths::default_location() {
        Ok(paths) => raptr_core::integrations::github::token(&paths),
        Err(_) => lock::github_token(),
    }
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
    if !b.profiles.is_empty() {
        let names: Vec<&str> = b.profiles.keys().map(String::as_str).collect();
        println!("Profiles: {}", names.join(", "));
    }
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

#[allow(clippy::too_many_arguments)]
fn apply_cmd(
    server: &str,
    folder: &Path,
    path: Option<&str>,
    locked: bool,
    dry_run: bool,
    take: BTreeSet<String>,
    profile: Option<&str>,
    dev: bool,
) -> Result<()> {
    let loaded = load_as(path, profile)?;
    std::fs::create_dir_all(folder).with_context(|| format!("making {}", folder.display()))?;
    let folder = folder.canonicalize()?;
    let state_path = folder.join(STATE_FILE);
    let old: State = match std::fs::read_to_string(&state_path) {
        Ok(text) => serde_json::from_str(&text).context("reading .raptr-blueprint.json")?,
        Err(_) => State::default(),
    };
    let env_file = read_env(&folder.join(".env"));
    let from_env = |name: &str| {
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
    // `{{db.luckperms.password}}` from LUCKPERMS_DB_PASSWORD, as a linked server gets it.
    let values = |name: &str| {
        let engine = blueprint::databases::engine_of(&loaded.blueprint, name);
        from_env(name)
            .or_else(|| blueprint::databases::env_name(name, engine).and_then(|n| from_env(&n)))
    };
    let (plugin_dir, fit) = loaded.fit(server);
    let cache = std::env::temp_dir().join("raptr-blueprint-cache");
    let token = github_token();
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
            dev,
            take,
            values: Some(&values),
            known: Default::default(),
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

fn init(id: &str, folder: &Path, link: bool, overlays: bool) -> Result<()> {
    let paths = raptr_core::storage::paths::Paths::default_location()?;
    if crate::commands::remote::try_connect(&paths)?.is_some() {
        bail!(crate::APP_IS_OPEN);
    }
    let core = raptr_core::Core::new(paths)?;
    let folder = std::path::absolute(folder)?;
    let saved = core.block_on(core.blueprint_save(id, folder, link, overlays))?;
    println!("Wrote {}", saved.file);
    println!("  {} config file(s)", saved.files.len());
    for p in &saved.plugins {
        println!("  plugin {p} (pinned)");
    }
    for j in &saved.jars {
        println!(
            "  jar {j} left out (not on Modrinth): commit it and name it with path, or give a url with sha512"
        );
    }
    for s in &saved.secrets {
        println!("  secret {s}");
    }
    for f in &saved.left_out {
        println!("  {f} left out (couldn't read it to take secrets out)");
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

/// Boots a throwaway copy of each server with the blueprint applied, and checks it
/// starts. Nothing of yours is touched: it all happens in a temporary data folder.
fn test(
    only: Option<&str>,
    path: Option<&str>,
    accept_eula: bool,
    dummy_secrets: bool,
    timeout: std::time::Duration,
    profile: Option<&str>,
    dev: bool,
) -> Result<()> {
    use raptr_core::{Event, NewServer, ServerState};
    let loaded = load_as(path, profile)?;
    let names: Vec<String> = match only {
        Some(name) => {
            if !loaded.blueprint.servers.contains_key(name) {
                bail!("the blueprint has no server {name:?}");
            }
            vec![name.to_string()]
        }
        None => loaded.blueprint.servers.keys().cloned().collect(),
    };
    let data = tempfile_dir()?;
    let core = raptr_core::Core::new(raptr_core::storage::paths::Paths::at(data.clone()))?;
    let events = core.events();
    let env_file = read_env(&loaded.root.join(".env"));
    let mut failed = Vec::new();
    for name in &names {
        println!("== {name}");
        let result = (|| -> Result<()> {
            let server = &loaded.blueprint.servers[name];
            // Its egg: the library's, or the repo's imported here.
            let egg = match &server.egg {
                blueprint::EggRef::Library(id) => id.clone(),
                blueprint::EggRef::Repo { path } => {
                    let (recipe, _) = core.import_egg(&loaded.root.join(path))?;
                    recipe.id.trim_end_matches("-native").to_string()
                }
            };
            let recipe = core.egg_recipe(&egg, None)?;
            if recipe.eula.is_some() && !accept_eula {
                bail!(
                    "{name} has a EULA (Minecraft's: https://aka.ms/MinecraftEULA). Pass --accept-eula if you accept it for this test."
                );
            }
            let port = free_port()?;
            let mut values = std::collections::BTreeMap::new();
            values.insert("PORT".to_string(), port.to_string());
            if let Some(memory) = server.memory {
                values.insert("MEMORY".to_string(), memory.to_string());
            }
            // From the egg, so one that only runs in a container is set up for that.
            let id = core.create_from_egg(
                &egg,
                NewServer {
                    name: name.clone(),
                    recipe: recipe.id.clone(),
                    version: server.version.clone().unwrap_or_default(),
                    values,
                    eula_accepted: accept_eula,
                    backend: None,
                    modpack: None,
                    loader_version: None,
                    trust_native: false,
                },
            )?;
            print!("Installing… ");
            wait(
                &core,
                &events,
                &id,
                &[ServerState::Offline],
                timeout,
                &mut Vec::new(),
            )
            .context("installing")?;
            println!("done.");

            // The blueprint, with secrets from the environment (or made up). No
            // database is made for a test: `{{db.…}}` gets stand-ins.
            let from_env = |key: &str| {
                std::env::var(key)
                    .ok()
                    .filter(|v| !v.is_empty())
                    .or_else(|| {
                        env_file
                            .iter()
                            .find(|(k, _)| k == key)
                            .map(|(_, v)| v.clone())
                    })
            };
            if !server.databases.is_empty() {
                println!(
                    "Databases ({}) aren't made for a test: their templates get stand-in values.",
                    server.databases.join(", ")
                );
            }
            let values = |key: &str| {
                from_env(key)
                    .or_else(|| {
                        let label = key.strip_prefix("db.")?.split('.').next()?;
                        if !server.databases.iter().any(|d| d == label) {
                            return None;
                        }
                        let engine = blueprint::databases::engine_of(&loaded.blueprint, key);
                        blueprint::databases::env_name(key, engine)
                            .and_then(|n| from_env(&n))
                            .or_else(|| blueprint::databases::placeholder(key, engine))
                    })
                    .or_else(|| {
                        (dummy_secrets && !key.starts_with("db.")).then(|| "test".to_string())
                    })
            };
            let folder = core.paths().server(&id);
            let (plugin_dir, fit) = loaded.fit(name);
            let plan = core.block_on(apply::plan(
                &http()?,
                &loaded.root,
                &loaded.blueprint,
                &loaded.lock,
                &Target {
                    name,
                    folder: &folder,
                    plugin_dir,
                    fit,
                },
                &State::default(),
                &Options {
                    cache: std::env::temp_dir().join("raptr-blueprint-cache"),
                    github_token: github_token(),
                    commit: checkout_commit(&loaded.root),
                    locked: false,
                    dev,
                    take: BTreeSet::new(),
                    values: Some(&values),
                    known: Default::default(),
                },
            ))?;
            apply::apply(&plan, &folder, None)?;
            println!("Applied {} change(s).", plan.changes.len());

            core.start(&id)?;
            let mut console = Vec::new();
            let started = wait(
                &core,
                &events,
                &id,
                &[ServerState::Running],
                timeout,
                &mut console,
            );
            let checks = &server.check;
            let mut missing: Vec<&String> = checks
                .iter()
                .filter(|c| !console.iter().any(|l| l.contains(c.as_str())))
                .collect();
            let began = std::time::Instant::now();
            while started.is_ok() && !missing.is_empty() && began.elapsed() < timeout {
                while let Ok(event) = events.try_recv() {
                    if let Event::Console { id: e, line } = event
                        && e == id
                    {
                        console.push(line.text);
                    }
                }
                missing.retain(|c| !console.iter().any(|l| l.contains(c.as_str())));
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            let _ = core.stop(&id);
            let _ = wait(
                &core,
                &events,
                &id,
                &[ServerState::Offline, ServerState::Crashed],
                std::time::Duration::from_secs(90),
                &mut Vec::new(),
            );
            let outcome = match (started, missing.is_empty()) {
                (Ok(()), true) => Ok(()),
                (Ok(()), false) => Err(anyhow::anyhow!(
                    "it started but never said {}",
                    missing
                        .iter()
                        .map(|m| format!("{m:?}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )),
                (Err(e), _) => Err(e),
            };
            if outcome.is_err() {
                println!("--- the last lines it wrote:");
                for line in console
                    .iter()
                    .rev()
                    .take(40)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                {
                    println!("  {line}");
                }
            }
            outcome
        })();
        match result {
            Ok(()) => println!("{name}: started and passed its checks."),
            Err(e) => {
                println!("{name}: FAILED: {e:#}");
                failed.push(name.clone());
            }
        }
    }
    let _ = std::fs::remove_dir_all(&data);
    if !failed.is_empty() {
        bail!(
            "{} of {} failed: {}",
            failed.len(),
            names.len(),
            failed.join(", ")
        );
    }
    Ok(())
}

/// Waits for one of `states`, keeping its console lines; a crash or install failure
/// ends it early.
fn wait(
    core: &raptr_core::Core,
    events: &async_channel::Receiver<raptr_core::Event>,
    id: &str,
    states: &[raptr_core::ServerState],
    timeout: std::time::Duration,
    console: &mut Vec<String>,
) -> Result<()> {
    use raptr_core::{Event, ServerState};
    let began = std::time::Instant::now();
    loop {
        let state = core.server(id).map(|s| s.state);
        if let Some(s) = state {
            if states.contains(&s) {
                return Ok(());
            }
            if matches!(s, ServerState::InstallFailed | ServerState::Crashed) {
                let why = core
                    .server(id)
                    .and_then(|s| s.last_error)
                    .unwrap_or_default();
                bail!(
                    "it {}: {why}",
                    if s == ServerState::Crashed {
                        "crashed"
                    } else {
                        "didn't install"
                    }
                );
            }
        }
        if began.elapsed() > timeout {
            bail!("timed out after {} minutes", timeout.as_secs() / 60);
        }
        match core.block_on(async {
            tokio::time::timeout(std::time::Duration::from_millis(500), events.recv()).await
        }) {
            Ok(Ok(Event::Console { id: e, line })) if e == id => {
                console.push(line.text);
            }
            _ => {}
        }
    }
}

fn free_port() -> Result<u16> {
    Ok(std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port())
}

fn tempfile_dir() -> Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("raptr-blueprint-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::positional;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_flags_value_is_not_a_positional_argument() {
        let a = args(&[
            "apply", "smp", "--take", "ops.json", "out/", "--locked", "repo/",
        ]);
        assert_eq!(positional(&a), ["smp", "out/", "repo/"]);
        let a = args(&["test", "--timeout", "5", "smp", "--accept-eula"]);
        assert_eq!(positional(&a), ["smp"]);
        let a = args(&["test", "--profile", "local", "smp"]);
        assert_eq!(positional(&a), ["smp"]);
    }
}

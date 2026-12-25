//! Linking a server to a blueprint in a Git repo, previewing and syncing it.

mod common;

use std::path::Path;
use std::process::Command;

use raptr_core::model::BlueprintLink;

use common::*;

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

const BLUEPRINT: &str = r#"
format = 1
[servers.game]
egg = "minecraft/paper"
memory = 2048
files = { copy = "server/files" }
plugins = ["core"]
secrets = ["DB_PASSWORD", "API_KEY"]

[plugins.core]
path = "jars/Core.jar"

[secrets]
DB_PASSWORD = { ask = "The database password" }
API_KEY = { generate = true }
"#;

#[test]
fn a_server_links_previews_and_syncs_from_git() {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!("no git here; skipped");
        return;
    }
    let (dir, core, id) = setup();
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "--quiet", "-b", "main"]);
    write(&repo, "server/raptr-blueprint.toml", BLUEPRINT);
    write(
        &repo,
        "server/files/config.yml.tmpl",
        "db: '${DB_PASSWORD}'\nkey: '${API_KEY}'\n",
    );
    write(&repo, "server/files/motd.txt", "hello\n");
    write(&repo, "jars/Core.jar", "core v1");
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "--quiet", "-m", "first"]);
    let url = format!("file://{}", repo.display());

    assert_eq!(
        core.block_on(core.blueprint_servers(&url, None, None))
            .unwrap()
            .servers,
        ["game"]
    );
    let link = |server: &str| BlueprintLink {
        repo: url.clone(),
        r#ref: Some("main".into()),
        path: None,
        server: server.into(),
        sync_before_start: false,
        sync_at_next_start: false,
        queued: None,
        synced: None,
        pinned: None,
        auto: Default::default(),
        latest: None,
        dev: false,
        trusted: true,
        profile: None,
    };
    assert!(
        core.block_on(core.blueprint_link(&id, link("nope")))
            .is_err()
    );

    // Linked: the preview lists what's coming and the secret to fill in.
    let preview = core
        .block_on(core.blueprint_link(&id, link("game")))
        .unwrap();
    assert_eq!(preview.subject, "first");
    let missing: Vec<&str> = preview
        .secrets
        .iter()
        .filter(|s| !s.set)
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(missing, ["DB_PASSWORD"]);
    assert!(preview.settings.iter().any(|s| s.starts_with("Memory")));
    assert!(
        core.block_on(core.blueprint_sync(&id, None, vec![], false))
            .is_err()
    );

    core.blueprint_set_secret(&id, "DB_PASSWORD", "hunter2")
        .unwrap();
    let preview = core.block_on(core.blueprint_preview(&id)).unwrap();
    let paths: Vec<&str> = preview.changes.iter().map(|c| c.path.as_str()).collect();
    assert!(
        paths.contains(&"config.yml") && paths.contains(&"plugins/Core.jar"),
        "{paths:?}"
    );

    // Synced (it's stopped, so right away).
    let out = core
        .block_on(core.blueprint_sync(&id, None, vec![], false))
        .unwrap();
    assert!(out.changed >= 4, "{out:?}");
    let folder = core.paths().server(&id);
    let config = std::fs::read_to_string(folder.join("config.yml")).unwrap();
    assert!(config.starts_with("db: 'hunter2'\nkey: '"), "{config}");
    assert_eq!(
        std::fs::read_to_string(folder.join("plugins/Core.jar")).unwrap(),
        "core v1"
    );
    let saved = core.server(&id).unwrap().config;
    assert_eq!(saved.values["MEMORY"], "2048");
    assert_eq!(saved.blueprint.unwrap().synced.unwrap().subject, "first");
    // The generated secret stays the same from sync to sync.
    let key = config.lines().nth(1).unwrap().to_string();

    // A new commit: only what changed.
    write(&repo, "jars/Core.jar", "core v2");
    git(&repo, &["commit", "--quiet", "-am", "core v2"]);
    let preview = core.block_on(core.blueprint_preview(&id)).unwrap();
    assert_eq!(preview.subject, "core v2");
    let changed: Vec<&str> = preview.changes.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(changed, ["plugins/Core.jar"]);
    core.block_on(core.blueprint_sync(&id, None, vec![], false))
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(folder.join("plugins/Core.jar")).unwrap(),
        "core v2"
    );
    let config = std::fs::read_to_string(folder.join("config.yml")).unwrap();
    assert_eq!(config.lines().nth(1).unwrap(), key);

    // Sync before every start: the start syncs first.
    write(&repo, "server/files/motd.txt", "hello again\n");
    git(&repo, &["commit", "--quiet", "-am", "motd"]);
    core.blueprint_settings(&id, Some(true), None, None, None)
        .unwrap();
    core.start(&id).unwrap();
    let mut console = Vec::new();
    wait_for(&core, raptr_core::ServerState::Running, &mut console);
    assert_eq!(
        std::fs::read_to_string(folder.join("motd.txt")).unwrap(),
        "hello again\n"
    );
    core.stop(&id).unwrap();
    wait_for(&core, raptr_core::ServerState::Offline, &mut console);

    // Unlinked: the files stay.
    core.blueprint_unlink(&id).unwrap();
    assert!(core.server(&id).unwrap().config.blueprint.is_none());
    assert!(folder.join("plugins/Core.jar").is_file());
}

#[test]
fn a_folder_on_this_computer_syncs_as_it_is() {
    let (dir, core, id) = setup();
    let repo = dir.path().join("checkout");
    write(
        &repo,
        "raptr-blueprint.toml",
        "format = 1\n[servers.game]\negg = \"minecraft/paper\"\nfiles = { copy = \"files\" }\n",
    );
    write(&repo, "files/a.txt", "uncommitted\n");
    let link = BlueprintLink {
        repo: repo.display().to_string(),
        r#ref: None,
        path: None,
        server: "game".into(),
        sync_before_start: false,
        sync_at_next_start: false,
        queued: None,
        synced: None,
        pinned: None,
        auto: Default::default(),
        latest: None,
        dev: false,
        trusted: true,
        profile: None,
    };
    let preview = core.block_on(core.blueprint_link(&id, link)).unwrap();
    assert_eq!(preview.commit, "folder");
    core.block_on(core.blueprint_sync(&id, None, vec![], false))
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(core.paths().server(&id).join("a.txt")).unwrap(),
        "uncommitted\n"
    );
}

/// A profile gives a machine its own memory, heap and flags over the blueprint's, and
/// changing the link's profile changes them at the next sync.
#[test]
fn a_links_profile_sets_what_differs_on_this_machine() {
    let (dir, core, id) = setup();
    let repo = dir.path().join("checkout");
    write(
        &repo,
        "raptr-blueprint.toml",
        r#"format = 1
[servers.game]
egg = "minecraft/paper"
memory = 8192
java = { heap = "6000", flags = "-Dprod=1" }

[profiles.local.servers.game]
memory = 2048
java = { heap = "1500", flags = "" }
"#,
    );
    let summary = core
        .block_on(core.blueprint_servers(&repo.display().to_string(), None, None))
        .unwrap();
    assert_eq!(summary.profiles, ["local"]);

    let mut link = link_to(&repo, "game");
    link.profile = Some("staging".into());
    let err = core
        .block_on(core.blueprint_link(&id, link.clone()))
        .unwrap_err()
        .to_string();
    assert!(err.contains("no profile \"staging\""), "{err}");

    link.profile = Some("local".into());
    let preview = core.block_on(core.blueprint_link(&id, link)).unwrap();
    assert!(
        preview.settings.iter().any(|s| s.contains("2048 MB")),
        "{:?}",
        preview.settings
    );
    core.block_on(core.blueprint_sync(&id, None, vec![], false))
        .unwrap();
    let config = core.server(&id).unwrap().config;
    assert_eq!(config.values["MEMORY"], "2048");
    let java = config.java.unwrap();
    assert_eq!(java.heap_mb, Some(1500));
    assert!(java.flags.is_empty(), "{:?}", java.flags);

    // Back to the blueprint as written.
    core.blueprint_settings(&id, None, None, None, Some(String::new()))
        .unwrap();
    assert_eq!(
        core.server(&id).unwrap().config.blueprint.unwrap().profile,
        None
    );
    let preview = core.block_on(core.blueprint_preview(&id)).unwrap();
    assert!(
        preview.settings.iter().any(|s| s.contains("8192 MB")),
        "{:?}",
        preview.settings
    );
    core.block_on(core.blueprint_sync(&id, None, vec![], false))
        .unwrap();
    let config = core.server(&id).unwrap().config;
    assert_eq!(config.values["MEMORY"], "8192");
    assert_eq!(config.java.unwrap().flags, ["-Dprod=1"]);
}

#[test]
fn a_sync_that_breaks_the_server_is_undone() {
    let (dir, core, id) = setup();
    let repo = dir.path().join("checkout");
    write(
        &repo,
        "raptr-blueprint.toml",
        "format = 1\n[servers.game]\negg = \"minecraft/paper\"\nfiles = { copy = \"files\" }\n",
    );
    write(&repo, "files/good.txt", "v1\n");
    let link = BlueprintLink {
        repo: repo.display().to_string(),
        r#ref: None,
        path: None,
        server: "game".into(),
        sync_before_start: false,
        sync_at_next_start: false,
        queued: None,
        synced: None,
        pinned: None,
        auto: Default::default(),
        latest: None,
        dev: false,
        trusted: true,
        profile: None,
    };
    core.block_on(core.blueprint_link(&id, link)).unwrap();
    core.block_on(core.blueprint_sync(&id, None, vec![], false))
        .unwrap();
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, raptr_core::ServerState::Running, &mut console);

    // The next version breaks it: synced while running, with a restart.
    write(&repo, "files/good.txt", "v2\n");
    write(&repo, "files/broken-build", "");
    let err = core
        .block_on(core.blueprint_sync(&id, None, vec![], true))
        .unwrap_err()
        .to_string();
    assert!(err.contains("undone"), "{err}");
    let folder = core.paths().server(&id);
    assert!(!folder.join("broken-build").exists());
    assert_eq!(
        std::fs::read_to_string(folder.join("good.txt")).unwrap(),
        "v1\n"
    );
    assert_eq!(
        core.server(&id).unwrap().state,
        raptr_core::ServerState::Running
    );
    core.stop(&id).unwrap();
    wait_for(&core, raptr_core::ServerState::Offline, &mut console);
}

#[test]
fn a_server_saves_as_a_blueprint_and_follows_it() {
    let (dir, core, id) = setup();
    let folder = core.paths().server(&id);
    write(
        &folder,
        "server.properties",
        "motd=Hi\nrcon.password=s3cret\n",
    );
    write(
        &folder,
        "plugins/Thing/config.yml",
        "database:\n  password: 'hunter2'\n  host: db\n",
    );
    write(&folder, "plugins/OurOwn.jar", "our own plugin");
    write(&folder, "world/level.dat", "\0");
    write(&folder, "eula.txt", "eula=true\n");

    let out = dir.path().join("bp");
    let saved = core
        .block_on(core.blueprint_save(&id, out.clone(), true, false))
        .unwrap();
    assert_eq!(saved.jars, ["OurOwn.jar"]);
    assert_eq!(saved.secrets.len(), 2, "{:?}", saved.secrets);
    let text = std::fs::read_to_string(out.join("raptr-blueprint.toml")).unwrap();
    assert!(text.contains("egg = { path = \"eggs/fake\" }"), "{text}");
    assert!(out.join("eggs/fake/egg.yaml").is_file());
    let props = std::fs::read_to_string(out.join("server/files/server.properties.tmpl")).unwrap();
    assert_eq!(props, "motd=Hi\nrcon.password=${SERVER_PASSWORD}\n");
    assert!(!out.join("server/files/eula.txt").exists());
    assert!(!out.join("server/files/world").exists());
    // A jar nobody publishes is left out, for the user to add.
    assert!(!out.join("jars/OurOwn.jar").exists());
    assert!(!text.contains("OurOwn"), "{text}");
    // Not empty any more: a second save there is refused.
    assert!(
        core.block_on(core.blueprint_save(&id, out.clone(), false, false))
            .is_err()
    );

    // Linked, with its secrets kept: nothing to change.
    let preview = core.block_on(core.blueprint_preview(&id)).unwrap();
    assert!(
        preview.secrets.iter().all(|s| s.set),
        "{:?}",
        preview.secrets
    );
    // Only the templates themselves arrive: the files they fill in are already right.
    assert!(
        preview.changes.iter().all(|c| c.path.ends_with(".tmpl")),
        "{:?}",
        preview.changes
    );
}

#[test]
fn releases_pins_promotion_and_new_commits() {
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let (dir, core, dev) = setup();
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "--quiet", "-b", "main"]);
    write(
        &repo,
        "raptr-blueprint.toml",
        "format = 1\n[servers.game]\negg = \"minecraft/paper\"\nmemory = 3000\njava = { heap = \"50%\", flags = \"-XX:+UseZGC\" }\nfiles = { copy = \"files\" }\n",
    );
    write(&repo, "files/v.txt", "1\n");
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "--quiet", "-m", "one"]);
    let url = format!("file://{}", repo.display());
    let link = BlueprintLink {
        repo: url.clone(),
        r#ref: Some("main".into()),
        path: None,
        server: "game".into(),
        sync_before_start: false,
        sync_at_next_start: false,
        queued: None,
        synced: None,
        pinned: None,
        auto: Default::default(),
        latest: None,
        dev: false,
        trusted: true,
        profile: None,
    };
    let preview = core
        .block_on(core.blueprint_link(&dev, link.clone()))
        .unwrap();
    assert!(
        preview.settings.iter().any(|s| s.contains("1500 MB heap")),
        "{:?}",
        preview.settings
    );
    core.block_on(core.blueprint_sync(&dev, None, vec![], false))
        .unwrap();
    let java = core.server(&dev).unwrap().config.java.unwrap();
    assert_eq!(
        (java.heap_mb, java.flags),
        (Some(1500), vec!["-XX:+UseZGC".to_string()])
    );
    let first = core
        .server(&dev)
        .unwrap()
        .config
        .blueprint
        .unwrap()
        .synced
        .unwrap()
        .commit;

    // A new commit: the check sees it; the sync makes a second release.
    write(&repo, "files/v.txt", "2\n");
    git(&repo, &["commit", "--quiet", "-am", "two"]);
    let latest = core.block_on(core.blueprint_check(&dev)).unwrap();
    assert_ne!(latest, first);
    assert_eq!(
        core.server(&dev)
            .unwrap()
            .config
            .blueprint
            .unwrap()
            .latest
            .as_deref(),
        Some(latest.as_str())
    );
    core.block_on(core.blueprint_sync(&dev, None, vec![], false))
        .unwrap();
    let releases = core.blueprint_releases(&dev).unwrap();
    assert_eq!(
        releases
            .iter()
            .map(|r| r.subject.as_str())
            .collect::<Vec<_>>(),
        ["two", "one"]
    );

    // Rolling back: pinned to the first release, it syncs that.
    core.blueprint_pin(&dev, Some(first.clone())).unwrap();
    core.block_on(core.blueprint_sync(&dev, None, vec![], false))
        .unwrap();
    let folder = core.paths().server(&dev);
    assert_eq!(
        std::fs::read_to_string(folder.join("v.txt")).unwrap(),
        "1\n"
    );
    core.blueprint_pin(&dev, None).unwrap();
    core.block_on(core.blueprint_sync(&dev, None, vec![], false))
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(folder.join("v.txt")).unwrap(),
        "2\n"
    );

    // Promoting: a second server gets exactly what dev last synced.
    let prod = core
        .create(raptr_core::NewServer {
            name: "Prod".into(),
            recipe: "fake-native".into(),
            version: String::new(),
            values: [("PORT".to_string(), free_port().to_string())].into(),
            eula_accepted: true,
            backend: None,
            modpack: None,
            loader_version: None,
            trust_native: true,
        })
        .unwrap();
    core.block_on(core.blueprint_link(&prod, link)).unwrap();
    let promoted = core.blueprint_promote(&prod, &dev).unwrap();
    assert_eq!(promoted, releases[0].commit);
    assert_eq!(
        core.server(&prod).unwrap().config.blueprint.unwrap().pinned,
        Some(promoted)
    );
}

fn link_to(repo: &Path, server: &str) -> BlueprintLink {
    BlueprintLink {
        repo: repo.display().to_string(),
        r#ref: None,
        path: None,
        server: server.into(),
        sync_before_start: false,
        sync_at_next_start: false,
        queued: None,
        synced: None,
        pinned: None,
        auto: Default::default(),
        latest: None,
        dev: false,
        trusted: true,
        profile: None,
    }
}

fn new_fake(core: &raptr_core::Core, name: &str) -> String {
    core.create(raptr_core::NewServer {
        name: name.into(),
        recipe: "fake-native".into(),
        version: String::new(),
        values: [("PORT".to_string(), free_port().to_string())].into(),
        eula_accepted: true,
        backend: None,
        modpack: None,
        loader_version: None,
        trust_native: true,
    })
    .unwrap()
}

#[test]
fn a_network_shares_ports_and_secrets_and_starts_in_order() {
    let (dir, core, proxy) = setup();
    let repo = dir.path().join("net");
    write(
        &repo,
        "raptr-blueprint.toml",
        r#"format = 1
name = "Net"
[network]
proxy = "proxy"
fallback = "limbo"

[servers.proxy]
egg = "minecraft/velocity"
after = ["game", "limbo"]
files = { copy = "proxy" }
secrets = ["FORWARDING_SECRET"]

[servers.game]
egg = "minecraft/paper"
files = { copy = "game" }
secrets = ["FORWARDING_SECRET"]

[servers.limbo]
egg = "minecraft/paper"

[secrets]
FORWARDING_SECRET = { generate = true }
"#,
    );
    write(
        &repo,
        "proxy/velocity.toml.tmpl",
        "game = \"${servers.game.address}\"\nsecret = \"${FORWARDING_SECRET}\"\n",
    );
    write(&repo, "game/secret.txt.tmpl", "${FORWARDING_SECRET}");
    let game = new_fake(&core, "Game");
    let limbo = new_fake(&core, "Limbo");
    let mut console: Vec<String> = Vec::new();
    for (id, server) in [(&proxy, "proxy"), (&game, "game"), (&limbo, "limbo")] {
        core.block_on(core.blueprint_link(id, link_to(&repo, server)))
            .unwrap();
    }
    // Wait for the two new servers to install (the fake one installs at once).
    for id in [&game, &limbo] {
        while core.server(id).unwrap().state != raptr_core::ServerState::Offline {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    // In start order: the proxy goes last.
    let order: Vec<String> = core
        .block_on(core.blueprint_network(&proxy))
        .unwrap()
        .into_iter()
        .map(|(_, n)| n)
        .collect();
    assert_eq!(order, ["game", "limbo", "proxy"]);

    for id in [&proxy, &game] {
        core.block_on(core.blueprint_sync(id, None, vec![], false))
            .unwrap();
    }
    let read =
        |id: &str, f: &str| std::fs::read_to_string(core.paths().server(id).join(f)).unwrap();
    let game_port = core.server(&game).unwrap().config.values["PORT"].clone();
    let velocity = read(&proxy, "velocity.toml");
    assert!(
        velocity.contains(&format!("game = \"127.0.0.1:{game_port}\"")),
        "{velocity}"
    );
    // One secret for the whole network.
    let secret = read(&game, "secret.txt");
    assert!(
        velocity.contains(&format!("secret = \"{secret}\"")),
        "{velocity} vs {secret}"
    );

    // Start all, then sync the game while everything runs: its players go to limbo.
    core.block_on(
        core.blueprint_network_power(&proxy, raptr_core::server::blueprint::NetworkAction::Start),
    )
    .unwrap();
    for id in [&proxy, &game, &limbo] {
        assert_eq!(
            core.server(id).unwrap().state,
            raptr_core::ServerState::Running
        );
    }
    let events = core.events();
    write(&repo, "game/extra.txt", "new\n");
    core.block_on(core.blueprint_sync(&game, None, vec![], true))
        .unwrap();
    let mut proxy_console = Vec::new();
    while let Ok(e) = events.try_recv() {
        if let raptr_core::Event::Console { id, line } = e
            && id == proxy
        {
            proxy_console.push(line.text);
        }
    }
    assert!(
        proxy_console.iter().any(|l| l.contains("send game limbo")),
        "{proxy_console:#?}"
    );
    core.block_on(
        core.blueprint_network_power(&proxy, raptr_core::server::blueprint::NetworkAction::Stop),
    )
    .unwrap();
    for id in [&proxy, &game, &limbo] {
        assert_eq!(
            core.server(id).unwrap().state,
            raptr_core::ServerState::Offline,
            "{console:?}"
        );
    }
    console.clear();
}

#[test]
fn dev_mode_picks_up_a_new_build() {
    let (dir, core, id) = setup();
    // The watcher runs in the data folder's owner.
    core.start_owner_jobs();
    let repo = dir.path().join("dev");
    write(
        &repo,
        "raptr-blueprint.toml",
        "format = 1\n[servers.game]\negg = \"minecraft/paper\"\nplugins = [\"ours\"]\n[plugins.ours]\npath = \"jars/Ours.jar\"\ndev = \"build/libs/Ours.jar\"\n",
    );
    write(&repo, "jars/Ours.jar", "released");
    write(&repo, "build/libs/Ours.jar", "build 1");
    core.block_on(core.blueprint_link(&id, link_to(&repo, "game")))
        .unwrap();
    core.blueprint_dev(&id, true).unwrap();
    core.block_on(core.blueprint_sync(&id, None, vec![], false))
        .unwrap();
    let jar = core.paths().server(&id).join("plugins/Ours.jar");
    assert_eq!(std::fs::read_to_string(&jar).unwrap(), "build 1");

    // A new build: synced by itself within a few seconds.
    std::thread::sleep(std::time::Duration::from_secs(3));
    write(&repo, "build/libs/Ours.jar", "build 2");
    let began = std::time::Instant::now();
    while std::fs::read_to_string(&jar).unwrap() != "build 2" {
        assert!(
            began.elapsed() < std::time::Duration::from_secs(20),
            "not synced"
        );
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    // Dev mode is for folders on this computer only.
    assert!(core.blueprint_dev(&id, false).is_ok());
}

#[test]
fn other_games_get_their_settings_mods_and_one_time_commands() {
    let (dir, core, id) = setup();
    let repo = dir.path().join("valheim");
    // A Minecraft add-on site, and a mod with nowhere to go: both refused.
    write(
        &repo,
        "raptr-blueprint.toml",
        "format = 1\n[servers.world]\negg = \"steam/valheim\"\nplugins = [\"via\", \"plus\"]\n[plugins.via]\nmodrinth = \"viaversion\"\n[plugins.plus]\npath = \"mods/ValheimPlus.dll\"\n",
    );
    write(&repo, "mods/ValheimPlus.dll", "dll");
    let err = core
        .block_on(core.blueprint_link(&id, link_to(&repo, "world")))
        .unwrap_err()
        .to_string();
    assert!(err.contains("doesn't take Minecraft add-ons"), "{err}");
    assert!(err.contains("say where it goes with dir"), "{err}");

    write(
        &repo,
        "raptr-blueprint.toml",
        r#"format = 1
[servers.world]
egg = "steam/valheim"
variables = { WORLD = "Midgard", PUBLIC_SERVER = "0" }
secrets = ["PASSWORD"]
plugins = ["plus"]
once = "setup.txt"
files = { merge = [{ file = "cfg/server.cfg", into = "server.cfg", create = true }] }

[plugins.plus]
path = "mods/ValheimPlus.dll"
dir = "BepInEx/plugins"

[secrets]
PASSWORD = { ask = "The server's password" }
"#,
    );
    write(
        &repo,
        "cfg/server.cfg",
        "hostname \"Vikings\"\nsv_maxplayers 10\n",
    );
    write(&repo, "setup.txt", "# run once\nsay hello\n/say again\n");
    write(
        &core.paths().server(&id),
        "server.cfg",
        "// game's\nhostname \"Old\"\nsv_lan 0\n",
    );
    core.block_on(core.blueprint_link(&id, link_to(&repo, "world")))
        .unwrap();
    core.blueprint_set_secret(&id, "PASSWORD", "odin").unwrap();
    let preview = core.block_on(core.blueprint_preview(&id)).unwrap();
    // The password is set, never shown.
    assert!(
        preview
            .settings
            .iter()
            .any(|s| s == "PASSWORD: set from its secret"),
        "{:?}",
        preview.settings
    );
    assert!(!preview.settings.iter().any(|s| s.contains("odin")));
    // The one-time commands are in the preview before they run.
    assert_eq!(preview.once, ["say hello", "say again"]);

    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, raptr_core::ServerState::Running, &mut console);
    core.block_on(core.blueprint_sync(&id, None, vec![], true))
        .unwrap();
    let folder = core.paths().server(&id);
    let config = core.server(&id).unwrap().config;
    assert_eq!(config.values["PASSWORD"], "odin");
    assert_eq!(config.values["WORLD"], "Midgard");
    assert_eq!(
        std::fs::read_to_string(folder.join("BepInEx/plugins/ValheimPlus.dll")).unwrap(),
        "dll"
    );
    assert_eq!(
        std::fs::read_to_string(folder.join("server.cfg")).unwrap(),
        "// game's\nhostname \"Vikings\"\nsv_lan 0\nsv_maxplayers 10\n"
    );

    // The one-time commands ran once, right after the restart.
    let activity = std::fs::read_to_string(
        core.paths()
            .root()
            .join("activity")
            .join(format!("{id}.jsonl")),
    )
    .unwrap_or_default();
    assert!(activity.contains("one-time command"), "{activity}");
    // Synced again: they don't run again.
    core.block_on(core.blueprint_sync(&id, None, vec![], true))
        .unwrap();
    let activity = std::fs::read_to_string(
        core.paths()
            .root()
            .join("activity")
            .join(format!("{id}.jsonl")),
    )
    .unwrap_or_default();
    assert_eq!(
        activity.matches("one-time command").count(),
        1,
        "{activity}"
    );
    core.stop(&id).unwrap();
    wait_for(&core, raptr_core::ServerState::Offline, &mut console);
}

#[test]
fn an_untrusted_blueprint_never_syncs_into_a_server_on_this_computer() {
    let (dir, core, id) = setup();
    let repo = dir.path().join("theirs");
    write(
        &repo,
        "raptr-blueprint.toml",
        "format = 1\n[servers.game]\negg = \"minecraft/paper\"\nfiles = { copy = \"files\" }\n",
    );
    write(&repo, "files/a.txt", "theirs\n");
    let mut link = link_to(&repo, "game");
    link.trusted = false;
    let preview = core.block_on(core.blueprint_link(&id, link)).unwrap();
    // The preview says so: it runs here, and isn't trusted.
    assert!(preview.runs_here && !preview.trusted);
    let err = core
        .block_on(core.blueprint_sync(&id, None, vec![], false))
        .unwrap_err()
        .to_string();
    assert!(err.contains("isn't trusted"), "{err}");
    assert!(!core.paths().server(&id).join("a.txt").exists());
    // Syncing new commits by itself (no preview) is for trusted blueprints only.
    assert!(
        core.blueprint_settings(
            &id,
            None,
            Some(raptr_core::model::AutoSync::NextStart),
            None,
            None,
        )
        .is_err()
    );
    assert!(core.blueprint_dev(&id, true).is_err());

    // Trusted, it syncs.
    core.blueprint_settings(&id, None, None, Some(true), None)
        .unwrap();
    core.block_on(core.blueprint_sync(&id, None, vec![], false))
        .unwrap();
    assert!(core.paths().server(&id).join("a.txt").exists());
}

#[test]
fn a_sync_that_fails_halfway_is_put_back() {
    let (dir, core, id) = setup();
    let repo = dir.path().join("checkout");
    // `a` is a file, then `a/b` can't be written under it: the sync fails halfway.
    write(
        &repo,
        "raptr-blueprint.toml",
        "format = 1\n[servers.game]\negg = \"minecraft/paper\"\nfiles = { copy = [{ file = \"x\", into = \"a\" }, { file = \"y\", into = \"a/b\" }] }\n",
    );
    write(&repo, "x", "x\n");
    write(&repo, "y", "y\n");
    core.block_on(core.blueprint_link(&id, link_to(&repo, "game")))
        .unwrap();
    let err = core.block_on(core.blueprint_sync(&id, None, vec![], false));
    assert!(err.is_err(), "{err:?}");
    // Nothing of it is left, and it isn't marked synced.
    assert!(!core.paths().server(&id).join("a").exists());
    assert!(
        core.server(&id)
            .unwrap()
            .config
            .blueprint
            .unwrap()
            .synced
            .is_none()
    );
}

#[cfg(unix)]
#[test]
fn a_symlinked_folder_in_a_checkout_cant_lead_out_of_it() {
    let (dir, core, id) = setup();
    let outside = dir.path().join("outside");
    write(&outside, "secret.txt", "not the blueprint's\n");
    let repo = dir.path().join("checkout");
    write(
        &repo,
        "raptr-blueprint.toml",
        "format = 1\n[servers.game]\negg = \"minecraft/paper\"\nfiles = { copy = [{ file = \"link/secret.txt\", into = \"secret.txt\" }] }\n",
    );
    std::os::unix::fs::symlink(&outside, repo.join("link")).unwrap();
    let err = core
        .block_on(core.blueprint_link(&id, link_to(&repo, "game")))
        .unwrap_err()
        .to_string();
    assert!(err.contains("outside the repo"), "{err}");
    assert!(!core.paths().server(&id).join("secret.txt").exists());
}

/// A Git repo with one server, `game`, whose blueprint ends with `more`.
fn git_repo(dir: &Path, more: &str) -> std::path::PathBuf {
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "--quiet", "-b", "main"]);
    write(
        &repo,
        "raptr-blueprint.toml",
        &format!(
            "format = 1\n[servers.game]\negg = \"minecraft/paper\"\nfiles = {{ copy = \"files\" }}\n{more}"
        ),
    );
    write(&repo, "files/v.txt", "1\n");
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "--quiet", "-m", "one"]);
    repo
}

/// Starts the server and waits until it runs (its sync, if one was waiting, is done).
fn start_and_wait(core: &raptr_core::Core, id: &str) {
    core.start(id).unwrap();
    let began = std::time::Instant::now();
    while core.server(id).unwrap().state != raptr_core::ServerState::Running {
        assert!(began.elapsed() < std::time::Duration::from_secs(30));
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

fn stop_and_wait(core: &raptr_core::Core, id: &str) {
    core.stop(id).unwrap();
    let began = std::time::Instant::now();
    while core.server(id).unwrap().state != raptr_core::ServerState::Offline {
        assert!(began.elapsed() < std::time::Duration::from_secs(30));
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// What waits for the next start is what was asked for: the commit that was looked at
/// and the files ticked, whatever the branch gets meanwhile.
#[test]
fn a_sync_that_waits_brings_only_what_was_approved() {
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let (dir, core, id) = setup();
    let repo = git_repo(
        dir.path(),
        "secrets = [\"KEY\"]\n[secrets]\nKEY = { ask = \"A key\" }\n",
    );
    write(&repo, "files/key.txt.tmpl", "${KEY}");
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "--quiet", "-m", "key"]);
    let mut link = link_to(&repo, "game");
    link.repo = format!("file://{}", repo.display());
    core.block_on(core.blueprint_link(&id, link)).unwrap();
    core.blueprint_set_secret(&id, "KEY", "a").unwrap();
    core.block_on(core.blueprint_sync(&id, None, vec![], false))
        .unwrap();
    let folder = core.paths().server(&id);
    let read = |f: &str| std::fs::read_to_string(folder.join(f)).unwrap();
    let synced = || {
        let link = core.server(&id).unwrap().config.blueprint.unwrap();
        (link.synced.unwrap().commit, link.sync_at_next_start)
    };
    let (first, _) = synced();

    // A new secret refills the files; the commit pushed meanwhile stays out.
    write(&repo, "files/v.txt", "2\n");
    git(&repo, &["commit", "--quiet", "-am", "two"]);
    core.blueprint_set_secret(&id, "KEY", "b").unwrap();
    start_and_wait(&core, &id);
    assert_eq!((read("key.txt"), read("v.txt")), ("b".into(), "1\n".into()));
    assert_eq!(synced(), (first, false));

    // Looked at commit two, asked for it at the next start and to replace v.txt; then
    // three was pushed.
    write(&folder, "v.txt", "mine\n");
    let two = core.block_on(core.blueprint_preview(&id)).unwrap().commit;
    core.block_on(core.blueprint_sync(&id, Some(two.clone()), vec!["v.txt".into()], false))
        .unwrap();
    write(&repo, "files/v.txt", "3\n");
    git(&repo, &["commit", "--quiet", "-am", "three"]);
    stop_and_wait(&core, &id);
    start_and_wait(&core, &id);
    assert_eq!(read("v.txt"), "2\n");
    assert_eq!(synced(), (two.clone(), false));
    stop_and_wait(&core, &id);

    // The same for a sync right now: what the preview showed, not what came after.
    write(&repo, "files/v.txt", "4\n");
    core.block_on(core.blueprint_sync(&id, Some(two.clone()), vec![], false))
        .unwrap();
    assert_eq!(synced().0, two);
    assert!(
        core.block_on(core.blueprint_sync(&id, Some("--upload-pack=x".into()), vec![], false))
            .is_err()
    );
}

#[test]
fn a_blueprints_port_reaches_its_servers_and_their_network() {
    let (dir, core, proxy) = setup();
    let repo = dir.path().join("net");
    let (old, new, taken) = (free_port(), free_port(), free_port());
    let blueprint = |game: u16| {
        format!(
            "format = 1\n[servers.proxy]\negg = \"minecraft/velocity\"\nfiles = {{ copy = \"proxy\" }}\n[servers.game]\negg = \"minecraft/paper\"\nport = {game}\nfiles = {{ copy = \"game\" }}\n"
        )
    };
    write(&repo, "raptr-blueprint.toml", &blueprint(old));
    write(&repo, "proxy/v.toml.tmpl", "${servers.game.port}");
    write(&repo, "game/own.txt.tmpl", "${PORT} ${servers.game.port}");
    let game = new_fake(&core, "Game");
    while core.server(&game).unwrap().state != raptr_core::ServerState::Offline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    for (id, server) in [(&proxy, "proxy"), (&game, "game")] {
        core.block_on(core.blueprint_link(id, link_to(&repo, server)))
            .unwrap();
    }
    let sync = |id: &str| {
        core.block_on(core.blueprint_sync(id, None, vec![], false))
            .unwrap()
    };
    sync(&game);
    sync(&proxy);
    let read =
        |id: &str, f: &str| std::fs::read_to_string(core.paths().server(id).join(f)).unwrap();
    assert_eq!(read(&proxy, "v.toml"), old.to_string());

    // The blueprint moves it: its files have the new port at once, and the proxy's are
    // filled in again at its next start.
    write(&repo, "raptr-blueprint.toml", &blueprint(new));
    let preview = core.block_on(core.blueprint_preview(&game)).unwrap();
    assert!(
        preview.settings.contains(&format!("Port: {old} → {new}")),
        "{:?}",
        preview.settings
    );
    sync(&game);
    assert_eq!(
        core.server(&game).unwrap().config.values["PORT"],
        new.to_string()
    );
    assert_eq!(read(&game, "own.txt"), format!("{new} {new}"));
    let link = core.server(&proxy).unwrap().config.blueprint.unwrap();
    assert!(link.sync_at_next_start);

    // A port something else uses is left alone, and said.
    let _busy = std::net::TcpListener::bind(("0.0.0.0", taken)).unwrap();
    write(&repo, "raptr-blueprint.toml", &blueprint(taken));
    let preview = core.block_on(core.blueprint_preview(&game)).unwrap();
    assert!(
        preview.notes.iter().any(|n| n.contains("another program")),
        "{:?}",
        preview.notes
    );
    sync(&game);
    assert_eq!(
        core.server(&game).unwrap().config.values["PORT"],
        new.to_string()
    );
}

/// A network's servers syncing at the same moment agree on a generated secret.
#[test]
fn a_shared_secret_is_made_once() {
    let (dir, core, a) = setup();
    let b = new_fake(&core, "Other");
    while core.server(&b).unwrap().state != raptr_core::ServerState::Offline {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let names: Vec<String> = (0..25).map(|i| format!("S{i}")).collect();
    let list = names
        .iter()
        .map(|n| format!("{n:?}"))
        .collect::<Vec<_>>()
        .join(", ");
    let mut text = "format = 1\n".to_string();
    for s in ["one", "two"] {
        text.push_str(&format!(
            "[servers.{s}]\negg = \"minecraft/paper\"\nfiles = {{ copy = \"files\" }}\nsecrets = [{list}]\n"
        ));
    }
    text.push_str("[secrets]\n");
    let mut template = String::new();
    for n in &names {
        text.push_str(&format!("{n} = {{ generate = true }}\n"));
        template.push_str(&format!("${{{n}}}\n"));
    }
    let repo = dir.path().join("net");
    write(&repo, "raptr-blueprint.toml", &text);
    write(&repo, "files/s.txt.tmpl", &template);
    // Both are linked before either makes anything, then both sync at once.
    for (id, server) in [(&a, "one"), (&b, "two")] {
        let mut config = core.server(id).unwrap().config;
        config.blueprint = Some(link_to(&repo, server));
        raptr_core::storage::store::save(core.paths(), &config).unwrap();
    }
    let core = {
        let paths = core.paths().clone();
        drop(core);
        raptr_core::Core::new(paths).unwrap()
    };
    let (one, two) = (
        core.blueprint_sync(&a, None, vec![], false),
        core.blueprint_sync(&b, None, vec![], false),
    );
    core.block_on(async {
        let (one, two) = tokio::join!(one, two);
        one.unwrap();
        two.unwrap();
    });
    let read = |id: &str| std::fs::read_to_string(core.paths().server(id).join("s.txt")).unwrap();
    assert_eq!(read(&a), read(&b));
}

/// A real Paper server moved up a version by its blueprint, never down, and left as it
/// was when the version doesn't install.
fn a_new_version_updates_a_server(backend: raptr_core::BackendKind) {
    let (dir, core, _) = setup();
    // Optional: a JDK 21 folder to use instead of downloading one.
    #[cfg(unix)]
    if let Some(jdk) = std::env::var_os("RAPTR_TEST_JAVA21") {
        let runtime = core.paths().java_runtime(21);
        std::fs::create_dir_all(&runtime).unwrap();
        std::os::unix::fs::symlink(jdk, runtime.join("jdk")).unwrap();
    }
    let repo = dir.path().join("net");
    let blueprint = |version: &str, check: &str| {
        format!(
            "format = 1\n[servers.game]\negg = \"minecraft/paper\"\nversion = \"{version}\"\nfiles = {{ copy = \"files\" }}\ncheck = [\"{check}\"]\n"
        )
    };
    write(&repo, "files/a.txt", "1\n");
    write(
        &repo,
        "raptr-blueprint.toml",
        &blueprint("1.21.10", "Done ("),
    );
    let id = core
        .create_from_egg(
            "minecraft/paper",
            raptr_core::NewServer {
                name: "Paper".into(),
                recipe: String::new(),
                version: "1.21.10".into(),
                values: [
                    ("PORT".to_string(), free_port().to_string()),
                    ("MINECRAFT_VERSION".to_string(), "1.21.10".to_string()),
                ]
                .into_iter()
                .filter(|(k, _)| k == "PORT" || backend == raptr_core::BackendKind::Docker)
                .collect(),
                eula_accepted: true,
                backend: Some(backend),
                modpack: None,
                loader_version: None,
                trust_native: true,
            },
        )
        .unwrap();
    let began = std::time::Instant::now();
    while core.server(&id).unwrap().state != raptr_core::ServerState::Offline {
        let now = core.server(&id).unwrap();
        assert!(
            now.state != raptr_core::ServerState::InstallFailed
                && began.elapsed() < std::time::Duration::from_secs(300),
            "{:?} {:?}",
            now.state,
            now.last_error
        );
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    core.block_on(core.blueprint_link(&id, link_to(&repo, "game")))
        .unwrap();
    core.block_on(core.blueprint_sync(&id, None, vec![], false))
        .unwrap();
    let version = || {
        let config = core.server(&id).unwrap().config;
        let own = config.values.get("MINECRAFT_VERSION").cloned();
        own.unwrap_or(config.version)
    };

    // A version that isn't there: nothing changes.
    write(&repo, "raptr-blueprint.toml", &blueprint("1.99", "Done ("));
    assert!(
        core.block_on(core.blueprint_sync(&id, None, vec![], false))
            .is_err()
    );
    let now = core.server(&id).unwrap();
    assert_eq!(version(), "1.21.10");
    assert!(now.config.installed.is_some() && now.config.install_pending.is_none());
    assert_eq!(now.state, raptr_core::ServerState::Offline);

    write(
        &repo,
        "raptr-blueprint.toml",
        &blueprint("1.21.11", "Done ("),
    );
    write(&repo, "files/a.txt", "2\n");
    let preview = core.block_on(core.blueprint_preview(&id)).unwrap();
    assert!(
        preview.settings[0].starts_with("Version: 1.21.10 → 1.21.11"),
        "{:?}",
        preview.settings
    );
    let out = core
        .block_on(core.blueprint_sync(&id, None, vec![], false))
        .unwrap();
    assert!(out.message.contains("1.21.11"), "{}", out.message);
    assert_eq!(version(), "1.21.11");
    start_and_wait(&core, &id);

    // An older version is left alone; the rest still syncs.
    write(
        &repo,
        "raptr-blueprint.toml",
        &blueprint("1.21.10", "Done ("),
    );
    let preview = core.block_on(core.blueprint_preview(&id)).unwrap();
    assert!(preview.notes.iter().any(|n| n.contains("older than")));
    core.block_on(core.blueprint_sync(&id, None, vec![], true))
        .unwrap();
    assert_eq!(version(), "1.21.11");
    stop_and_wait(&core, &id);
}

#[test]
#[ignore = "downloads Paper and Java"]
fn a_blueprints_new_version_updates_a_server_on_this_computer() {
    a_new_version_updates_a_server(raptr_core::BackendKind::Native);
}

#[test]
#[ignore = "needs a container engine, and downloads Paper"]
fn a_blueprints_new_version_updates_a_server_in_a_container() {
    a_new_version_updates_a_server(raptr_core::BackendKind::Docker);
}

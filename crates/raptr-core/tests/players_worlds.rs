//! Players and worlds on a Minecraft server: editing the player files while it's
//! stopped, console commands while it runs, and listing, switching, uploading,
//! resetting and deleting worlds. Offline: the server is in offline mode, so no
//! name is looked up with Mojang.

mod common;

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::Path;

use raptr_core::minecraft::players::{Action, Outcome, offline_uuid};
use raptr_core::storage::paths::Paths;
use raptr_core::storage::store;
use raptr_core::{Core, Installed, ServerConfig, ServerState};

use common::*;

/// A "Minecraft Java" server that is really the fake server.
fn setup_minecraft() -> (tempfile::TempDir, Core, String) {
    setup_minecraft_with("port")
}

/// [`setup_minecraft`], with its port variable of `kind` (`string`: nobody pings it, so who's
/// on is only what its console says).
fn setup_minecraft_with(kind: &str) -> (tempfile::TempDir, Core, String) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    std::fs::create_dir_all(paths.eggs().join("mc")).unwrap();
    let exe = env!("CARGO_BIN_EXE_raptr-fake-server");
    std::fs::write(
        paths.eggs().join("mc/egg.yaml"),
        format!(
            r#"meta:
  version: RPTR_v2
name: Fake Minecraft
native:
  game: 'Minecraft: Java Edition'
  eula: minecraft
  startup:
    command: '"{exe}" --port {{{{PORT}}}}'
    done: ["Done ("]
    stop: stop
  variables:
  - key: PORT
    label: Port
    type: {kind}
    default: '25565'
  backup:
    pause: [save-off, save-all flush]
    wait_for: Saved the game
    resume: [save-on]
"#
        ),
    )
    .unwrap();
    let config = ServerConfig {
        extra: Default::default(),
        id: "mc".into(),
        name: "MC".into(),
        recipe: "mc-native".into(),
        version: String::new(),
        values: BTreeMap::from([("PORT".into(), free_port().to_string())]),
        eula_accepted: true,
        installed: Some(Installed::default()),
        auto_restart: false,
        upnp: false,
        backend: Default::default(),
        autostart: false,
        restart_at: None,
        group: None,
        schedules: Vec::new(),
        modpack: None,
        loader_version: None,
        backups: Default::default(),
        stop_when_empty_minutes: None,
        domain: None,
        install_pending: None,
        blueprint: None,
        java: None,
        ask_before_start: false,
        protected: false,
    };
    store::save(&paths, &config).unwrap();
    std::fs::write(
        paths.server("mc").join("server.properties"),
        "online-mode=false\nlevel-name=world\n",
    )
    .unwrap();
    let core = Core::new(paths).unwrap();
    (dir, core, "mc".into())
}

fn world(dir: &Path, name: &str) {
    std::fs::create_dir_all(dir.join(name)).unwrap();
    std::fs::write(dir.join(name).join("level.dat"), b"level").unwrap();
}

fn act(core: &Core, id: &str, action: Action, name: &str, reason: Option<&str>) -> Outcome {
    core.block_on(core.player_action(id, action, name, reason))
        .unwrap()
        .outcome
}

#[test]
fn stopped_servers_get_their_files_edited() {
    let (dir, core, id) = setup_minecraft();
    let folder = dir.path().join("servers/mc");

    assert_eq!(
        act(&core, &id, Action::WhitelistAdd, "Steve", None),
        Outcome::Done
    );
    assert_eq!(
        act(&core, &id, Action::WhitelistAdd, "steve", None),
        Outcome::Unchanged
    );
    let whitelist = std::fs::read_to_string(folder.join("whitelist.json")).unwrap();
    assert!(whitelist.contains(&offline_uuid("Steve")), "{whitelist}");

    assert_eq!(act(&core, &id, Action::Op, "Alex", None), Outcome::Done);
    assert_eq!(
        act(&core, &id, Action::Ban, "Griefer", Some("broke spawn")),
        Outcome::Done
    );
    assert_eq!(
        act(&core, &id, Action::WhitelistOn, "", None),
        Outcome::Done
    );

    let lists = core.block_on(core.players(&id)).unwrap();
    assert!(!lists.running);
    assert!(lists.whitelist_on);
    assert_eq!(lists.whitelist[0].name, "Steve");
    assert_eq!(lists.ops[0].level, Some(4));
    assert_eq!(lists.banned[0].reason.as_deref(), Some("broke spawn"));

    assert_eq!(
        act(&core, &id, Action::Unban, "griefer", None),
        Outcome::Done
    );
    assert_eq!(act(&core, &id, Action::Deop, "Alex", None), Outcome::Done);
    assert_eq!(
        act(&core, &id, Action::Deop, "Alex", None),
        Outcome::Unchanged
    );
    let lists = core.block_on(core.players(&id)).unwrap();
    assert!(lists.banned.is_empty() && lists.ops.is_empty());

    // Nobody's on to kick, and names that could inject commands are refused.
    assert!(
        core.block_on(core.player_action(&id, Action::Kick, "Steve", None))
            .is_err()
    );
    assert!(
        core.block_on(core.player_action(&id, Action::Op, "x\nstop", None))
            .is_err()
    );
}

#[test]
fn running_servers_get_commands_and_their_replies_read() {
    let (dir, core, id) = setup_minecraft();
    world(&dir.path().join("servers/mc"), "world");
    world(&dir.path().join("servers/mc"), "other");
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);

    let reply = core
        .block_on(core.player_action(&id, Action::Op, "Steve", None))
        .unwrap();
    assert_eq!(reply.outcome, Outcome::Done, "{reply:?}");
    assert_eq!(reply.message, "Made Steve a server operator");

    // World changes wait for the server to stop.
    let err = core.switch_world(&id, "other").unwrap_err().to_string();
    assert!(err.contains("Stop the server"), "{err}");
    assert!(core.delete_world(&id, "other").is_err());

    core.stop(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
}

/// A kicked player is off the list as soon as the server says they left, not at the next
/// ping 10 seconds later (QA: the Players tab kept them for a few seconds).
#[test]
fn a_kicked_player_leaves_the_list_at_once() {
    let (_dir, core, id) = setup_minecraft_with("string");
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    let online = |core: &Core| core.block_on(core.players(&id)).unwrap();

    let events = core.events();
    core.send_command(&id, "mc-join Steve").unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while online(&core).online != ["Steve"] {
        assert!(std::time::Instant::now() < deadline, "{:?}", online(&core));
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(online(&core).online_count, 1);

    assert_eq!(act(&core, &id, Action::Kick, "Steve", None), Outcome::Done);
    // Gone the moment the kick is answered, and the screens were told.
    let lists = online(&core);
    assert!(lists.online.is_empty(), "{lists:?}");
    assert_eq!(lists.online_count, 0);
    let told = core.block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                if let raptr_core::Event::Players {
                    players: Some(p), ..
                } = events.recv().await.unwrap()
                    && p.online == 0
                {
                    return;
                }
            }
        })
        .await
    });
    assert!(told.is_ok(), "no players event said Steve left");

    core.stop(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
}

#[test]
fn worlds_are_listed_switched_reset_and_deleted() {
    let (dir, core, id) = setup_minecraft();
    let folder = dir.path().join("servers/mc");
    world(&folder, "world");
    world(&folder, "world_nether");
    world(&folder, "creative");

    let worlds = core.block_on(core.worlds(&id)).unwrap();
    assert_eq!(worlds.active, "world");
    let names: Vec<&str> = worlds.worlds.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, ["world", "creative"]);

    core.switch_world(&id, "creative").unwrap();
    let properties = std::fs::read_to_string(folder.join("server.properties")).unwrap();
    assert!(properties.contains("level-name=creative"), "{properties}");
    assert!(core.switch_world(&id, "missing").is_err());

    core.set_world_seed(&id, "12345").unwrap();
    assert_eq!(core.block_on(core.worlds(&id)).unwrap().seed, "12345");

    // Reset backs up first, then removes the world and its dimensions.
    let reset = core
        .block_on(core.reset_world(&id, Some("world"), Some("")))
        .unwrap();
    assert_eq!(reset, "world");
    assert_eq!(core.backups(&id).len(), 1);
    assert!(!folder.join("world").exists() && !folder.join("world_nether").exists());
    assert_eq!(core.block_on(core.worlds(&id)).unwrap().seed, "");
    // A world that isn't there (and isn't the active one) can't be reset.
    assert!(
        core.block_on(core.reset_world(&id, Some("missing"), None))
            .is_err()
    );

    // Delete goes to the trash.
    core.delete_world(&id, "creative").unwrap();
    assert!(!folder.join("creative").exists());
    assert_eq!(core.trash(&id).len(), 1);
}

#[test]
fn worlds_download_and_upload() {
    let (dir, core, id) = setup_minecraft();
    let folder = dir.path().join("servers/mc");
    world(&folder, "world");
    world(&folder, "world_the_end");

    // Download, then upload the same zip: it comes back under a free name.
    let zip = dir.path().join("world.zip");
    core.block_on(core.download_world(&id, "world", zip.clone()))
        .unwrap();
    let name = core.block_on(core.upload_world(&id, zip)).unwrap();
    assert_eq!(name, "world-2");
    assert!(folder.join("world-2/level.dat").is_file());
    assert!(folder.join("world-2_the_end/level.dat").is_file());

    // A folder works too.
    let source = dir.path().join("from-disk");
    world(&source, "Island");
    let name = core.block_on(core.upload_world(&id, source)).unwrap();
    assert_eq!(name, "Island");

    // Not a world, or a zip that climbs out: refused, nothing left behind.
    let junk = dir.path().join("junk.zip");
    write_zip(&junk, &[("readme.txt", b"hi")]);
    let err = core
        .block_on(core.upload_world(&id, junk))
        .unwrap_err()
        .to_string();
    assert!(err.contains("level.dat"), "{err}");
    let evil = dir.path().join("evil.zip");
    write_zip(&evil, &[("level.dat", b"x"), ("../../../escaped", b"x")]);
    assert!(core.block_on(core.upload_world(&id, evil)).is_err());
    assert!(!dir.path().join("escaped").exists());
    let leftovers = std::fs::read_dir(dir.path().join("tmp"))
        .map(|d| d.count())
        .unwrap_or(0);
    assert_eq!(leftovers, 0);
}

#[cfg(unix)]
#[test]
fn an_uploaded_world_folder_brings_no_links() {
    let (dir, core, id) = setup_minecraft();
    let folder = dir.path().join("servers/mc");
    let source = dir.path().join("from-disk");
    world(&source, "Linked");
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, source.join("Linked/escape")).unwrap();
    let name = core.block_on(core.upload_world(&id, source)).unwrap();
    assert_eq!(name, "Linked");
    assert!(folder.join("Linked/level.dat").is_file());
    assert!(std::fs::symlink_metadata(folder.join("Linked/escape")).is_err());
}

fn write_zip(path: &Path, files: &[(&str, &[u8])]) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, bytes) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
}

/// Another game's worlds: listed from their files, switched by their setting, and
/// deleted to the trash.
#[test]
fn another_games_worlds_list_switch_and_delete() {
    let (dir, core, id) = setup_with_egg(|egg| {
        egg.replace(
            "native:\n",
            "native:\n  worlds:\n    dirs: [saves]\n    files: '*.wld'\n    variables: [WORLD]\n",
        )
        .replace(
            "  variables:\n  - key: PORT",
            "  variables:\n  - key: WORLD\n    label: World name\n    default: World\n  - key: PORT",
        )
    });
    let saves = dir.path().join("servers").join(&id).join("saves");
    std::fs::create_dir_all(&saves).unwrap();
    for file in ["World.wld", "World.wld.bak", "Second.wld"] {
        std::fs::write(saves.join(file), "x").unwrap();
    }
    assert!(core.has_game_worlds(&id));
    let list = core.game_worlds(&id).unwrap();
    assert_eq!(list.setting, "World name");
    assert_eq!(list.active, "World");
    let names: Vec<&str> = list.worlds.iter().map(|w| w.name.as_str()).collect();
    assert_eq!(names, ["World", "Second"]);
    assert_eq!(list.worlds[0].files.len(), 2);

    core.switch_game_world(&id, "Second").unwrap();
    assert_eq!(core.server(&id).unwrap().config.values["WORLD"], "Second");
    assert!(core.switch_game_world(&id, "../x").is_err());

    core.delete_game_world(&id, "World").unwrap();
    assert!(!saves.join("World.wld").exists() && !saves.join("World.wld.bak").exists());
    assert!(saves.join("Second.wld").exists());
    assert!(core.delete_game_world(&id, "World").is_err());
}

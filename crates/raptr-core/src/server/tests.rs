use crate::{Installed, PendingInstall};

use super::*;

fn core_with_server() -> (tempfile::TempDir, Core) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    let config = ServerConfig {
        extra: Default::default(),
        id: "s".into(),
        name: "S".into(),
        recipe: "missing".into(),
        version: String::new(),
        values: Default::default(),
        eula_accepted: false,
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
        stop_when_empty_minutes: None,
        domain: None,
        backups: Default::default(),
        install_pending: None,
        blueprint: None,
        java: None,
        ask_before_start: false,
        protected: false,
    };
    store::save(&paths, &config).unwrap();
    let core = Core::new(paths).unwrap();
    // The recipe is missing, so it loads as InstallFailed; make it startable.
    core.inner.set_state("s", ServerState::Offline, None);
    (dir, core)
}

fn handle() -> ProcessHandle {
    ProcessHandle {
        stdin: tokio::sync::mpsc::unbounded_channel().0,
        kill: Default::default(),
        signal: Default::default(),
        generation: 1,
        pid: None,
        container: None,
        lines: tokio::sync::broadcast::channel(1).0,
    }
}

#[test]
fn a_process_attached_after_stop_was_pressed_is_reported() {
    let (_dir, core) = core_with_server();
    core.inner.set_state("s", ServerState::Starting, None);
    core.stop("s").unwrap(); // no process yet: nothing to send to
    assert!(core.inner.attach_process("s", Some(handle())));
    // A normal start isn't.
    core.inner.set_state("s", ServerState::Starting, None);
    assert!(!core.inner.attach_process("s", Some(handle())));
}

#[test]
fn only_one_install_at_a_time_and_it_can_be_cancelled() {
    let (_dir, core) = core_with_server();
    core.inner.begin_install("s").unwrap();
    assert!(core.inner.begin_install("s").is_err());
    assert!(core.inner.claim_stopped("s", "x", "stop first").is_err());
    core.stop("s").unwrap();
    assert_eq!(core.server("s").unwrap().state, ServerState::InstallFailed);
    core.inner.begin_install("s").unwrap();
}

#[test]
fn a_leftover_process_must_be_ended_before_restore_delete_or_reinstall() {
    let (_dir, core) = core_with_server();
    core.inner.set_state("s", ServerState::Crashed, None);
    core.inner.mark_leftover("s");
    for err in [
        core.inner
            .claim_stopped("s", "Restoring a backup…", "stop first")
            .unwrap_err(),
        core.inner.begin_install("s").unwrap_err(),
        core.inner.check_no_leftover("s").unwrap_err(),
    ] {
        assert!(err.to_string().contains("End it first"), "{err}");
    }
    assert!(core.server("s").unwrap().busy.is_none());
}

#[test]
fn a_backup_cant_be_deleted_while_a_restore_reads_it() {
    let (_dir, core) = core_with_server();
    core.inner
        .set_busy("s", Some("Restoring a backup…".into()))
        .unwrap();
    for err in [
        core.block_on(core.delete_backup("s", "2026-12-06_21-30-05"))
            .unwrap_err(),
        core.block_on(core.delete_backup_from("s", "2026-12-06_21-30-05", None))
            .unwrap_err(),
    ] {
        assert!(err.to_string().contains("Wait until it's done"), "{err}");
    }
}

#[test]
fn deleting_claims_the_server_so_it_cant_start() {
    let (_dir, core) = core_with_server();
    core.inner
        .claim_stopped("s", "Deleting…", "stop first")
        .unwrap();
    assert!(core.inner.start("s").is_err());
    assert!(core.inner.begin_install("s").is_err());
}

#[test]
fn a_full_queue_drops_console_lines_first_and_stays_bounded() {
    let (_dir, core) = core_with_server();
    for _ in 0..MAX_QUEUED_LOSSY + 100 {
        core.inner.say("s", "line".into());
    }
    let queued = core.events().len();
    assert!(queued <= MAX_QUEUED_LOSSY + 10, "{queued}");
    core.inner
        .set_state("s", ServerState::Crashed, Some("x".into()));
    let events = core.events();
    let mut crashed = false;
    while let Ok(event) = events.try_recv() {
        crashed |= matches!(
            event,
            Event::StateChanged {
                state: ServerState::Crashed,
                ..
            }
        );
    }
    assert!(crashed);

    // Nobody reading at all: the queue stops growing.
    for _ in 0..MAX_QUEUED + 100 {
        core.inner.emit(Event::ServersChanged);
    }
    assert_eq!(core.events().len(), MAX_QUEUED);
}

#[test]
fn an_empty_server_stops_after_its_limit_and_says_why() {
    let (_dir, core) = core_with_server();
    core.inner
        .modify_config("s", |c| {
            c.stop_when_empty_minutes = Some(15);
            Ok(())
        })
        .unwrap();
    let (stdin, mut typed) = tokio::sync::mpsc::unbounded_channel();
    core.inner
        .attach_process("s", Some(ProcessHandle { stdin, ..handle() }));
    core.inner.set_state("s", ServerState::Running, None);
    core.inner.set_players(
        "s",
        Some(Players {
            online: 0,
            max: 20,
            names: Vec::new(),
        }),
    );

    // The first empty sample starts the countdown.
    core.inner.check_empty_servers();
    let left = core.stops_when_empty_in("s").unwrap();
    assert!(left > Duration::from_secs(14 * 60), "{left:?}");
    assert_eq!(core.server("s").unwrap().state, ServerState::Running);

    // Fifteen minutes later it stops.
    if let Some(entry) = core.inner.servers.lock().unwrap().get_mut("s") {
        entry.empty_since = Some(Instant::now() - Duration::from_secs(15 * 60));
    }
    core.inner.check_empty_servers();
    assert_eq!(core.server("s").unwrap().state, ServerState::Stopping);
    assert_eq!(typed.try_recv().unwrap(), "stop");
    assert_eq!(core.stops_when_empty_in("s"), None);
    // Once it has stopped, the log says why, and that Raptr did it.
    core.inner.set_state("s", ServerState::Offline, None);
    let log = core.activity("s", 10);
    assert!(
        log.iter().any(|e| e.event.as_deref() == Some("stop")
            && e.actor.as_deref() == Some("auto")
            && e.detail.as_deref() == Some("No players for 15 minutes")),
        "{log:?}"
    );
}

/// A Minecraft join or leave line changes who's on at once; the ping's sample (12 names
/// at most) isn't taken for everyone.
#[test]
fn joins_and_leaves_change_who_is_on() {
    use crate::minecraft::players::Presence;
    let (_dir, core) = core_with_server();
    let on = |core: &Core| core.inner.server_players("s");
    let players = |online, names: &[&str]| Players {
        online,
        max: 20,
        names: names.iter().map(|n| n.to_string()).collect(),
    };
    // Nothing pinged yet: a join starts the list.
    core.inner
        .minecraft_presence("s", &Presence::Joined("Steve".into()));
    assert_eq!(on(&core).map(|p| p.names), Some(vec!["Steve".to_string()]));
    core.inner
        .set_players("s", Some(players(2, &["Steve", "Alex"])));
    core.inner
        .minecraft_presence("s", &Presence::Left("Steve".into()));
    assert_eq!(on(&core), Some(players(1, &["Alex"])));
    // Someone the list doesn't have, when it's complete: nothing to take away.
    core.inner
        .minecraft_presence("s", &Presence::Left("Herobrine".into()));
    assert_eq!(on(&core), Some(players(1, &["Alex"])));
    // A sample: whoever leaves was counted, and whoever joins may already be.
    core.inner.set_players("s", Some(players(30, &["Alex"])));
    core.inner
        .minecraft_presence("s", &Presence::Left("Notch".into()));
    assert_eq!(on(&core), Some(players(29, &["Alex"])));
    core.inner
        .minecraft_presence("s", &Presence::Joined("Jeb".into()));
    assert_eq!(on(&core), Some(players(29, &["Alex"])));
}

#[test]
fn the_countdown_is_off_unless_set_and_running() {
    let (_dir, core) = core_with_server();
    core.inner.set_state("s", ServerState::Running, None);
    core.inner.set_players(
        "s",
        Some(Players {
            online: 0,
            max: 20,
            names: Vec::new(),
        }),
    );
    core.inner.check_empty_servers();
    assert_eq!(core.stops_when_empty_in("s"), None);
    // Its recipe is missing, so its players can't be counted: the setting is refused.
    assert!(core.set_stop_when_empty("s", Some(10)).is_err());
    core.set_stop_when_empty("s", None).unwrap();
}

#[test]
fn stop_when_empty_is_saved_with_the_server() {
    let (dir, core) = core_with_server();
    let paths = Paths::at(dir.path().to_path_buf());
    assert_eq!(
        store::load_all(&paths).unwrap()[0].stop_when_empty_minutes,
        None
    );
    core.inner
        .modify_config("s", |c| {
            c.stop_when_empty_minutes = Some(30);
            Ok(())
        })
        .unwrap();
    assert_eq!(
        store::load_all(&paths).unwrap()[0].stop_when_empty_minutes,
        Some(30)
    );
}

#[test]
fn restart_waits_while_a_job_holds_the_server() {
    let (_dir, core) = core_with_server();
    core.inner.set_state("s", ServerState::Running, None);
    core.inner.set_busy("s", Some("Updating…".into())).unwrap();
    assert!(core.restart("s").is_err());
    // Left alone: a safe update watching it doesn't see a stop.
    assert_eq!(core.inner.state("s").unwrap(), ServerState::Running);
}

#[test]
fn only_one_core_holds_the_data_folder_lock() {
    let (dir, owner) = core_with_server();
    let guest = Core::new(Paths::at(dir.path().to_path_buf())).unwrap();
    let lock = owner.lock_data_folder().expect("the first one gets it");
    assert!(matches!(
        guest.lock_data_folder(),
        Err(crate::server::LockError::Held)
    ));
    drop(lock);
    assert!(guest.lock_data_folder().is_ok());
}

/// A child process being started as the lock is let go (between its fork and its exec)
/// holds a copy of the lock's file for a moment. Letting go still lets go: the next take
/// gets it, rather than finding it "already held" through that copy.
#[test]
fn a_lock_let_go_is_free_even_while_a_child_holds_a_copy() {
    let (dir, owner) = core_with_server();
    let guest = Core::new(Paths::at(dir.path().to_path_buf())).unwrap();
    let lock = owner.lock_data_folder().unwrap();
    // What fork gives the child: the same open file, lock and all.
    let child = lock.0.try_clone().unwrap();
    drop(lock);
    assert!(guest.lock_data_folder().is_ok());
    drop(child);
}

#[test]
fn a_lock_that_cant_be_taken_isnt_ownership() {
    let (dir, core) = core_with_server();
    // Something in the way of the lock file: it can't be opened, let alone locked.
    let _ = std::fs::remove_file(dir.path().join("owner.lock"));
    std::fs::create_dir(dir.path().join("owner.lock")).unwrap();
    match core.lock_data_folder() {
        Err(crate::server::LockError::Failed(why)) => assert!(why.contains("lock"), "{why}"),
        Err(other) => panic!("{other:?}"),
        Ok(_) => panic!("a lock that wasn't taken counted as owned"),
    }
}

#[test]
fn a_server_whose_settings_cant_be_read_shows_as_broken_and_isnt_saved_over() {
    let (dir, core) = core_with_server();
    drop(core);
    let paths = Paths::at(dir.path().to_path_buf());
    let file = paths.config("s");
    // Cut short, as a power cut could leave it.
    std::fs::write(&file, "name = \"S\"\nrecipe = \"pap").unwrap();
    let core = Core::new(paths.clone()).unwrap();
    let info = core.server("s").expect("still listed");
    assert_eq!(info.state, ServerState::InstallFailed);
    assert!(
        info.last_error
            .unwrap()
            .contains("raptr.toml) can't be read"),
        "{:?}",
        core.server("s")
    );
    assert!(core.inner.modify_config("s", |_| Ok(())).is_err());
    assert!(core.start("s").is_err());
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "name = \"S\"\nrecipe = \"pap"
    );
    // It can still be deleted.
    core.block_on(core.delete("s")).unwrap();
    assert!(core.server("s").is_none());
}

#[test]
fn stale_unpacked_imports_and_uploads_are_removed_at_startup() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    let temp = paths.temp();
    // No process has this PID.
    for name in [
        "import-4294967294-1",
        "import-4294967294",
        "world-upload-4294967294-1",
        "backup-4294967294-smp-1a2b",
        "backup-smp-1a2b",
        "extract-x",
        "java-21-extract",
        "unrelated",
    ] {
        std::fs::create_dir_all(temp.join(name).join("inside")).unwrap();
    }
    std::fs::write(temp.join("OpenJDK21.tar.gz.part"), "half").unwrap();
    let own = format!("import-{}-1", std::process::id());
    std::fs::create_dir_all(temp.join(&own)).unwrap();
    let core = Core::new(paths).unwrap();
    // Only the data folder's owner clears it: a CLI command's core must not delete the
    // app's downloads in progress.
    assert_eq!(std::fs::read_dir(&temp).unwrap().count(), 10);
    core.start_owner_jobs();
    let mut left: Vec<String> = std::fs::read_dir(&temp)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, [own, "unrelated".to_string()]);
}

#[test]
fn an_unfinished_install_or_update_shows_as_failed_after_a_restart() {
    for (pending, says) in [
        (
            PendingInstall {
                to: "1.21.11".into(),
                update: false,
            },
            "The install didn't finish. Reinstall it.",
        ),
        (
            PendingInstall {
                to: "build 130".into(),
                update: true,
            },
            "restore the backup \"Before update to build 130\"",
        ),
    ] {
        let (dir, core) = core_with_server();
        // A recipe that exists, so it's the marker that makes it fail.
        let recipe = crate::catalog::recipe::built_in()[0].id.clone();
        core.inner
            .modify_config("s", |c| {
                c.recipe = recipe;
                c.install_pending = Some(pending.clone());
                Ok(())
            })
            .unwrap();
        drop(core);
        let paths = Paths::at(dir.path().to_path_buf());
        assert_eq!(
            store::load_all(&paths).unwrap()[0].install_pending,
            Some(pending)
        );
        let core = Core::new(paths).unwrap();
        let info = core.server("s").unwrap();
        assert_eq!(info.state, ServerState::InstallFailed);
        assert!(info.last_error.unwrap().contains(says));
    }
}

#[test]
fn settings_changes_at_once_keep_each_other() {
    let (dir, core) = core_with_server();
    std::thread::scope(|s| {
        for n in 0..8 {
            let core = &core;
            s.spawn(move || {
                core.inner
                    .modify_config("s", |c| {
                        c.values.insert(format!("K{n}"), n.to_string());
                        Ok(())
                    })
                    .unwrap();
            });
        }
    });
    // A failed change saves nothing.
    assert!(
        core.inner
            .modify_config("s", |c| {
                c.name = "Lost".into();
                Err::<(), _>(Error::InvalidState("no".into()))
            })
            .is_err()
    );
    let paths = Paths::at(dir.path().to_path_buf());
    let saved = &store::load_all(&paths).unwrap()[0];
    assert_eq!(saved.values.len(), 8);
    assert_eq!(saved.name, "S");
    assert_eq!(core.inner.config("s").unwrap(), {
        let mut s = saved.clone();
        s.id = "s".into();
        s
    });
}

#[test]
fn an_install_that_ends_early_removes_its_staging_folder() {
    let (dir, core) = core_with_server();
    let staging = dir.path().join("tmp/import-1-1");
    std::fs::create_dir_all(staging.join("world")).unwrap();
    core.inner.begin_install("s").unwrap();
    core.spawn_install_with(
        "s",
        super::install::Extras {
            copy_from: Some(staging.clone()),
            remove_after: Some(staging.clone()),
            ..Default::default()
        },
    );
    // The recipe is missing, so the install fails at once.
    for _ in 0..100 {
        if !staging.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(!staging.exists());
}

#[test]
fn a_world_upload_waits_while_a_job_holds_the_server() {
    let (dir, core) = core_with_server();
    core.inner.set_busy("s", Some("Restoring…".into())).unwrap();
    let err = core
        .block_on(core.upload_world("s", dir.path().to_path_buf()))
        .unwrap_err()
        .to_string();
    assert!(err.contains("Wait until it's done"), "{err}");
}

/// An egg from a blueprint's repo never brings a way to run on this computer, and never
/// replaces an egg the user imported under the same name.
#[test]
fn repo_eggs_only_run_in_a_container() {
    let dir = tempfile::tempdir().unwrap();
    let core = Core::new(Paths::at(dir.path().to_path_buf())).unwrap();
    let paper = crate::catalog::library::egg("minecraft/paper").unwrap();
    let install = crate::catalog::library::install_script("minecraft/paper", &paper);
    let json = crate::catalog::egg::ptdl::export(&paper, install, false)
        .replace("Minecraft: Paper", "Shared");
    let file = dir.path().join("shared.json");
    std::fs::write(&file, &json).unwrap();

    let (mine, _) = core.import_egg(&file).unwrap();
    assert_eq!(mine.id, "egg-shared");
    let (repo, _) = core.import_egg_contained(&file).unwrap();
    // Not the same egg (no native block), so not the same id.
    assert_eq!(repo.id, "egg-shared-2");
    assert!(core.recipe("egg-shared-2-native").is_none());
    assert!(core.recipe("egg-shared-native").is_some());
    // And not after a restart either.
    drop(core);
    let core = Core::new(Paths::at(dir.path().to_path_buf())).unwrap();
    assert!(core.recipe("egg-shared-2-native").is_none());
    assert!(core.recipe("egg-shared-2").is_some());
}

#[test]
fn blueprint_state_that_cant_be_read_is_an_error_not_a_fresh_start() {
    let (dir, _core) = core_with_server();
    let paths = Paths::at(dir.path().to_path_buf());
    // Missing: a fresh start.
    assert_eq!(
        super::blueprint::read_state(&paths, "s").unwrap(),
        Default::default()
    );
    std::fs::create_dir_all(paths.blueprint("s")).unwrap();
    std::fs::write(paths.blueprint("s").join("state.json"), "{\"owned\": {").unwrap();
    assert!(super::blueprint::read_state(&paths, "s").is_err());
}

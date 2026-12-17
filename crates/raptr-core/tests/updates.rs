//! Safe updates against the fake server: a build that runs is kept, one that fails to
//! start is rolled back to the backup made before it, and Kill cancels an update.

mod common;

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use raptr_core::ServerState;
use raptr_core::server::update::UpdateOutcome;

use common::*;

const WATCH: Duration = Duration::from_secs(2);

fn activity(core: &raptr_core::Core, id: &str) -> Vec<String> {
    core.activity(id, 100).into_iter().map(|e| e.text).collect()
}

#[test]
fn a_build_that_fails_to_start_is_rolled_back() {
    let (dir, core, id) = setup();
    let folder = dir.path().join("servers/fake");
    let mut console = Vec::new();
    std::fs::write(folder.join("world.dat"), b"old world").unwrap();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);

    let outcome = core
        .block_on(core.safe_update_with(
            &id,
            "build 2",
            Box::new(|folder| {
                std::fs::write(folder.join("world.dat"), b"upgraded world").unwrap();
                std::fs::write(folder.join("broken-build"), b"").unwrap();
                Ok(())
            }),
            WATCH,
        ))
        .unwrap();
    let UpdateOutcome::RolledBack { to, reason } = &outcome else {
        panic!("expected a rollback, got {outcome:?}");
    };
    assert_eq!(to, "build 2");
    assert!(reason.contains("exit code 1"), "{reason}");

    // The old build is back, with its world, and running again as before.
    let server = core.server(&id).unwrap();
    assert_eq!(server.state, ServerState::Running);
    assert_eq!(server.busy, None);
    assert_eq!(server.config.installed.unwrap().build, None);
    assert!(!folder.join("broken-build").exists());
    assert_eq!(
        std::fs::read(folder.join("world.dat")).unwrap(),
        b"old world"
    );

    let backups = core.backups(&id);
    assert_eq!(backups.len(), 1);
    assert_eq!(
        backups[0].label.as_deref(),
        Some("Before update to build 2")
    );
    let log = activity(&core, &id);
    assert!(
        log.iter()
            .any(|t| t.starts_with("Update to build 2 failed, rolled back")),
        "{log:#?}"
    );
    assert!(outcome.message().starts_with("Update failed, rolled back."));

    core.kill(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
}

#[test]
fn a_build_that_runs_is_kept_and_a_stopped_server_stays_stopped() {
    let (dir, core, id) = setup();
    let folder = dir.path().join("servers/fake");
    let outcome = core
        .block_on(core.safe_update_with(
            &id,
            "build 2",
            Box::new(|folder| {
                std::fs::write(folder.join("new-build.jar"), b"new").unwrap();
                Ok(())
            }),
            WATCH,
        ))
        .unwrap();
    assert_eq!(
        outcome,
        UpdateOutcome::Updated {
            to: "build 2".into()
        }
    );
    let server = core.server(&id).unwrap();
    assert_eq!(server.state, ServerState::Offline);
    assert_eq!(server.busy, None);
    assert_eq!(
        server.config.installed.unwrap().build.as_deref(),
        Some("build 2")
    );
    assert!(folder.join("new-build.jar").exists());
    assert!(
        activity(&core, &id)
            .iter()
            .any(|t| t == "Updated to build 2")
    );
}

/// An install step that waits for the test: it says when it's running (after writing
/// `half-installed` when `write`), then holds until released (or 60 seconds pass).
fn held_install(
    write: bool,
) -> (
    raptr_core::server::update::InstallFn,
    Receiver<()>,
    Sender<()>,
) {
    let (started_tx, started) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let install = Box::new(move |folder: &std::path::Path| {
        if write {
            std::fs::write(folder.join("half-installed"), b"").unwrap();
        }
        let _ = started_tx.send(());
        let _ = released.recv_timeout(Duration::from_secs(60));
        Ok(())
    });
    (install, started, release)
}

fn assert_put_back(core: &raptr_core::Core, id: &str, folder: &std::path::Path) {
    let server = core.server(id).unwrap();
    assert_eq!(server.state, ServerState::Offline);
    assert_eq!(server.busy, None);
    assert_eq!(server.config.installed.unwrap().build, None);
    assert!(!folder.join("half-installed").exists());
    // It can start normally afterwards.
    let mut console = Vec::new();
    core.start(id).unwrap();
    wait_for(core, ServerState::Running, &mut console);
    core.kill(id).unwrap();
    wait_for(core, ServerState::Offline, &mut console);
}

#[test]
fn kill_cancels_an_update_and_puts_the_old_build_back() {
    let (dir, core, id) = setup();
    let folder = dir.path().join("servers/fake");
    let (install, started, release) = held_install(true);
    let job = core.safe_update_with(&id, "build 2", install, WATCH);
    // The new build is half in when Kill comes.
    started
        .recv_timeout(Duration::from_secs(20))
        .expect("never installed");
    assert_eq!(core.server(&id).unwrap().state, ServerState::Installing);
    // Starting is refused while it updates.
    assert!(core.start(&id).is_err());
    core.kill(&id).unwrap();
    let outcome = core.block_on(job).unwrap();
    let _ = release.send(());
    assert_eq!(outcome, UpdateOutcome::Cancelled);
    assert_put_back(&core, &id, &folder);
}

/// A Kill the moment it shows Installing, before the install's task may even exist,
/// is never lost: the update is cancelled, not finished.
#[test]
fn a_kill_as_the_install_begins_is_never_lost() {
    let (dir, core, id) = setup();
    let folder = dir.path().join("servers/fake");
    let (install, _started, release) = held_install(false);
    let job = core.safe_update_with(&id, "build 2", install, WATCH);
    let began = Instant::now();
    while core.server(&id).unwrap().state != ServerState::Installing {
        assert!(began.elapsed() < Duration::from_secs(20), "never installed");
        std::thread::yield_now();
    }
    core.kill(&id).unwrap();
    let outcome = core.block_on(job).unwrap();
    let _ = release.send(());
    assert_eq!(outcome, UpdateOutcome::Cancelled);
    assert_put_back(&core, &id, &folder);
}

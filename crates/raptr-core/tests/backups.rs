//! Backups of a running server: pausing saves, and making and deleting backups.

mod common;

use std::time::Duration;

use raptr_core::ServerState;

use common::*;

#[test]
fn backup_while_running_pauses_saving() {
    let (dir, core, id) = setup();
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    std::fs::write(dir.path().join("servers/fake/world.dat"), b"world").unwrap();
    let info = core.block_on(core.create_backup(&id)).unwrap();
    assert!(!info.automatic);
    assert_eq!(core.backups(&id).len(), 1);
    core.stop(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
    for expected in ["ok: save-off", "Saved the game", "ok: save-on"] {
        assert!(
            console.iter().any(|l| l == expected),
            "missing {expected}: {console:#?}"
        );
    }

    // Restoring brings the old world back and keeps a backup of what was replaced.
    std::fs::write(dir.path().join("servers/fake/world.dat"), b"changed").unwrap();
    std::thread::sleep(Duration::from_millis(1100)); // backups are named by the second
    core.block_on(core.restore_backup(&id, &info.name)).unwrap();
    assert_eq!(
        std::fs::read(dir.path().join("servers/fake/world.dat")).unwrap(),
        b"world"
    );
    assert_eq!(core.backups(&id).len(), 2);
}

#[test]
fn backups_are_made_and_deleted_without_blocking() {
    let (_dir, core, id) = setup();
    let made = core.block_on(core.create_backup(&id)).unwrap();
    assert_eq!(core.backups(&id).len(), 1);
    core.block_on(core.delete_backup(&id, &made.name)).unwrap();
    assert!(core.backups(&id).is_empty());
}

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

/// Waits until copying to every destination has finished (or failed).
fn wait_for_copies(core: &raptr_core::Core, id: &str) -> raptr_core::protocol::BackupsOverview {
    use raptr_core::protocol::CopyState;
    for _ in 0..400 {
        let overview = core.block_on(core.backups_overview(id)).unwrap();
        let settled = overview.copies.iter().all(|c| {
            c.state != CopyState::Copying && (c.last_copied.is_some() || c.error.is_some())
        });
        if settled {
            return overview;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("copying didn't finish");
}

#[test]
fn backups_are_copied_to_a_folder_and_restored_from_it() {
    use raptr_core::protocol::{BackupSettingsSet, CopyState, DestinationInput, DestinationKind};

    let (dir, core, id) = setup();
    let drive = tempfile::tempdir().unwrap();
    let world = dir.path().join("servers/fake/world.dat");
    std::fs::write(&world, b"world").unwrap();

    let destination = core
        .block_on(core.save_backup_destination(DestinationInput {
            id: None,
            name: "External drive".into(),
            kind: DestinationKind::Folder,
            folder: Some(drive.path().to_string_lossy().into_owned()),
            s3: None,
            password: None,
        }))
        .unwrap();
    assert_eq!(core.backup_destinations().len(), 1);
    let overview = core
        .block_on(core.set_backup_options(BackupSettingsSet {
            id: id.clone(),
            keep: None,
            copy_to: Some(vec![destination.id.clone()]),
            copy_keep: None,
        }))
        .unwrap();
    assert_eq!(overview.copies.len(), 1);
    assert_eq!(overview.copies[0].keep.monthly, 6);
    assert_eq!(
        core.backup_destinations()[0].servers,
        std::slice::from_ref(&id)
    );

    // A new backup is copied in the background.
    let made = core
        .block_on(core.create_backup_labeled(&id, Some("Before the end fight".into())))
        .unwrap();
    let overview = wait_for_copies(&core, &id);
    let copy = &overview.copies[0];
    assert_eq!(copy.state, CopyState::Idle, "{:?}", copy.error);
    assert!(copy.used_bytes.unwrap() > 0);
    assert!(drive.path().join("fake/repo.json").is_file());
    let listed = core.block_on(core.backups_everywhere(&id)).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].locations, ["local", destination.id.as_str()]);
    assert_eq!(listed[0].label.as_deref(), Some("Before the end fight"));

    // Only at the destination now.
    core.block_on(core.delete_backup_from(&id, &made.name, Some(vec!["local".into()])))
        .unwrap();
    let listed = core.block_on(core.backups_everywhere(&id)).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].locations, [destination.id.as_str()]);

    // Browsable from there, with what changed since.
    std::fs::write(&world, b"changed!").unwrap();
    let files = core
        .block_on(core.backup_files(&id, &made.name, None))
        .unwrap();
    let file = files.iter().find(|f| f.name == "world.dat").unwrap();
    assert_eq!(file.size, 5);
    assert_eq!(file.changed, Some(true));

    // Restoring downloads it first.
    std::thread::sleep(Duration::from_millis(1100)); // backups are named by the second
    core.block_on(core.restore_backup_from(&id, &made.name, None))
        .unwrap();
    assert_eq!(std::fs::read(&world).unwrap(), b"world");
    wait_for_copies(&core, &id);
    let listed = core.block_on(core.backups_everywhere(&id)).unwrap();
    let restored = listed.iter().find(|b| b.name == made.name).unwrap();
    assert!(restored.locations.contains(&"local".to_string()));

    // Deleting everywhere; then the destination itself.
    core.block_on(core.delete_backup_from(&id, &made.name, None))
        .unwrap();
    assert!(
        !core
            .block_on(core.backups_everywhere(&id))
            .unwrap()
            .iter()
            .any(|b| b.name == made.name)
    );
    core.block_on(core.delete_backup_destination(&destination.id, true))
        .unwrap();
    assert!(core.backup_destinations().is_empty());
    assert!(core.server(&id).unwrap().config.backups.copy_to.is_empty());
    assert!(!drive.path().join("fake").join("repo.json").exists());
}

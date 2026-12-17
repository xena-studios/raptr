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
    // Nothing is left to say the restore was cut short.
    assert!(!dir.path().join("servers/fake/.raptr-restoring").exists());
}

/// Raptr closed part way through a restore: the next launch says so, until the server
/// is started anyway or restored again.
#[test]
fn a_restore_cut_short_is_shown_at_the_next_launch() {
    let (dir, core, id) = setup();
    drop(core);
    let marker = dir.path().join("servers/fake/.raptr-restoring");
    std::fs::write(&marker, "Dec 6, 9:30 PM").unwrap();
    let core = raptr_core::Core::new(raptr_core::storage::paths::Paths::at(
        dir.path().to_path_buf(),
    ))
    .unwrap();
    let info = core.server(&id).unwrap();
    assert_eq!(info.state, ServerState::Crashed);
    let error = info.last_error.unwrap();
    assert!(
        error.contains("restoring the backup of Dec 6, 9:30 PM"),
        "{error}"
    );
    let mut console = Vec::new();
    core.start(&id).unwrap();
    assert!(!marker.exists());
    wait_for(&core, ServerState::Running, &mut console);
    core.kill(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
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
            confirm: false,
        }))
        .unwrap();
    assert_eq!(core.backup_destinations().len(), 1);
    let overview = core
        .block_on(core.set_backup_options(BackupSettingsSet {
            id: id.clone(),
            keep: None,
            copy_to: Some(vec![destination.id.clone()]),
            copy_keep: None,
            include_databases: None,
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
    // In this computer's own folder there.
    let machine = std::fs::read_to_string(dir.path().join("machine-id")).unwrap();
    let ours = drive.path().join(machine.trim());
    assert!(ours.join("fake/repo.json").is_file());
    // Another computer's backups of a server with the same id, at the same place.
    let theirs = drive.path().join("0123456789abcdef/fake");
    std::fs::create_dir_all(theirs.join("snapshots")).unwrap();
    std::fs::write(theirs.join("repo.json"), br#"{"format":"raptr-backups"}"#).unwrap();
    std::fs::write(theirs.join("snapshots/2026-01-01_00-00-00-auto.json"), b"x").unwrap();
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
    core.block_on(core.restore_backup_from(&id, &made.name, None, None))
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
    assert!(!ours.join("fake").join("repo.json").exists());
    // The other computer's are still there.
    assert!(theirs.join("repo.json").is_file());
    assert!(
        theirs
            .join("snapshots/2026-01-01_00-00-00-auto.json")
            .is_file()
    );
}

/// A restore from a backup with a damaged piece fails before it changes anything.
#[test]
fn a_damaged_backup_never_costs_the_current_files() {
    let (dir, core, id) = setup();
    let world = dir.path().join("servers/fake/world.dat");
    let big: Vec<u8> = (0..400_000u32).flat_map(|n| n.to_le_bytes()).collect();
    std::fs::write(&world, &big).unwrap();
    let made = core.block_on(core.create_backup(&id)).unwrap();
    std::fs::write(&world, b"what's there now").unwrap();
    std::fs::write(dir.path().join("servers/fake/new.txt"), b"new").unwrap();

    // Damage every piece the backup is stored in (same size, different bytes).
    let chunks = dir.path().join("backups/fake/chunks");
    for entry in walkdir::WalkDir::new(&chunks).min_depth(2) {
        let entry = entry.unwrap();
        if entry.file_type().is_file() {
            let mut bytes = std::fs::read(entry.path()).unwrap();
            for b in bytes.iter_mut().skip(8) {
                *b ^= 0x5a;
            }
            std::fs::write(entry.path(), bytes).unwrap();
        }
    }
    std::thread::sleep(Duration::from_millis(1100)); // backups are named by the second
    let err = core
        .block_on(core.restore_backup(&id, &made.name))
        .unwrap_err();
    assert!(err.to_string().contains("damaged"), "{err}");
    assert_eq!(std::fs::read(&world).unwrap(), b"what's there now");
    assert_eq!(
        std::fs::read(dir.path().join("servers/fake/new.txt")).unwrap(),
        b"new"
    );
    assert!(!dir.path().join("servers/fake/.raptr-restoring").exists());
    assert!(
        !dir.path()
            .join("servers/fake/.raptr-restore-staging")
            .exists()
    );
}

/// The same round trip against a real S3 server (MinIO, or moto's S3 server), encrypted.
/// Runs when RAPTR_TEST_S3_ENDPOINT is set, with a bucket RAPTR_TEST_S3_BUCKET that
/// exists and keys in RAPTR_TEST_S3_KEY / RAPTR_TEST_S3_SECRET.
#[test]
fn backups_are_copied_to_s3_encrypted_and_restored_from_it() {
    use raptr_core::protocol::{
        BackupSettingsSet, CopyState, DestinationInput, DestinationKind, S3Input,
    };
    let Ok(endpoint) = std::env::var("RAPTR_TEST_S3_ENDPOINT") else {
        eprintln!("skipped: RAPTR_TEST_S3_ENDPOINT isn't set");
        return;
    };
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.into());
    let (dir, core, id) = setup();
    let world = dir.path().join("servers/fake/world.dat");
    // Big enough to be several chunks.
    let big: Vec<u8> = (0..6_000_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    std::fs::write(&world, &big).unwrap();
    let input = |password: Option<&str>, secret: &str| DestinationInput {
        id: None,
        name: "S3".into(),
        kind: DestinationKind::S3,
        folder: None,
        s3: Some(S3Input {
            endpoint: endpoint.clone(),
            region: Some("us-east-1".into()),
            bucket: env("RAPTR_TEST_S3_BUCKET", "raptr-test"),
            prefix: Some(format!("run-{}", std::process::id())),
            access_key_id: env("RAPTR_TEST_S3_KEY", "testing"),
            secret_access_key: Some(secret.into()),
            path_style: Some(true),
        }),
        password: password.map(Into::into),
        confirm: false,
    };

    let checked = core
        .block_on(
            core.test_backup_destination(input(None, &env("RAPTR_TEST_S3_SECRET", "testing"))),
        )
        .unwrap();
    assert!(checked.ok, "{}", checked.message);
    let destination = core
        .block_on(core.save_backup_destination(input(
            Some("correct horse"),
            &env("RAPTR_TEST_S3_SECRET", "testing"),
        )))
        .unwrap();
    assert!(destination.encrypted);
    core.block_on(core.set_backup_options(BackupSettingsSet {
        id: id.clone(),
        keep: None,
        copy_to: Some(vec![destination.id.clone()]),
        copy_keep: None,
        include_databases: None,
    }))
    .unwrap();

    let made = core.block_on(core.create_backup(&id)).unwrap();
    let overview = wait_for_copies(&core, &id);
    assert_eq!(
        overview.copies[0].state,
        CopyState::Idle,
        "{:?}",
        overview.copies[0].error
    );

    // A second backup after a small change sends only a little.
    let mut changed = big.clone();
    changed[3_000_000..3_004_096].fill(7);
    std::fs::write(&world, &changed).unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    let second = core.block_on(core.create_backup(&id)).unwrap();
    assert!(
        second.new_bytes < 2_500_000,
        "stored {} new bytes",
        second.new_bytes
    );
    wait_for_copies(&core, &id);

    // Gone from here, back from S3.
    core.block_on(core.delete_backup_from(&id, &made.name, Some(vec!["local".into()])))
        .unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    core.block_on(core.restore_backup_from(&id, &made.name, None, None))
        .unwrap();
    assert_eq!(std::fs::read(&world).unwrap(), big);

    core.block_on(core.delete_backup_destination(&destination.id, true))
        .unwrap();
}

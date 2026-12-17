use super::*;

/// A data folder with one server, a backup and something in the trash.
fn data_folder() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let server = data.join("servers/smp");
    std::fs::create_dir_all(server.join("world/region")).unwrap();
    std::fs::write(
        server.join("raptr.toml"),
        "name = \"SMP\"\nrecipe = \"missing\"\n",
    )
    .unwrap();
    std::fs::write(server.join("world/region/r.0.0.mca"), vec![7u8; 300_000]).unwrap();
    std::fs::create_dir_all(data.join("backups/smp/snapshots")).unwrap();
    std::fs::write(data.join("backups/smp/snapshots/1.json"), "{}").unwrap();
    std::fs::create_dir_all(data.join("trash/smp/1/item")).unwrap();
    std::fs::write(data.join("trash/smp/1/item/old.txt"), "old").unwrap();
    std::fs::write(data.join("settings.toml"), "theme = \"dark\"\n").unwrap();
    (dir, data)
}

fn moved(core: &Core) -> MoveStatus {
    let status = wait_for_move(core);
    assert_eq!(status.phase, Phase::Done, "{:?}", status.error);
    status
}

#[test]
fn servers_move_to_a_picked_folder_and_back() {
    let (dir, data) = data_folder();
    let drive = dir.path().join("drive/Raptr");
    let core = Core::new(Paths::at(data.clone())).unwrap();
    assert_eq!(core.servers().len(), 1);

    core.move_storage(Some(drive.clone())).unwrap();
    let status = moved(&core);
    assert_eq!(status.done_bytes, status.total_bytes);
    // Moved, checked and switched; the old copy is gone; settings stayed.
    assert_eq!(
        std::fs::read(drive.join("servers/smp/world/region/r.0.0.mca")).unwrap(),
        vec![7u8; 300_000]
    );
    assert!(drive.join("backups/smp/snapshots/1.json").is_file());
    assert!(drive.join("trash/smp/1/item/old.txt").is_file());
    assert!(drive.join(MARK).is_file());
    assert!(!data.join("servers").exists());
    assert!(!data.join("backups").exists());
    assert!(data.join("settings.toml").is_file());
    assert_eq!(core.paths().server("smp"), drive.join("servers/smp"));
    assert_eq!(core.paths().temp(), drive.join("tmp"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&drive).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    // Raptr opened again finds them there.
    drop(core);
    let core = Core::new(Paths::at(data.clone())).unwrap();
    assert_eq!(core.servers().len(), 1);
    assert_eq!(core.paths().custom_storage(), Some(drive.clone()));

    // And back into the data folder.
    core.move_storage(None).unwrap();
    moved(&core);
    assert!(data.join("servers/smp/raptr.toml").is_file());
    assert!(!drive.exists());
    assert!(!data.join(FILE).exists());
    assert_eq!(core.paths().custom_storage(), None);
}

#[test]
fn a_move_is_refused_when_it_cant_be_done_safely() {
    let (dir, data) = data_folder();
    let core = Core::new(Paths::at(data.clone())).unwrap();
    let refused = |to: PathBuf| core.move_storage(Some(to)).unwrap_err().to_string();

    let full = dir.path().join("full");
    std::fs::create_dir_all(&full).unwrap();
    std::fs::write(full.join("photo.jpg"), "x").unwrap();
    assert!(refused(full).contains("isn't empty"));
    assert!(refused(data.join("inside")).contains("inside Raptr's data folder"));
    assert!(refused(dir.path().to_path_buf()).contains("data folder is inside"));
    assert!(refused(dir.path().join("Dropbox/Raptr")).contains("Dropbox"));
    assert!(refused(PathBuf::from("relative/folder")).contains("full path"));
    assert!(
        core.move_storage(None)
            .unwrap_err()
            .to_string()
            .contains("already there")
    );
    // A job running on a server.
    core.inner
        .set_busy("smp", Some("Backing up…".into()))
        .unwrap();
    let busy = refused(dir.path().join("drive"));
    assert!(busy.contains("Wait until SMP is done"), "{busy}");
    core.inner.set_busy("smp", None).unwrap();
    // Nothing moved.
    assert!(data.join("servers/smp/raptr.toml").is_file());
    assert!(core.storage_move_status().is_none());
}

#[test]
fn a_move_cut_short_is_undone_at_the_next_start() {
    let (dir, data) = data_folder();
    let partial = dir.path().join("drive");
    std::fs::create_dir_all(partial.join("servers/smp")).unwrap();
    std::fs::write(partial.join("servers/smp/half"), "x").unwrap();
    std::fs::write(partial.join(MARK), "").unwrap();
    std::fs::write(
        data.join(FILE),
        format!("moving_to = {:?}\n", partial.display().to_string()),
    )
    .unwrap();
    let core = Core::new(Paths::at(data.clone())).unwrap();
    assert!(!partial.exists());
    assert!(!data.join(FILE).exists());
    assert_eq!(core.servers().len(), 1);
    assert_eq!(core.paths().server("smp"), data.join("servers/smp"));
}

#[test]
fn an_old_copy_left_after_a_switch_is_removed_at_the_next_start() {
    let (dir, data) = data_folder();
    let drive = dir.path().join("drive");
    // Switched to the drive, but the copy in the data folder wasn't removed yet.
    copy_tree(&data.join("servers"), &drive.join("servers"), &|_| {}).unwrap();
    std::fs::write(drive.join(MARK), "").unwrap();
    std::fs::write(
        data.join(FILE),
        format!(
            "root = {:?}\nremove = {:?}\n",
            drive.display().to_string(),
            data.display().to_string()
        ),
    )
    .unwrap();
    let core = Core::new(Paths::at(data.clone())).unwrap();
    assert!(!data.join("servers").exists());
    assert!(data.join("settings.toml").is_file());
    assert_eq!(core.servers().len(), 1);
    assert_eq!(read(&data).unwrap().remove, None);
}

#[test]
fn a_drive_that_isnt_connected_is_an_error_not_an_empty_list() {
    let (dir, data) = data_folder();
    let gone = dir.path().join("Volumes/Games/Raptr");
    std::fs::write(
        data.join(FILE),
        format!("root = {:?}\n", gone.display().to_string()),
    )
    .unwrap();
    let e = Core::new(Paths::at(data.clone()))
        .err()
        .unwrap()
        .to_string();
    assert!(e.contains("isn't there right now"), "{e}");
    // Nothing was made where the drive goes.
    assert!(!gone.exists());

    std::fs::write(data.join(FILE), "root = [").unwrap();
    assert!(Core::new(Paths::at(data)).is_err());
}

#[test]
fn cloud_sync_folders_are_known_by_their_names() {
    let base = tempfile::tempdir().unwrap();
    for (rel, service) in [
        ("Mobile Documents/com~apple~CloudDocs/Raptr", "iCloud Drive"),
        ("OneDrive - Contoso/Servers", "OneDrive"),
        ("Dropbox (Personal)/x", "Dropbox"),
        ("My Drive/x", "Google Drive"),
    ] {
        assert_eq!(cloud_synced(&base.path().join(rel)), Some(service), "{rel}");
    }
    assert_eq!(cloud_synced(&base.path().join("Games/Raptr")), None);
}

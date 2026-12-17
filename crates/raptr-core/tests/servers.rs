//! Managing servers: settings, groups, deleting, export and import, and what a running
//! server refuses.

mod common;

use std::collections::BTreeMap;

use raptr_core::ServerState;
use raptr_core::storage::store;

use common::*;

#[test]
fn settings_are_checked_and_saved() {
    let (_dir, core, id) = setup();
    let bad = BTreeMap::from([("PORT".to_string(), "80".to_string())]);
    assert!(core.update_settings(&id, "Fake", &bad).is_err());
    let good = BTreeMap::from([("PORT".to_string(), "25600".to_string())]);
    core.update_settings(&id, "Renamed", &good).unwrap();
    let saved = store::load(core.paths(), "fake").unwrap();
    assert_eq!(saved.name, "Renamed");
    assert_eq!(saved.values["PORT"], "25600");
}

#[test]
fn delete_removes_the_folder() {
    let (dir, core, id) = setup();
    core.block_on(core.delete(&id)).unwrap();
    assert!(!dir.path().join("servers/fake").exists());
    assert!(core.server(&id).is_none());
}

/// A deleted server stops being shared online and its tunnel is forgotten, so a new
/// server that gets the same id isn't put online with the old address.
#[test]
fn delete_stops_sharing_and_forgets_the_tunnel() {
    use raptr_core::Core;
    use raptr_core::integrations::playit::SharePhase;
    use raptr_core::storage::paths::Paths;

    let (dir, core, id) = setup();
    drop(core);
    let state = dir.path().join("playit/state.toml");
    std::fs::create_dir_all(state.parent().unwrap()).unwrap();
    std::fs::write(
        &state,
        "shared = [\"fake\"]\n\n[tunnels.fake]\nid = \"t-1\"\nkind = \"minecraft-java\"\n",
    )
    .unwrap();
    let core = Core::new(Paths::at(dir.path().to_path_buf())).unwrap();
    assert!(core.playit_status(&id).shared());
    let events = core.events();
    core.block_on(core.delete(&id)).unwrap();
    assert_eq!(core.playit_status(&id).phase, SharePhase::Off);
    let saved = std::fs::read_to_string(&state).unwrap();
    assert!(!saved.contains("fake"), "{saved}");
    // Whoever keeps things per server (the console ring, the app) is told.
    let mut deleted = false;
    while let Ok(event) = events.try_recv() {
        deleted |= matches!(event, raptr_core::Event::ServerDeleted { id: ref d } if *d == id);
    }
    assert!(deleted);
}

#[test]
fn export_and_import_round_trip() {
    let (dir, core, id) = setup();
    std::fs::write(dir.path().join("servers/fake/world.dat"), b"world").unwrap();
    core.set_autostart(&id, true).unwrap();
    core.set_upnp(&id, true).unwrap();
    let archive = dir.path().join("fake-export.zip");
    core.block_on(core.export_server(&id, &archive)).unwrap();
    let new_id = core.block_on(core.import_server(&archive)).unwrap();
    assert_eq!(new_id, "fake-2");
    let imported = core.server(&new_id).unwrap();
    // Its settings came along, but nothing that runs by itself or opens it up.
    assert!(!imported.config.autostart && !imported.config.upnp);
    assert_eq!(
        core.paths().config(&new_id),
        dir.path().join("servers/fake-2/raptr.toml")
    );
    assert!(core.paths().config(&new_id).is_file());
    assert_eq!(
        imported.config.values["PORT"],
        core.server(&id).unwrap().config.values["PORT"]
    );
    assert_eq!(imported.state, ServerState::Offline);
    assert_eq!(
        std::fs::read(dir.path().join("servers/fake-2/world.dat")).unwrap(),
        b"world"
    );
    // It runs on this computer only, so its first start waits for a yes.
    assert!(imported.config.ask_before_start);
    let refused = core.start(&new_id).unwrap_err().to_string();
    assert!(refused.contains("came from a file"), "{refused}");
    core.allow_start(&new_id).unwrap();
    assert!(!core.server(&new_id).unwrap().config.ask_before_start);
}

/// A running server that can pause saving (Minecraft's save-off) is exported as it
/// runs, saving paused meanwhile; one that can't must be stopped first.
#[test]
fn a_running_server_exports_with_saving_paused() {
    let (dir, core, id) = setup();
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    std::fs::write(dir.path().join("servers/fake/world.dat"), b"world").unwrap();
    let archive = dir.path().join("running.zip");
    let size = core.block_on(core.export_server(&id, &archive)).unwrap();
    assert_eq!(size, std::fs::metadata(&archive).unwrap().len());
    assert!(core.server(&id).unwrap().busy.is_none(), "no longer busy");
    core.stop(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
    for expected in ["ok: save-off", "Saved the game", "ok: save-on"] {
        assert!(
            console.iter().any(|l| l == expected),
            "missing {expected}: {console:#?}"
        );
    }
    let new_id = core.block_on(core.import_server(&archive)).unwrap();
    assert_eq!(
        std::fs::read(dir.path().join("servers").join(&new_id).join("world.dat")).unwrap(),
        b"world"
    );
}

#[test]
fn a_running_server_that_cant_pause_saving_is_stopped_first() {
    let (dir, core, id) = setup_with_egg(|egg| {
        egg.replace(
            "  backup:\n    pause: [save-off, save-all flush]\n    wait_for: Saved the game\n    resume: [save-on]\n",
            "",
        )
    });
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    let archive = dir.path().join("running.zip");
    let err = core
        .block_on(core.export_server(&id, &archive))
        .unwrap_err()
        .to_string();
    assert!(err.contains("Stop the server"), "{err}");
    assert!(!archive.exists());
    core.stop(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
}

/// The app's export: in the background as a transfer with its progress, into the
/// staging folder, then read back in pieces; what arrives imports as the same server.
#[test]
fn a_background_export_downloads_in_pieces_and_imports() {
    use raptr_core::storage::files::{transfers, upload};
    let (dir, core, id) = setup();
    std::fs::write(
        dir.path().join("servers/fake/world.dat"),
        vec![3u8; 3_000_000],
    )
    .unwrap();
    let (dest, reference) = upload::new_staged(core.paths(), "Fake.zip").unwrap();
    let job = core
        .start_export(&id, dest.clone(), reference.clone(), true)
        .unwrap();
    let done = core.block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(30), async {
            loop {
                let t = core
                    .transfers(&id)
                    .into_iter()
                    .find(|t| t.job == job)
                    .unwrap();
                if t.state != transfers::TransferState::Running {
                    return t;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap()
    });
    assert_eq!(
        done.state,
        transfers::TransferState::Done,
        "{:?}",
        done.error
    );
    assert_eq!(done.kind, transfers::TransferKind::Export);
    assert_eq!(done.label, "Fake.zip");
    assert_eq!(done.path.as_deref(), Some(reference.as_str()));
    assert_eq!(done.total, Some(done.done));
    assert!(done.done >= 3_000_000);
    assert!(core.server(&id).unwrap().busy.is_none());

    let mut bytes = Vec::new();
    loop {
        let piece =
            upload::download_staged(core.paths(), &reference, bytes.len() as u64, None).unwrap();
        bytes.extend_from_slice(&piece.bytes);
        if piece.eof {
            break;
        }
    }
    let copy = dir.path().join("downloaded.zip");
    std::fs::write(&copy, &bytes).unwrap();
    let new_id = core.block_on(core.import_server(&copy)).unwrap();
    assert_eq!(
        std::fs::metadata(dir.path().join("servers").join(&new_id).join("world.dat"))
            .unwrap()
            .len(),
        3_000_000
    );
}

/// A `RAPTR.TOML` in an export (one the server wrote into its folder) never stands in
/// for the settings, on a disk that tells case apart or one that doesn't, and no copy
/// of it stays in the imported folder.
#[test]
fn an_import_takes_only_the_exported_settings() {
    use std::io::Write;
    let (dir, core, id) = setup();
    let archive = dir.path().join("fake-export.zip");
    core.block_on(core.export_server(&id, &archive)).unwrap();
    let mut zip = zip::ZipWriter::new_append(
        std::fs::File::options()
            .read(true)
            .write(true)
            .open(&archive)
            .unwrap(),
    )
    .unwrap();
    for name in ["RAPTR.TOML", "Raptr.toml"] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"name = \"Planted\"\n").unwrap();
    }
    zip.finish().unwrap();
    let new_id = core.block_on(core.import_server(&archive)).unwrap();
    let imported = core.server(&new_id).unwrap();
    assert_eq!(imported.config.name, core.server(&id).unwrap().config.name);
    let names: Vec<String> = std::fs::read_dir(dir.path().join("servers").join(&new_id))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.eq_ignore_ascii_case("raptr.toml"))
        .collect();
    assert_eq!(names, ["raptr.toml"]);
    let text = std::fs::read_to_string(core.paths().config(&new_id)).unwrap();
    assert!(!text.contains("Planted"), "{text}");
}

#[test]
fn groups_rename_and_ungroup() {
    let (_dir, core, id) = setup();
    core.set_group(&id, Some(" Survival ")).unwrap();
    assert_eq!(core.groups(), ["Survival"]);
    core.set_group_collapsed("Survival", true).unwrap();
    core.rename_group("Survival", "SMPs").unwrap();
    assert_eq!(
        core.server(&id).unwrap().config.group.as_deref(),
        Some("SMPs")
    );
    assert_eq!(core.settings().collapsed_groups, ["SMPs"]);
    core.rename(&id, "Main SMP").unwrap();
    let saved = store::load(core.paths(), "fake").unwrap();
    assert_eq!(
        (saved.name.as_str(), saved.group.as_deref()),
        ("Main SMP", Some("SMPs"))
    );
    core.ungroup("SMPs").unwrap();
    assert!(core.groups().is_empty());
}

#[test]
fn a_running_server_cant_be_deleted_reinstalled_or_restored() {
    let (_dir, core, id) = setup();
    let mut console = Vec::new();
    core.start(&id).unwrap();
    assert!(core.block_on(core.delete(&id)).is_err());
    assert!(core.reinstall(&id).is_err());
    wait_for(&core, ServerState::Running, &mut console);
    assert!(
        core.block_on(core.restore_backup(&id, "2026-01-01_00-00-00"))
            .is_err()
    );
    core.stop(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
    assert!(core.server(&id).is_some());
}

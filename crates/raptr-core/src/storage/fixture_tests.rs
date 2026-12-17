//! The 0.1 data folder (`tests/fixtures/data-0.1`): every later Raptr must open it.
//! Never change the fixture to make a test pass; a new format gets a fixture of its own
//! and a migration (see `storage::version`).

use std::path::{Path, PathBuf};

use crate::Core;
use crate::storage::paths::Paths;

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/data-0.1")
}

/// A copy of the fixture to open (opening writes in it).
fn copy() -> (tempfile::TempDir, Paths) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("data");
    for entry in walkdir::WalkDir::new(fixture()).into_iter().flatten() {
        let to = root.join(entry.path().strip_prefix(fixture()).unwrap());
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&to).unwrap();
        } else {
            std::fs::copy(entry.path(), &to).unwrap();
        }
    }
    (dir, Paths::at(root))
}

fn text(rel: &str) -> String {
    std::fs::read_to_string(fixture().join(rel)).unwrap()
}

#[test]
fn the_0_1_data_folder_opens() {
    let (_dir, paths) = copy();
    let core = Core::new(paths.clone()).unwrap();
    let servers = core.servers();
    assert_eq!(servers.len(), 2);
    let smp = servers.iter().find(|s| s.config.id == "smp").unwrap();
    assert_eq!(smp.config.name, "Survival");
    assert_eq!(smp.config.backups.copy_to, ["usb-drive"]);
    assert_eq!(smp.config.backups.keep.daily, 7);
    let valheim = servers.iter().find(|s| s.config.id == "valheim").unwrap();
    assert_eq!(valheim.config.backend, crate::BackendKind::Docker);

    let settings = core.settings();
    assert_eq!(settings.theme, crate::storage::settings::ThemeChoice::Dark);
    assert!(settings.webhook_url.is_some());

    let destinations = crate::storage::backup::remote::destinations::load(&paths);
    assert_eq!(destinations.len(), 2);
    assert!(destinations[1].encrypted());

    core.databases_available().unwrap();
    let dbs = core.inner.dbs.snapshot();
    assert_eq!(dbs.hosts[0].port, 13306);
    assert_eq!(dbs.links_of("smp")[0].label, "luckperms");

    let state: crate::blueprint::apply::State =
        serde_json::from_str(&text("blueprints/smp/state.json")).unwrap();
    assert_eq!(state.databases["luckperms"], "mariadb/survival_luckperms");
}

#[test]
fn the_0_1_files_save_back_byte_for_byte() {
    let (_dir, paths) = copy();
    let core = Core::new(paths.clone()).unwrap();
    assert_eq!(
        toml::to_string_pretty(&core.settings()).unwrap(),
        text("settings.toml")
    );
    for id in ["smp", "valheim"] {
        let config = crate::storage::store::load(&paths, id).unwrap();
        assert_eq!(
            crate::storage::store::to_text(&config).unwrap(),
            text(&format!("servers/{id}/raptr.toml")),
            "{id}"
        );
    }
    assert_eq!(
        String::from_utf8(serde_json::to_vec_pretty(&core.inner.dbs.snapshot()).unwrap()).unwrap(),
        text("databases/state.json").trim_end()
    );
    crate::storage::backup::remote::destinations::update(&paths, |_| Ok(())).unwrap();
    assert_eq!(
        std::fs::read_to_string(paths.root().join("backup-destinations.json")).unwrap(),
        text("backup-destinations.json").trim_end()
    );
    let state: crate::blueprint::apply::State =
        serde_json::from_str(&text("blueprints/smp/state.json")).unwrap();
    assert_eq!(
        serde_json::to_string_pretty(&state).unwrap(),
        text("blueprints/smp/state.json").trim_end()
    );
    // Opening it changed nothing it didn't need to.
    assert_eq!(
        std::fs::read_to_string(paths.root().join("version.toml")).unwrap(),
        text("version.toml")
    );
}

#[test]
fn a_folder_from_before_formats_were_recorded_is_brought_up_to_date() {
    let (_dir, paths) = copy();
    std::fs::remove_file(paths.root().join("version.toml")).unwrap();
    let core = Core::new(paths.clone()).unwrap();
    assert_eq!(core.servers().len(), 2);
    let marker = crate::storage::version::read(paths.root())
        .unwrap()
        .unwrap();
    assert_eq!(marker.format, crate::storage::version::FORMAT);
}

#[test]
fn a_servers_settings_from_a_newer_raptr_keep_what_this_one_doesnt_know() {
    let (_dir, paths) = copy();
    let file = paths.config("smp");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, format!("later_setting = \"kept\"\n{text}")).unwrap();
    let mut config = crate::storage::store::load(&paths, "smp").unwrap();
    config.name = "Survival 2".into();
    crate::storage::store::save(&paths, &config).unwrap();
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(saved.contains("later_setting = \"kept\""), "{saved}");
    assert!(saved.contains("Survival 2"), "{saved}");
}

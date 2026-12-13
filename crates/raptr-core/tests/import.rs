//! "Import an existing server": a folder or a Pterodactyl-style backup (.tar.gz) is
//! detected, copied in (the original left alone) and installed. The fake recipe
//! stands in for the detected one so nothing is downloaded.

mod common;

use std::path::Path;

use raptr_core::ServerState;
use raptr_core::catalog::detect::Kind;

use common::*;

/// A small Paper server, the way people leave one on disk.
fn paper_server(dir: &Path, port: u16) {
    std::fs::create_dir_all(dir.join("world/region")).unwrap();
    std::fs::create_dir_all(dir.join("plugins")).unwrap();
    std::fs::write(dir.join("paper-1.21.4-232.jar"), "jar").unwrap();
    std::fs::write(dir.join("world/region/r.0.0.mca"), "chunks").unwrap();
    std::fs::write(dir.join("plugins/Essentials.jar"), "plugin").unwrap();
    std::fs::write(
        dir.join("server.properties"),
        format!("server-port={port}\nmotd=Our world\n"),
    )
    .unwrap();
    std::fs::write(dir.join("eula.txt"), "eula=true\n").unwrap();
}

fn import_as_fake(
    core: &raptr_core::Core,
    plan: &raptr_core::server::import::ImportPlan,
) -> String {
    let mut new = plan.new.clone();
    new.recipe = "fake-native".into();
    new.trust_native = true;
    let id = core.create_imported(plan, new).unwrap();
    wait_for(core, ServerState::Offline, &mut Vec::new());
    id
}

#[test]
fn a_folder_is_copied_and_left_alone() {
    let (dir, core) = setup_empty();
    let source = dir.path().join("elsewhere/Survival");
    let port = free_port();
    paper_server(&source, port);

    let plan = core.block_on(core.inspect_import(&source)).unwrap();
    assert_eq!(plan.detected.kind, Kind::Paper);
    assert_eq!(plan.new.recipe, "minecraft-paper");
    assert_eq!(plan.new.version, "1.21.4");
    assert_eq!(plan.new.values["PORT"], port.to_string());
    assert!(plan.new.eula_accepted);
    assert!(plan.staging.is_none());

    let id = import_as_fake(&core, &plan);
    assert_eq!(id, "survival");
    let folder = dir.path().join("servers/survival");
    assert_eq!(
        std::fs::read_to_string(folder.join("world/region/r.0.0.mca")).unwrap(),
        "chunks"
    );
    assert!(folder.join("plugins/Essentials.jar").exists());
    assert!(core.paths().config(&id).is_file());
    let server = core.server(&id).unwrap();
    assert_eq!(server.config.values["PORT"], port.to_string());
    // The original is untouched.
    assert!(source.join("world/region/r.0.0.mca").exists());
    assert!(source.join("paper-1.21.4-232.jar").exists());
}

#[test]
fn a_pterodactyl_backup_is_unpacked_detected_and_cleaned_up() {
    let (dir, core) = setup_empty();
    let source = dir.path().join("files");
    paper_server(&source, free_port());
    // Pterodactyl backups are a .tar.gz of the server's folder contents.
    let archive = dir.path().join("backup-1234.tar.gz");
    {
        let file = std::fs::File::create(&archive).unwrap();
        let gz = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        tar.append_dir_all(".", &source).unwrap();
        tar.into_inner().unwrap().finish().unwrap();
    }

    let plan = core.block_on(core.inspect_import(&archive)).unwrap();
    assert_eq!(plan.detected.kind, Kind::Paper);
    assert_eq!(plan.new.name, "backup-1234");
    let staging = plan.staging.clone().unwrap();
    assert!(staging.exists());

    let id = import_as_fake(&core, &plan);
    assert!(
        dir.path()
            .join("servers")
            .join(&id)
            .join("world/region/r.0.0.mca")
            .exists()
    );
    assert!(!staging.exists(), "the unpacked copy is removed");
    assert!(archive.exists());
}

#[test]
fn a_raptr_export_imports_as_it_is() {
    let (dir, core, id) = setup();
    let archive = dir.path().join("export.zip");
    core.block_on(core.export_server(&id, &archive)).unwrap();
    let (new_id, plan) = core
        .block_on(core.import_path(&archive, None, None, false))
        .unwrap();
    assert!(plan.raptr_export);
    assert_eq!(new_id, "fake-2");
    assert_eq!(core.server(&new_id).unwrap().config.recipe, "fake-native");
}

#[test]
fn nothing_to_import_says_so() {
    let (dir, core) = setup_empty();
    let empty = dir.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    std::fs::write(empty.join("notes.txt"), "x").unwrap();
    let error = core.block_on(core.inspect_import(&empty)).unwrap_err();
    assert!(
        error.to_string().contains("couldn't find a server"),
        "{error}"
    );
}

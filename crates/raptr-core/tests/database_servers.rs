//! A server linked to a database, against the fake server. Database hosts need a
//! container engine, so these cover what happens without one: the server doesn't start,
//! says why, and can start without its databases.

mod common;

use raptr_core::storage::paths::Paths;
use raptr_core::{Core, ServerState};

use common::*;

/// A MariaDB host with one database, linked to the fake server as `luckperms`.
fn link(dir: &std::path::Path) {
    let folder = dir.join("databases");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(
        folder.join("state.json"),
        r#"{
  "hosts": [{"id": "mariadb", "name": "MariaDB", "engine": "mariadb", "version": "11.4",
             "port": 13306, "memory_mb": 512, "volume_mark": "test-never-made",
             "created": "2026-12-12T00:00:00Z"}],
  "databases": [{"id": "mariadb/fake_luckperms", "host": "mariadb",
                 "name": "fake_luckperms", "user": "fake_luckperms",
                 "created": "2026-12-12T00:00:00Z"}],
  "links": [{"database": "mariadb/fake_luckperms", "server": "fake", "label": "luckperms"}]
}"#,
    )
    .unwrap();
}

fn linked_setup(edit: impl Fn(String) -> String) -> (tempfile::TempDir, Core, String) {
    let (dir, core, id) = setup_with_egg(edit);
    drop(core);
    link(dir.path());
    let core = Core::new(Paths::at(dir.path().to_path_buf())).unwrap();
    (dir, core, id)
}

#[test]
fn a_server_whose_database_is_not_there_does_not_start() {
    let (_dir, core, id) = linked_setup(|egg| egg);
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Crashed, &mut console);
    let error = core.server(&id).unwrap().last_error.unwrap();
    assert!(error.starts_with("The luckperms database: "), "{error}");
    assert!(
        console
            .iter()
            .any(|l| l == "Waiting for the luckperms database…"),
        "{console:#?}"
    );
    // Its process never ran.
    assert!(!console.iter().any(|l| l.starts_with("Starting Fake")));
}

#[test]
fn a_server_can_start_without_its_databases() {
    let (_dir, core, id) = linked_setup(|egg| egg);
    let mut console = Vec::new();
    core.start_without_databases(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    assert!(
        console
            .iter()
            .any(|l| l == "Starting without its databases this time."),
        "{console:#?}"
    );
    core.stop(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
}

#[test]
fn a_template_that_needs_a_skipped_database_says_so() {
    let (_dir, core, id) = linked_setup(|egg| {
        egg.replace(
            "server-port: '{{PORT}}'",
            "server-port: '{{PORT}}'\n      db-host: '{{db.luckperms.host}}'",
        )
    });
    let mut console = Vec::new();
    core.start_without_databases(&id).unwrap();
    wait_for(&core, ServerState::Crashed, &mut console);
    let error = core.server(&id).unwrap().last_error.unwrap();
    assert!(error.contains("skips databases"), "{error}");
}

#[test]
fn deleting_a_server_removes_its_links_but_not_its_databases() {
    let (dir, core, id) = linked_setup(|egg| egg);
    core.block_on(core.delete(&id)).unwrap();
    let state: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("databases/state.json")).unwrap())
            .unwrap();
    assert_eq!(state["links"].as_array().unwrap().len(), 0);
    assert_eq!(state["databases"].as_array().unwrap().len(), 1);
    assert_eq!(state["hosts"].as_array().unwrap().len(), 1);
}

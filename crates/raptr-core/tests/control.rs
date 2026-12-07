//! The control API end to end: a Core serving its socket, driven through `Client`.

mod common;

use std::time::{Duration, Instant};

use raptr_core::integrations::control::{Client, ControlError, Server, StartError};
use raptr_core::storage::paths::Paths;
use serde_json::{Value, json};

use common::*;

fn wait_state(client: &mut Client, id: &str, want: &str) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let status = client.server_status(id).unwrap();
        if status["state"] == want {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {want}: {status}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn control_round_trip() {
    let (dir, core) = setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    assert!(matches!(
        Client::connect(&paths),
        Err(ControlError::NotRunning(_))
    ));

    let server = Server::start(&core, None).unwrap();
    // A second owner is refused while the first answers.
    assert!(matches!(
        Server::start(&core, None),
        Err(StartError::AlreadyRunning)
    ));

    let mut client = Client::connect(&paths).unwrap();
    assert_eq!(client.hello["app"], "raptr");
    // Imported eggs are found with the library's.
    let mine = client
        .call("eggs_search", json!({ "query": "fake" }))
        .unwrap();
    let fake = &mine["entries"][0];
    assert_eq!(fake["egg"], "fake", "{mine}");
    assert_eq!(fake["runs"], json!(["native"]));
    assert_eq!(fake["imported"], true);

    // The library is searchable, by words and category.
    let found = client
        .call(
            "eggs_search",
            json!({ "query": "uptime kuma", "category": "apps" }),
        )
        .unwrap();
    let entries = found["entries"].as_array().unwrap();
    assert!(
        entries.iter().any(|e| e["egg"] == "software/uptime-kuma"),
        "{found}"
    );
    assert!(entries.iter().all(|e| e["category"] == "apps"));
    assert!(entries[0]["variables"].as_array().is_some());
    let paper = client
        .call(
            "eggs_search",
            json!({ "query": "paper", "category": "minecraft" }),
        )
        .unwrap();
    assert_eq!(paper["entries"][0]["egg"], "minecraft/paper");
    assert_eq!(paper["entries"][0]["runs"], json!(["native", "container"]));
    let err = client
        .call("eggs_search", json!({ "category": "nope" }))
        .unwrap_err();
    assert!(err.to_string().contains("category"), "{err}");
    let err = client
        .call(
            "create_server",
            json!({ "name": "X", "egg": "nope/nothing" }),
        )
        .unwrap_err();
    assert!(err.to_string().contains("eggs_search"), "{err}");

    // Eggs go out as Pterodactyl JSON, and come back in.
    let exported = client
        .call("egg_export", json!({ "egg": "minecraft/paper" }))
        .unwrap();
    let json_text = exported["json"].as_str().unwrap();
    assert!(json_text.contains("\"PTDL_v2\""));
    let file = dir.path().join("paper.json");
    std::fs::write(&file, json_text.replace("Minecraft: Paper", "Our Paper")).unwrap();
    let imported = client.call("egg_import", json!({ "path": file })).unwrap();
    assert_eq!(imported["egg"], "egg-our-paper", "{imported}");
    let ours = client
        .call("eggs_search", json!({ "query": "our paper" }))
        .unwrap();
    assert_eq!(
        ours["entries"][0]["runs"],
        json!(["native", "container"]),
        "native: came along in x-raptr: {ours}"
    );

    // Bad input is an error, never a crash.
    let err = client.call("start", json!({})).unwrap_err();
    assert!(err.to_string().contains("missing field `id`"), "{err}");
    let err = client.call("no_such_method", json!({})).unwrap_err();
    assert!(matches!(err, ControlError::Remote { code: -32601, .. }));

    let created = client
        .call(
            "create_server",
            json!({ "name": "Fake One", "egg": "fake", "values": { "PORT": free_port() } }),
        )
        .unwrap();
    let id = created["id"].as_str().unwrap().to_string();
    wait_state(&mut client, &id, "stopped");

    // The server got a CLAUDE.md.
    let guide = std::fs::read_to_string(paths.server(&id).join("CLAUDE.md")).unwrap();
    assert!(guide.contains(&format!("Server id: `{id}`")), "{guide}");
    // And an AGENTS.md saying the same, for other coding agents.
    let agents = std::fs::read_to_string(paths.server(&id).join("AGENTS.md")).unwrap();
    assert!(agents.contains(&format!("Server id: `{id}`")), "{agents}");

    client.start(&id).unwrap();
    wait_state(&mut client, &id, "running");
    let before = client.console_tail(&id, 10, None).unwrap().cursor;
    client.send_command(&id, "hello").unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let tail = client.console_tail(&id, 100, Some(before)).unwrap();
        if tail.lines.iter().any(|l| l.text == "echo: hello") {
            break;
        }
        assert!(Instant::now() < deadline, "no echo: {:?}", tail.lines);
        std::thread::sleep(Duration::from_millis(50));
    }
    // The cursor send_command returns is from before the command: its echo comes after.
    let sent = client.send_command(&id, "again").unwrap();
    let since = sent["cursor"].as_u64().unwrap();
    let tail = client.console_tail(&id, 100, Some(since)).unwrap();
    assert!(
        tail.lines.iter().any(|l| l.text == "> again"),
        "{:?}",
        tail.lines
    );

    // Files are confined to the server's folder.
    client
        .call(
            "write_file",
            json!({ "id": id, "path": "notes.txt", "content": "hi" }),
        )
        .unwrap();
    let read = client
        .call("read_file", json!({ "id": id, "path": "notes.txt" }))
        .unwrap();
    assert_eq!(read["content"], "hi");
    assert!(
        client
            .call("read_file", json!({ "id": id, "path": "../../x" }))
            .is_err()
    );
    // Destructive calls need confirm.
    let err = client
        .call("delete_file", json!({ "id": id, "path": "notes.txt" }))
        .unwrap_err();
    assert!(matches!(err, ControlError::Remote { code: -32001, .. }));

    client.stop(&id).unwrap();
    wait_state(&mut client, &id, "stopped");
    let tail = client.console_tail(&id, 100, Some(before)).unwrap();
    assert!(
        tail.lines.iter().any(|l| l.text == "Saving and stopping"),
        "{:?}",
        tail.lines
    );
    let deleted = client
        .call("delete_server", json!({ "id": id, "confirm": true }))
        .unwrap();
    assert_eq!(deleted["deleted"], Value::String(id.clone()));

    drop(server);
    #[cfg(unix)]
    assert!(!paths.root().join("control.sock").exists());
}

/// Only the process that owns the data folder (won the control endpoint) ends a
/// playit agent left behind: a CLI command, or a second app, must not end the agent
/// of the app that runs.
#[test]
fn only_the_owner_touches_the_playit_agent() {
    use raptr_core::Core;

    let (dir, core) = setup_empty();
    drop(core);
    let paths = Paths::at(dir.path().to_path_buf());
    let pid_file = dir.path().join("playit/playitd.pid");
    std::fs::create_dir_all(pid_file.parent().unwrap()).unwrap();
    std::fs::write(&pid_file, std::process::id().to_string()).unwrap();

    let guest = Core::new(paths.clone()).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    guest.shutdown(Duration::ZERO);
    assert!(
        pid_file.exists(),
        "a core that doesn't own the folder ended the agent"
    );
    drop(guest);

    let owner = Core::new(paths).unwrap();
    let _server = Server::start(&owner, None).unwrap();
    assert!(!pid_file.exists());
}

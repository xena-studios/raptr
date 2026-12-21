//! The control API end to end: a Core serving its socket, driven through `Client`.

mod common;

use std::time::{Duration, Instant};

use raptr_core::integrations::control::{
    Claim, Client, ControlError, Guest, HANDOFFS, Server, StartError, claim, claim_with,
};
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
    // A server that isn't there has its own error code (the app shows "Nothing here").
    let missing = client
        .call("server_status", json!({ "id": "no-such-server" }))
        .unwrap_err();
    assert!(
        matches!(missing, ControlError::Remote { code: -32006, .. }),
        "{missing}"
    );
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
    // "Automatic" runs an imported egg in its container; its native block only on
    // purpose, after a yes.
    assert_eq!(
        core.egg_recipe("egg-our-paper", None).unwrap().id,
        "egg-our-paper"
    );
    let native = core
        .egg_recipe("egg-our-paper", Some(raptr_core::BackendKind::Native))
        .unwrap();
    assert!(core.native_egg_warning(&native).is_some());
    assert!(
        core.native_egg_warning(&core.recipe("minecraft-paper").unwrap())
            .is_none()
    );
    // The same egg again keeps its id; a different egg with the same name gets its own.
    let again = client.call("egg_import", json!({ "path": file })).unwrap();
    assert_eq!(again["egg"], "egg-our-paper", "{again}");
    std::fs::write(
        &file,
        json_text
            .replace("Minecraft: Paper", "Our Paper")
            .replace("-jar", "-Devil=1 -jar"),
    )
    .unwrap();
    let other = client.call("egg_import", json!({ "path": file })).unwrap();
    assert_eq!(other["egg"], "egg-our-paper-2", "{other}");
    assert!(core.recipe("egg-our-paper-native").is_some());

    // Bad input is an error, never a crash.
    let err = client.call("start", json!({})).unwrap_err();
    assert!(err.to_string().contains("missing field `id`"), "{err}");
    let err = client.call("no_such_method", json!({})).unwrap_err();
    assert!(matches!(err, ControlError::Remote { code: -32601, .. }));

    // The fake egg runs its own command on this computer: it says what, and waits for
    // a yes (from the app too).
    let port = free_port();
    let err = client
        .call(
            "create_server",
            json!({ "name": "Fake One", "egg": "fake", "values": { "PORT": port } }),
        )
        .unwrap_err();
    assert!(
        matches!(err, ControlError::Remote { code: -32001, .. })
            && err.to_string().contains("raptr-fake-server"),
        "{err}"
    );
    let created = client
        .call(
            "create_server",
            json!({ "name": "Fake One", "egg": "fake", "values": { "PORT": port }, "confirm": true }),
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
/// of the app that runs (nor clears its `tmp/`).
#[test]
fn only_the_owner_touches_the_playit_agent() {
    use raptr_core::Core;

    let (dir, core) = setup_empty();
    drop(core);
    let paths = Paths::at(dir.path().to_path_buf());
    let pid_file = dir.path().join("playit/playitd.pid");
    std::fs::create_dir_all(pid_file.parent().unwrap()).unwrap();
    std::fs::write(&pid_file, std::process::id().to_string()).unwrap();
    // A download in progress, as the owner's `tmp/` holds it.
    let download = paths.temp().join("extract-x");
    std::fs::create_dir_all(&download).unwrap();

    let guest = Core::new(paths.clone()).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    guest.shutdown(Duration::ZERO);
    assert!(
        pid_file.exists(),
        "a core that doesn't own the folder ended the agent"
    );
    assert!(download.exists(), "a guest core cleaned the owner's tmp");
    drop(guest);

    let owner = Core::new(paths.clone()).unwrap();
    let server = Server::start(&owner, None).unwrap();
    assert!(!pid_file.exists());
    assert!(!download.exists());

    // A second owner is refused while the first holds the folder.
    let second = Core::new(paths).unwrap();
    assert!(matches!(
        Server::start(&second, None),
        Err(raptr_core::integrations::control::StartError::AlreadyRunning)
    ));
    drop(server);
}

/// `subscribe`: events arrive on the same connection between replies, numbered console
/// lines line up with console_tail, and the in-process API sees the same events.
#[cfg(unix)]
#[test]
fn subscribers_get_events() {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::os::unix::net::UnixStream;

    let (dir, core, id) = setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let server = Server::start(&core, None).unwrap();
    let mut local = server.events();

    let stream = UnixStream::connect(paths.root().join("control.sock")).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    let mut writer = stream.try_clone().unwrap();
    let mut reader = BufReader::new(stream);
    let mut send = |line: Value| {
        writer.write_all(format!("{line}\n").as_bytes()).unwrap();
    };
    send(json!({"jsonrpc": "2.0", "id": 1, "method": "hello"}));
    send(
        json!({"jsonrpc": "2.0", "id": 2, "method": "subscribe", "params": {"servers": [id], "stats": false}}),
    );
    send(json!({"jsonrpc": "2.0", "id": 3, "method": "start", "params": {"id": id}}));

    let mut replies = 0;
    let mut states = Vec::new();
    let mut console_seqs = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(20);
    while !states.iter().any(|s| s == "running") {
        assert!(Instant::now() < deadline, "no running event: {states:?}");
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let message: Value = serde_json::from_str(&line).unwrap();
        if message.get("id").is_some() {
            replies += 1;
            if message["id"] == 1 {
                assert_eq!(message["result"]["protocol"], 1);
            }
            if message["id"] == 2 {
                assert_eq!(message["result"]["subscribed"], true);
            }
            continue;
        }
        assert_eq!(message["method"], "event");
        let event = &message["params"];
        assert_ne!(event["type"], "stats", "stats were turned off");
        match event["type"].as_str().unwrap() {
            "state" => states.push(event["state"].as_str().unwrap().to_string()),
            "console" => console_seqs.push(event["line"]["seq"].as_u64().unwrap()),
            _ => {}
        }
    }
    assert_eq!(replies, 3);
    assert_eq!(states, ["starting", "running"]);
    assert!(
        console_seqs.windows(2).all(|w| w[1] == w[0] + 1),
        "{console_seqs:?}"
    );

    // The window's in-process stream saw the same changes.
    let mut seen = Vec::new();
    while let Ok(event) = local.try_recv() {
        if let raptr_core::protocol::Event::State { state, .. } = event {
            seen.push(state);
        }
    }
    use raptr_core::protocol::State;
    assert_eq!(seen, [State::Starting, State::Running]);

    // And calls work in-process too.
    let status = core
        .block_on(async { server.call("server_status", json!({ "id": id })).await })
        .unwrap();
    assert_eq!(status["state"], "running");

    // `unsubscribe`: no more events on the connection, even as the server stops.
    send(json!({"jsonrpc": "2.0", "id": 4, "method": "unsubscribe"}));
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let message: Value = serde_json::from_str(&line).unwrap();
        if message["id"] == 4 {
            assert_eq!(message["result"]["subscribed"], false);
            break;
        }
    }
    core.stop(&id).unwrap();
    send(json!({"jsonrpc": "2.0", "id": 5, "method": "server_status", "params": {"id": id}}));
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let message: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(
        message["id"], 5,
        "an event came after unsubscribe: {message}"
    );
}

/// The methods behind the app's server screens: settings, files, schedules, activity,
/// and destructive ones refusing without confirm.
#[test]
fn managing_a_server() {
    let (dir, core, id) = setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _server = Server::start(&core, None).unwrap();
    let mut client = Client::connect(&paths).unwrap();

    // Settings: rename and a toggle, read back.
    let set = client
        .call(
            "server_settings_set",
            json!({ "id": id, "name": "Renamed", "autostart": true, "backup_every_hours": 0 }),
        )
        .unwrap();
    assert_eq!(set["name"], "Renamed");
    assert_eq!(set["autostart"], true);
    assert_eq!(set["backup_every_hours"], Value::Null);
    // How often it backs up is its "Automatic backup" schedule: one, changed in place,
    // and what the Backups tab shows.
    let backup_schedules = |client: &mut Client| {
        client
            .call("schedules_list", json!({ "id": id }))
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["name"] == "Automatic backup")
            .count()
    };
    for hours in [6, 6, 12] {
        let set = client
            .call(
                "server_settings_set",
                json!({ "id": id, "backup_every_hours": hours }),
            )
            .unwrap();
        assert_eq!(set["backup_every_hours"], hours);
        assert_eq!(backup_schedules(&mut client), 1);
        let overview = client
            .call("backups_overview", json!({ "id": id }))
            .unwrap();
        assert_eq!(overview["every_hours"], hours);
        assert!(overview["next"].is_string(), "{overview}");
    }
    let set = client
        .call(
            "server_settings_set",
            json!({ "id": id, "backup_every_hours": 0, "backups_keep": 4 }),
        )
        .unwrap();
    assert_eq!(set["backup_every_hours"], Value::Null);
    assert_eq!(set["backups_keep"], 4);
    assert_eq!(backup_schedules(&mut client), 0);
    let overview = client
        .call("backups_overview", json!({ "id": id }))
        .unwrap();
    assert_eq!(overview["every_hours"], Value::Null);
    assert_eq!(overview["keep"]["last"], 4);
    let got = client.call("server_settings", json!({ "id": id })).unwrap();
    assert_eq!(got["name"], "Renamed");
    let err = client
        .call("server_settings_set", json!({ "id": id, "nope": 1 }))
        .unwrap_err();
    assert!(err.to_string().contains("nope"), "{err}");

    // Files: make, rename, duplicate, trash and restore.
    client
        .call("file_create", json!({ "id": id, "name": "notes.txt" }))
        .unwrap();
    let renamed = client
        .call(
            "file_rename",
            json!({ "id": id, "path": "notes.txt", "name": "readme.txt" }),
        )
        .unwrap();
    assert_eq!(renamed["path"], "readme.txt");
    client
        .call("file_duplicate", json!({ "id": id, "path": "readme.txt" }))
        .unwrap();
    client
        .call(
            "delete_file",
            json!({ "id": id, "path": "readme.txt", "confirm": true }),
        )
        .unwrap();
    let trash = client.call("trash_list", json!({ "id": id })).unwrap();
    let entry = trash[0]["entry"].as_str().unwrap().to_string();
    assert!(
        client
            .call("trash_purge", json!({ "id": id, "entry": entry }))
            .unwrap_err()
            .to_string()
            .contains("confirm")
    );
    let back = client
        .call("trash_restore", json!({ "id": id, "entry": entry }))
        .unwrap();
    assert_eq!(back["path"], "readme.txt");

    // Schedules: add, list, change, delete (with confirm).
    let saved = client
        .call(
            "schedule_save",
            json!({ "id": id, "schedule": {
                "name": "Backups",
                "when": { "type": "every", "minutes": 360 },
                "steps": [{ "type": "backup" }],
            }}),
        )
        .unwrap();
    let sid = saved["id"].as_str().unwrap().to_string();
    assert!(
        saved["status"].as_str().unwrap().contains("6 hours"),
        "{saved}"
    );
    let list = client.call("schedules_list", json!({ "id": id })).unwrap();
    assert!(list.as_array().unwrap().iter().any(|s| s["id"] == sid));
    client
        .call(
            "schedule_set_enabled",
            json!({ "id": id, "schedule": sid, "enabled": false }),
        )
        .unwrap();
    assert!(
        client
            .call("schedule_delete", json!({ "id": id, "schedule": sid }))
            .unwrap_err()
            .to_string()
            .contains("confirm")
    );
    client
        .call(
            "schedule_delete",
            json!({ "id": id, "schedule": sid, "confirm": true }),
        )
        .unwrap();
    let list = client.call("schedules_list", json!({ "id": id })).unwrap();
    assert!(!list.as_array().unwrap().iter().any(|s| s["id"] == sid));
    let bad = client
        .call(
            "schedule_save",
            json!({ "id": id, "schedule": { "name": "", "when": { "type": "every", "minutes": 360 }, "steps": [] } }),
        )
        .unwrap_err();
    assert!(bad.to_string().contains("name"), "{bad}");

    // Activity has what happened, newest first.
    let activity = client
        .call("activity_list", json!({ "id": id, "limit": 50 }))
        .unwrap();
    let texts: Vec<&str> = activity
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["text"].as_str())
        .collect();
    assert!(texts.iter().any(|t| t.contains("Renamed")), "{texts:?}");

    // Network: the port the fake egg uses.
    let net = client.call("network_info", json!({ "id": id })).unwrap();
    assert_eq!(net["playit"]["phase"], "off");
}

#[test]
fn app_settings_round_trip() {
    let (dir, core) = setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let _server = Server::start(&core, None).unwrap();
    let mut client = Client::connect(&paths).unwrap();
    let set = client
        .call(
            "settings_set",
            json!({ "theme": "dark", "theme_style": "high-contrast", "text_size": 18, "webhook_url": "https://example.com/hook" }),
        )
        .unwrap();
    assert_eq!(set["settings"]["theme"], "dark");
    assert_eq!(set["settings"]["theme_style"], "high-contrast");
    assert_eq!(set["settings"]["text_size"], 18);
    // The webhook's address never comes back.
    assert_eq!(set["settings"]["webhook_url"], "(set)");
    assert_eq!(core.settings().text_size, 18);
    for bad in [
        json!({ "theme": "purple" }),
        json!({ "text_size": 40 }),
        json!({ "webhook_url": "http://insecure" }),
        json!({ "container_engine": "nope" }),
    ] {
        assert!(client.call("settings_set", bad.clone()).is_err(), "{bad}");
    }
    let cleared = client
        .call("settings_set", json!({ "webhook_url": "" }))
        .unwrap();
    assert_eq!(cleared["settings"]["webhook_url"], Value::Null);
}

/// The activity log says who did what: an AI tool (through `raptr mcp`) or the person,
/// and the new list filters and summary work over the socket.
#[test]
fn activity_credits_ai_tools_and_filters() {
    let (dir, core, id) = setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _server = Server::start(&core, None).unwrap();
    let mut ai = Client::connect_as(&paths, "mcp").unwrap();
    let mut you = Client::connect(&paths).unwrap();

    ai.start(&id).unwrap();
    wait_state(&mut ai, &id, "running");
    you.stop(&id).unwrap();
    wait_state(&mut you, &id, "stopped");
    you.call(
        "server_settings_set",
        json!({ "id": id, "auto_restart": true, "domain": "Play.Example.com" }),
    )
    .unwrap();

    let all = you.call("activity_list", json!({ "id": id })).unwrap();
    let entries = all.as_array().unwrap();
    let find = |event: &str| {
        entries
            .iter()
            .find(|e| e["event"] == event)
            .unwrap_or_else(|| panic!("no {event}: {all}"))
    };
    assert_eq!(find("start")["actor"], "ai", "{all}");
    assert_eq!(find("stop")["actor"], "you", "{all}");
    let settings = find("settings");
    assert_eq!(
        settings["detail"], "Restart after a crash: off → on",
        "{all}"
    );
    assert_eq!(find("domain")["subject"], "play.example.com", "{all}");

    let power = you
        .call(
            "activity_list",
            json!({ "id": id, "kinds": ["power"], "limit": 1 }),
        )
        .unwrap();
    assert_eq!(power.as_array().unwrap().len(), 1);
    assert_eq!(power[0]["event"], "stop");
    let older = you
        .call(
            "activity_list",
            json!({ "id": id, "kinds": ["power"], "before": power[0]["time"] }),
        )
        .unwrap();
    assert!(
        older
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["event"] != "stop")
    );
    let searched = you
        .call("activity_list", json!({ "id": id, "search": "CRASH" }))
        .unwrap();
    assert_eq!(searched[0]["event"], "settings", "{searched}");
    assert!(
        you.call("activity_list", json!({ "id": id, "kinds": ["nope"] }))
            .is_err()
    );

    let summary = you
        .call("activity_summary", json!({ "id": id, "days": 3 }))
        .unwrap();
    let days = summary["days"].as_array().unwrap();
    assert_eq!(days.len(), 3);
    assert_eq!(days[2]["starts"], 1, "{summary}");
    assert!(
        summary["counts"]["power"].as_u64().unwrap() >= 2,
        "{summary}"
    );

    let info = you.call("network_info", json!({ "id": id })).unwrap();
    assert_eq!(info["domain"], "play.example.com");
    assert_eq!(info["minecraft"], false);

    // A port another app holds isn't free, and a free one is suggested.
    let held = std::net::TcpListener::bind(("0.0.0.0", 0)).unwrap();
    let port = held.local_addr().unwrap().port();
    let check = you
        .call(
            "port_check",
            json!({ "id": id, "port": port, "key": "PORT" }),
        )
        .unwrap();
    assert_eq!(check["free"], false, "{check}");
    assert_eq!(check["used_by"], "another app");
    assert!(check["suggestion"].as_u64().unwrap() > u64::from(port));
    let err = you
        .call("server_list_ping", json!({ "id": id }))
        .unwrap_err();
    assert!(err.to_string().contains("Minecraft Java"), "{err}");
}

/// Methods that can run code here or open a server up need `"confirm": true` from an
/// AI tool, but not from the app. Errors show paths from the data folder.
#[test]
fn ai_tools_must_ask_before_risky_methods() {
    let (dir, core, id) = setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _server = Server::start(&core, None).unwrap();
    let mut ai = Client::connect_as(&paths, "mcp").unwrap();
    let mut you = Client::connect(&paths).unwrap();
    let missing = dir.path().join("no-such-egg.json");
    let params = json!({ "path": missing.display().to_string() });

    let err = ai.call("egg_import", params.clone()).unwrap_err();
    assert!(
        matches!(err, ControlError::Remote { code: -32001, .. }),
        "{err}"
    );
    let mut confirmed = params.clone();
    confirmed["confirm"] = json!(true);
    let err = ai.call("egg_import", confirmed).unwrap_err();
    assert!(
        !matches!(err, ControlError::Remote { code: -32001, .. }),
        "{err}"
    );
    let err = you.call("egg_import", params).unwrap_err();
    assert!(
        !matches!(err, ControlError::Remote { code: -32001, .. }),
        "{err}"
    );

    let err = you
        .call("read_file", json!({ "id": id, "path": "missing.txt" }))
        .unwrap_err()
        .to_string();
    let shown = std::path::Path::new("servers")
        .join("fake")
        .join("missing.txt");
    assert!(err.contains(&shown.display().to_string()), "{err}");
    assert!(!err.contains(&dir.path().display().to_string()), "{err}");
}

/// A data folder whose path is too long for a socket still gets one, in a private
/// folder named for it, and clients find it there.
#[cfg(unix)]
#[test]
fn a_long_data_folder_still_gets_a_socket() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir
        .path()
        .join("a-data-folder-whose-path-is-much-too-long-for-a-unix-socket")
        .join("because-macos-only-allows-104-bytes-and-linux-108");
    std::fs::create_dir_all(&root).unwrap();
    let paths = Paths::at(root.clone());
    let core = raptr_core::Core::new(paths.clone()).unwrap();
    assert!(matches!(
        Client::connect(&paths),
        Err(ControlError::NotRunning(_))
    ));
    let server = Server::start(&core, None).unwrap();
    assert!(!root.join("control.sock").exists());
    let mut client = Client::connect(&paths).unwrap();
    assert_eq!(client.hello["app"], "raptr");
    assert!(client.call("list_servers", json!({})).is_ok());
    // Found the same way by another client.
    assert!(Client::connect(&Paths::at(root.clone())).is_ok());
    assert!(matches!(
        Server::start(&core, None),
        Err(StartError::AlreadyRunning)
    ));
    drop(client);
    drop(server);
}

/// AI tools ask before files that run or change how the server starts, before op and
/// deop, and before commands that hand out powers; everyday writes and commands don't.
#[test]
fn ai_tools_ask_before_what_hands_out_control() {
    let (dir, core, id) = setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let _server = Server::start(&core, None).unwrap();
    let mut ai = Client::connect_as(&paths, "mcp").unwrap();
    let mut you = Client::connect(&paths).unwrap();
    let asks = |e: ControlError| matches!(e, ControlError::Remote { code: -32001, .. });

    for path in ["user_jvm_args.txt", "unix_args.txt", "start.sh", "run.BAT"] {
        let write = json!({ "id": id, "path": path, "content": "-javaagent:x.jar" });
        assert!(
            asks(ai.call("write_file", write.clone()).unwrap_err()),
            "{path}"
        );
        // The app writes them as before.
        you.call("write_file", write.clone()).unwrap();
        let mut confirmed = write;
        confirmed["confirm"] = json!(true);
        ai.call("write_file", confirmed).unwrap();
    }
    ai.call(
        "write_file",
        json!({ "id": id, "path": "server.properties", "content": "motd=hi" }),
    )
    .unwrap();

    for command in [
        "op Steve",
        "/deop Steve",
        "lp user Steve permission set *",
        "minecraft:op Alex",
    ] {
        let send = json!({ "id": id, "command": command });
        assert!(
            asks(ai.call("send_command", send).unwrap_err()),
            "{command}"
        );
    }
    // An everyday command isn't asked about (it fails here only because the fake
    // server isn't running).
    let err = ai
        .call("send_command", json!({ "id": id, "command": "say hi" }))
        .unwrap_err();
    assert!(!asks(err));
}

/// A guest engine (another app's `raptr serve --guest marble`) hands its servers over when
/// the Raptr app opens: they stop and save, are noted, the guest lets go of the folder,
/// and the next owner starts them again.
#[test]
fn a_guest_engine_hands_its_servers_over() {
    let (dir, core, id) = setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let (told, handed) = std::sync::mpsc::channel();
    let guest = Server::start_guest(
        &core,
        Guest {
            name: "marble".into(),
            on_handoff: std::sync::Arc::new(move || {
                let _ = told.send(());
            }),
        },
    )
    .unwrap();
    let mut client = Client::connect(&paths).unwrap();
    assert_eq!(client.hello["guest"], "marble");
    assert_eq!(client.hello["window"], false);
    client.call("start", json!({ "id": id })).unwrap();
    wait_state(&mut client, &id, "running");
    drop(client);

    // The guest lets go once told (`raptr serve` exits; here the test drops it).
    let release = std::thread::spawn(move || {
        handed.recv_timeout(Duration::from_secs(60)).unwrap();
        drop(guest);
    });
    let resume = Client::take_over_from_guest(&paths).unwrap().unwrap();
    release.join().unwrap();
    assert_eq!(resume, vec![id.clone()]);
    assert!(
        !core.server(&id).unwrap().state.can_stop(),
        "it stopped to save"
    );
    assert!(matches!(
        Client::connect(&paths),
        Err(ControlError::NotRunning(_))
    ));

    // The app owns the folder now, and starts what the guest ran.
    let app = raptr_core::Core::new(paths.clone()).unwrap();
    let _server = Server::start(&app, None).unwrap();
    app.start_autostart_servers();
    let mut client = Client::connect(&paths).unwrap();
    assert!(client.hello["guest"].is_null());
    wait_state(&mut client, &id, "running");
    app.shutdown(Duration::from_secs(20));
}

/// Only a guest steps aside: an engine the person runs (`raptr serve`, the app) refuses,
/// and taking over finds nothing to take.
#[test]
fn other_engines_never_hand_over() {
    let (dir, core) = setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let _server = Server::start(&core, None).unwrap();
    let mut client = Client::connect(&paths).unwrap();
    assert!(client.hello["guest"].is_null());
    match client.call("handoff", json!({})) {
        Err(ControlError::Remote { message, .. }) => {
            assert!(message.contains("isn't a guest"), "{message}")
        }
        other => panic!("handoff should be refused: {other:?}"),
    }
    assert_eq!(Client::take_over_from_guest(&paths).unwrap(), None);
    // Still serving.
    assert!(Client::connect(&paths).is_ok());
}

/// A guest engine on `paths`, as Marble starts it (`raptr serve --guest marble`): it lets go
/// of the folder when it hands over, as `raptr serve` exits then.
fn start_guest(paths: &Paths) -> raptr_core::Core {
    let core = raptr_core::Core::new(paths.clone()).unwrap();
    let slot: std::sync::Arc<std::sync::Mutex<Option<Server>>> = Default::default();
    let release = slot.clone();
    let server = Server::start_guest(
        &core,
        Guest {
            name: "marble".into(),
            on_handoff: std::sync::Arc::new(move || {
                let release = release.clone();
                std::thread::spawn(move || drop(release.lock().unwrap().take()));
            }),
        },
    )
    .unwrap();
    *slot.lock().unwrap() = Some(server);
    core
}

/// The race packaged QA found: the app took the folder over from Marble's guest, and Marble
/// started its guest again before the app owned it. The app asks that one to hand over
/// too, and owns the folder (it used to stay on "Raptr is still starting").
#[test]
fn a_guest_started_again_during_a_take_over_hands_over_too() {
    let (dir, _core) = setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let mut guests = vec![start_guest(&paths)];
    let app = raptr_core::Core::new(paths.clone()).unwrap();
    let claimed = claim_with(&app, None, |paths| {
        let taken = Client::take_over_from_guest(paths);
        // Marble saw its engine go and nobody else answer yet: it starts one again.
        if guests.len() == 1 {
            guests.push(start_guest(paths));
        }
        taken
    })
    .unwrap();
    assert_eq!(guests.len(), 2);
    let Claim::Owner(_server) = claimed else {
        panic!("the app should own the folder: {claimed:?}");
    };
    let client = Client::connect(&paths).unwrap();
    assert!(client.hello["guest"].is_null(), "{}", client.hello);
}

/// A guest its app keeps starting again isn't taken over forever: after [`HANDOFFS`] the
/// app is its client, and works through it.
#[test]
fn a_guest_that_keeps_coming_back_gets_the_app_as_a_client() {
    let (dir, _core) = setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let mut guests = vec![start_guest(&paths)];
    let app = raptr_core::Core::new(paths.clone()).unwrap();
    let mut asked = 0;
    let claimed = claim_with(&app, None, |paths| {
        asked += 1;
        let taken = Client::take_over_from_guest(paths);
        guests.push(start_guest(paths));
        taken
    })
    .unwrap();
    assert_eq!(asked, HANDOFFS);
    match claimed {
        Claim::Client(hello) => assert_eq!(hello["guest"], "marble"),
        other => panic!("the app should be a client: {other:?}"),
    }
    let mut client = Client::connect(&paths).unwrap();
    assert_eq!(client.list_servers().unwrap(), json!([]));
}

/// An engine the person runs (`raptr serve`) isn't asked to hand over: the app is its
/// client, where it used to say "already running" and quit.
#[test]
fn the_app_is_a_client_of_an_engine_the_person_runs() {
    let (dir, core) = setup_empty();
    let paths = Paths::at(dir.path().to_path_buf());
    let _serve = Server::start(&core, None).unwrap();
    let app = raptr_core::Core::new(paths.clone()).unwrap();
    match claim(&app, None).unwrap() {
        Claim::Client(hello) => {
            assert!(hello["guest"].is_null());
            assert_eq!(hello["window"], false);
        }
        other => panic!("the app should be a client: {other:?}"),
    }
}

/// The Modrinth pack a server was made from is in its status, for apps that hand the same
/// pack to players (Marble's invite links). A pack from a file has no Modrinth version, so
/// it isn't there.
#[test]
fn a_servers_modrinth_pack_is_in_its_status() {
    let (dir, core, id) = setup();
    let paths = Paths::at(dir.path().to_path_buf());
    let pack = raptr_core::minecraft::modpack::ModpackRef {
        project_id: "P7dR8mSH".into(),
        version_id: "aBcD1234".into(),
        title: "Friends Pack".into(),
        version_number: "1.4.2".into(),
        file: None,
    };
    let mut config = core.server(&id).unwrap().config;
    config.modpack = Some(pack.clone());
    raptr_core::storage::store::save(&paths, &config).unwrap();
    drop(core);

    let core = raptr_core::Core::new(paths.clone()).unwrap();
    let _server = Server::start(&core, None).unwrap();
    let mut client = Client::connect(&paths).unwrap();
    assert_eq!(
        client.server_status(&id).unwrap()["modpack"],
        json!({
            "project_id": "P7dR8mSH",
            "version_id": "aBcD1234",
            "title": "Friends Pack",
            "version_number": "1.4.2",
        })
    );

    let mut config = core.server(&id).unwrap().config;
    config.modpack = Some(raptr_core::minecraft::modpack::ModpackRef {
        file: Some("file-abc.mrpack".into()),
        ..pack
    });
    raptr_core::storage::store::save(&paths, &config).unwrap();
    drop(_server);
    drop(core);
    let core = raptr_core::Core::new(paths.clone()).unwrap();
    let _server = Server::start(&core, None).unwrap();
    let mut client = Client::connect(&paths).unwrap();
    assert!(client.server_status(&id).unwrap()["modpack"].is_null());
}

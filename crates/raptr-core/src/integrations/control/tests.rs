use super::console::*;
use super::*;

#[test]
fn console_ring_pages_and_counts_misses() {
    let c = Consoles::default();
    for i in 0..(CONSOLE_KEEP + 10) {
        c.push("s", "server", format!("line {i}"));
    }
    let dir = std::env::temp_dir();
    let paths = Paths::at(dir);
    let all = c.tail(&paths, "s", 5, None);
    assert_eq!(all.lines.len(), 5);
    assert_eq!(all.cursor, (CONSOLE_KEEP + 10) as u64);
    let newer = c.tail(&paths, "s", 3, Some(5));
    assert_eq!(newer.missed, Some(5));
    assert!(newer.more);
    assert_eq!(newer.lines[0].seq, 11);
    let none = c.tail(&paths, "s", 3, Some((CONSOLE_KEEP + 10) as u64));
    assert!(none.lines.is_empty());
    assert_eq!(none.cursor, (CONSOLE_KEEP + 10) as u64);
}

#[test]
fn a_deleted_servers_console_is_dropped() {
    let consoles = std::sync::Arc::new(Consoles::default());
    let (events, _) = tokio::sync::broadcast::channel(16);
    let tap = event_tap(&consoles, events);
    let line = crate::ConsoleLine {
        source: crate::LineSource::Stdout,
        text: "hello".into(),
    };
    tap(&crate::Event::Console {
        id: "s".into(),
        line,
    });
    assert_eq!(consoles.cursor("s"), 1);
    tap(&crate::Event::ServerDeleted { id: "s".into() });
    assert_eq!(consoles.cursor("s"), 0);
    assert!(consoles.servers.lock().unwrap().get("s").is_none());
}

#[test]
fn conflicts_have_their_own_code() {
    let conflict = RpcError::from(crate::Error::Conflict("It changed.".into()));
    assert_eq!(conflict.code, RpcError::CONFLICT);
    let failed = RpcError::from(crate::Error::InvalidState("No.".into()));
    assert_eq!(failed.code, RpcError::FAILED);
}

#[test]
fn long_lines_are_cut_on_a_char_boundary() {
    let c = Consoles::default();
    c.push("s", "server", "é".repeat(MAX_CONSOLE_LINE));
    let servers = c.servers.lock().unwrap();
    assert!(servers["s"].lines[0].2.len() <= MAX_CONSOLE_LINE + 3);
}

/// Each egg's pages are what its `features:` lists, as far as Raptr can do them for its
/// game; an egg that lists none (from Pterodactyl) gets what its game has.
#[test]
fn features_follow_the_egg() {
    use crate::catalog::library;
    use crate::protocol::Feature::{Players, Properties, Tuning, Worlds};
    let of = |id: &str| super::methods::features(&library::recipe(id).unwrap());
    for id in [
        "minecraft/paper",
        "minecraft/spigot",
        "minecraft/fabric",
        "minecraft/vanilla",
    ] {
        assert_eq!(of(id), [Players, Worlds, Properties, Tuning], "{id}");
    }
    assert_eq!(of("minecraft/bedrock"), [Players, Worlds, Properties]);
    assert_eq!(of("minecraft/nukkit"), [Properties]);
    for id in [
        "minecraft/velocity",
        "minecraft/bungeecord",
        "minecraft/geyser",
        "steam/valheim",
        "standalone/terraria",
        "software/grafana",
    ] {
        assert!(of(id).is_empty(), "{id}: {:?}", of(id));
    }
    // The built-in (native) ones read the same list.
    for native in library::natives() {
        let java = native.game.ends_with("Java Edition") && native.eula.is_some();
        let f = super::methods::features(native);
        assert_eq!(f.contains(&Tuning), java, "{}", native.id);
    }

    // From Pterodactyl, listing none: worked out from the game.
    let mut paper = library::recipe("minecraft/paper").unwrap();
    paper.features.clear();
    assert_eq!(
        super::methods::features(&paper),
        [Players, Worlds, Properties, Tuning]
    );
    // Listing what the game can't have: left out.
    let mut valheim = library::recipe("steam/valheim").unwrap();
    valheim.features = vec![Players, Worlds, Properties, Tuning];
    assert_eq!(super::methods::features(&valheim), [Properties]);
}

/// Any game's config files show, with the keys Raptr writes and the settings they
/// come from.
#[test]
fn config_files_name_their_settings() {
    use crate::catalog::library;
    let rust = super::methods::config_files(&library::recipe("steam/rust").unwrap());
    let cfg = rust
        .iter()
        .find(|f| f.path == "server/rust/cfg/server.cfg")
        .unwrap();
    assert_eq!(cfg.format, "file");
    let hostname = cfg
        .managed
        .iter()
        .find(|k| k.key == "server.hostname")
        .unwrap();
    assert!(hostname.setting.is_some(), "{hostname:?}");
    // Minecraft's too.
    let paper = super::methods::config_files(&library::recipe("minecraft/paper").unwrap());
    assert!(paper.iter().any(|f| f.path == "server.properties"));
}

/// AI tools' read_file shows linked databases' passwords as ‹password hidden›, and
/// write_file puts them back; the app sees and saves the file as it is.
#[test]
fn ai_tools_read_files_with_database_passwords_hidden() {
    use crate::databases::{dumps::password_key, secrets};
    use crate::storage::activity::Actor;
    let (_dir, core) = crate::databases::plugins::tests::core_with_link(&["luckperms"]);
    secrets::set(
        core.paths(),
        &password_key("mariadb/s_luckperms"),
        "LpPass123",
    )
    .unwrap();
    std::fs::write(
        core.paths().server("s").join("config.yml"),
        "password: 'LpPass123'\n",
    )
    .unwrap();
    let ctx = Ctx {
        core: core.clone(),
        consoles: Arc::new(Consoles::default()),
        events: broadcast::channel(4).0,
        token: None,
        on_show: None,
        uploads: Default::default(),
        link: crate::integrations::link::Link::new(&core, super::Remote(std::sync::Weak::new())),
    };
    let read = |actor| {
        core.block_on(call_as(
            &ctx,
            &Caller::Owner,
            actor,
            "read_file",
            &json!({ "id": "s", "path": "config.yml" }),
        ))
        .unwrap()["content"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(read(Actor::Ai), "password: '‹password hidden›'\n");
    assert_eq!(read(Actor::You), "password: 'LpPass123'\n");
    core.block_on(call_as(
        &ctx,
        &Caller::Owner,
        Actor::Ai,
        "write_file",
        &json!({ "id": "s", "path": "config.yml", "content": "# hi\npassword: '‹password hidden›'\n" }),
    ))
    .unwrap();
    assert_eq!(read(Actor::You), "# hi\npassword: 'LpPass123'\n");
}

/// AI tools must ask before letting more computers reach a database host; closing it
/// never needs asking, and every address over the internet needs its own yes.
#[test]
fn ai_tools_ask_before_opening_a_database_host() {
    use crate::storage::activity::Actor;
    let (_dir, core) = crate::databases::plugins::tests::core_with_link(&[]);
    core.inner
        .dbs
        .modify(&core.inner.paths, |s| {
            s.hosts.push(crate::databases::DbHost {
                ..crate::databases::DbHost::test()
            });
            Ok(())
        })
        .unwrap();
    let ctx = Ctx {
        core: core.clone(),
        consoles: Arc::new(Consoles::default()),
        events: broadcast::channel(4).0,
        token: None,
        on_show: None,
        uploads: Default::default(),
        link: crate::integrations::link::Link::new(&core, super::Remote(std::sync::Weak::new())),
    };
    let call = |actor, params: Value| {
        core.block_on(call_as(
            &ctx,
            &Caller::Owner,
            actor,
            "db_host_reach_set",
            &params,
        ))
    };
    let lan = json!({ "id": "mariadb", "mode": "lan", "allow": [{ "address": "192.168.1.0/24" }] });
    let e = call(Actor::Ai, lan.clone()).unwrap_err();
    assert_eq!(e.code, RpcError::NEEDS_CONFIRM, "{}", e.message);
    let mut confirmed = lan.clone();
    confirmed["confirm"] = json!(true);
    let saved = call(Actor::Ai, confirmed).unwrap();
    assert_eq!(saved["reach"]["mode"], "lan");
    assert!(saved["reach"]["port"].as_u64().unwrap() >= 33306);
    assert_eq!(saved["reach"]["require_tls"], true);
    // Raptr listens only while the host runs.
    assert_eq!(saved["reach"]["listening"], false);
    assert!(saved["reach"]["has_ca"].as_bool().unwrap());
    // The same again, or less, needs no asking.
    assert!(call(Actor::Ai, lan).is_ok());
    let one = json!({ "id": "mariadb", "mode": "lan", "allow": [{ "address": "192.168.1.7" }] });
    assert!(call(Actor::Ai, one).is_ok());
    assert!(call(Actor::Ai, json!({ "id": "mariadb", "mode": "off" })).is_ok());
    // The app needn't confirm; everyone over the internet needs saying so, whoever asks.
    let everyone =
        json!({ "id": "mariadb", "mode": "internet", "allow": [{ "address": "0.0.0.0/0" }] });
    let e = call(Actor::You, everyone.clone()).unwrap_err();
    assert!(
        e.message.contains("a large part of the internet"),
        "{}",
        e.message
    );
    let ca = core
        .block_on(call_as(
            &ctx,
            &Caller::Owner,
            Actor::You,
            "db_host_ca",
            &json!({ "id": "mariadb" }),
        ))
        .unwrap();
    assert!(
        ca["pem"]
            .as_str()
            .unwrap()
            .starts_with("-----BEGIN CERTIFICATE-----")
    );
    assert_eq!(ca["file_name"], "raptr-mariadb-ca.pem");
    let view = core
        .block_on(call_as(
            &ctx,
            &Caller::Owner,
            Actor::Ai,
            "db_host_reach",
            &json!({ "id": "mariadb" }),
        ))
        .unwrap();
    assert_eq!(view["mode"], "off");
    assert_eq!(view["allow"][0]["address"], "192.168.1.7");
    assert!(
        view["recent"][0]["text"]
            .as_str()
            .unwrap()
            .contains("closed")
    );
}

/// AI tools can't pack a file holding a linked database's password (the archive would
/// show it), and must ask before exporting a database; the app needn't.
#[test]
fn ai_tools_ask_before_data_leaves_and_cant_pack_passwords() {
    use crate::databases::{dumps::password_key, secrets};
    use crate::storage::activity::Actor;
    let (_dir, core) = crate::databases::plugins::tests::core_with_link(&["luckperms"]);
    secrets::set(
        core.paths(),
        &password_key("mariadb/s_luckperms"),
        "LpPass123",
    )
    .unwrap();
    std::fs::write(
        core.paths().server("s").join("config.yml"),
        "password: 'LpPass123'\n",
    )
    .unwrap();
    let ctx = Ctx {
        core: core.clone(),
        consoles: Arc::new(Consoles::default()),
        events: broadcast::channel(4).0,
        token: None,
        on_show: None,
        uploads: Default::default(),
        link: crate::integrations::link::Link::new(&core, super::Remote(std::sync::Weak::new())),
    };
    let pack = |actor| {
        core.block_on(call_as(
            &ctx,
            &Caller::Owner,
            actor,
            "files_compress",
            &json!({ "id": "s", "dir": "", "names": ["config.yml"], "format": "zip" }),
        ))
    };
    let e = pack(Actor::Ai).unwrap_err();
    assert!(format!("{e:?}").contains("password"), "{e:?}");
    pack(Actor::You).unwrap();

    let export = |actor, confirm: bool| {
        let e = core
            .block_on(call_as(
                &ctx,
                &Caller::Owner,
                actor,
                "database_export",
                &json!({ "id": "mariadb/nope", "to": "/tmp", "confirm": confirm }),
            ))
            .unwrap_err();
        format!("{e:?}")
    };
    assert!(export(Actor::Ai, false).contains("confirm"));
    // Confirmed, or from the app: on to the export (no such database here).
    assert!(export(Actor::Ai, true).contains("no database"));
    assert!(export(Actor::You, false).contains("no database"));

    // A read-only user's new password cuts off whatever signs in as it: asked first.
    let rotate = |actor, confirm: bool| {
        let e = core
            .block_on(call_as(
                &ctx,
                &Caller::Owner,
                actor,
                "database_reader_rotate",
                &json!({ "id": "mariadb/nope", "confirm": confirm }),
            ))
            .unwrap_err();
        format!("{e:?}")
    };
    assert!(rotate(Actor::Ai, false).contains("confirm"));
    assert!(rotate(Actor::Ai, true).contains("no database"));
    assert!(rotate(Actor::You, false).contains("no database"));
}

#[cfg(unix)]
#[test]
fn long_data_folders_get_a_short_private_socket_folder() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = tempfile::tempdir().unwrap();
    let long = dir.path().join("x".repeat(120));
    std::fs::create_dir_all(&long).unwrap();
    let paths = Paths::at(long.clone());
    let socket = socket_path(&paths);
    assert!(
        socket.as_os_str().len() <= MAX_SOCKET_PATH,
        "{}",
        socket.display()
    );
    assert!(!socket.starts_with(&long));
    // The same for every client, and different for another data folder.
    assert_eq!(socket_path(&Paths::at(long.clone())), socket);
    let other = dir.path().join("y".repeat(120));
    std::fs::create_dir_all(&other).unwrap();
    assert_ne!(socket_path(&Paths::at(other)), socket);
    // In $XDG_RUNTIME_DIR when there is one, else /tmp.
    let runtime = tempfile::tempdir().unwrap();
    assert!(short_socket_dir(&long, Some(runtime.path())).starts_with(runtime.path()));
    assert!(short_socket_dir(&long, None).starts_with("/tmp"));
    // Its folder is made for this user alone; one made by someone else is refused.
    let folder = short_socket_dir(&long, Some(runtime.path()));
    let socket = folder.join(SOCKET_FILE);
    socket_folder(&paths, &socket).unwrap();
    let mode = std::fs::metadata(&folder).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0);
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o777)).unwrap();
    assert!(socket_folder(&paths, &socket).is_err());
    // A short data folder keeps its socket inside.
    let short = Paths::at(dir.path().to_path_buf());
    assert_eq!(socket_path(&short), dir.path().join(SOCKET_FILE));
}

#[test]
fn the_owner_may_call_everything_and_others_only_what_they_hold() {
    for m in proto::METHODS {
        assert!(authorize(&Caller::Owner, m.name).is_ok(), "{}", m.name);
    }
    let viewer = Caller::Granted(vec![
        proto::Permission::Status,
        proto::Permission::ConsoleRead,
    ]);
    assert!(authorize(&viewer, "list_servers").is_ok());
    assert!(authorize(&viewer, "console_tail").is_ok());
    let refused = authorize(&viewer, "delete_server").unwrap_err();
    assert_eq!(refused.code, RpcError::FORBIDDEN);
    assert!(refused.message.contains("delete"), "{}", refused.message);
    assert!(authorize(&viewer, "file_upload_begin").is_err());
    assert!(authorize(&viewer, "machine_add").is_err());
    // A method not in the table is refused, for everyone: nothing runs unchecked.
    assert_eq!(
        authorize(&viewer, "no_such_method").unwrap_err().code,
        RpcError::NO_METHOD
    );
    assert!(authorize(&Caller::Owner, "no_such_method").is_err());
    // What reaches outside a server's folder, or decides what code comes in, is admin.
    let operator = Caller::Granted(vec![
        proto::Permission::FilesRead,
        proto::Permission::FilesWrite,
        proto::Permission::Settings,
    ]);
    for method in [
        "files_import",
        "files_export",
        "blueprint_dev",
        "blueprint_trust",
    ] {
        assert!(authorize(&operator, method).is_err(), "{method}");
    }
}

#[test]
fn callers_see_only_the_events_they_may() {
    let console = proto::Event::Console {
        id: "smp".into(),
        line: proto::ConsoleLine {
            seq: 1,
            source: "server".into(),
            text: "hi".into(),
        },
    };
    let state = proto::Event::ServersChanged;
    assert!(Caller::Owner.may_see(&console) && Caller::Owner.may_see(&state));
    let status_only = Caller::Granted(vec![proto::Permission::Status]);
    assert!(
        !status_only.may_see(&console),
        "console lines need console.read"
    );
    assert!(status_only.may_see(&state));
    let reader = Caller::Granted(vec![
        proto::Permission::Status,
        proto::Permission::ConsoleRead,
    ]);
    assert!(reader.may_see(&console));
}

fn cloud(perms: &[&str]) -> Caller {
    Caller::Link(LinkCaller {
        user: "usr_1".into(),
        org: "org_1".into(),
        device: "dev_1".into(),
        perms: Perms::from_names(&perms.iter().map(|p| p.to_string()).collect::<Vec<_>>()),
    })
}

/// Raptr Cloud callers: `["*"]` passes every method but the `local_only` ones, which
/// mean "this computer" and are never a remote caller's; other perms map onto the
/// permission check.
#[test]
fn cloud_callers_get_their_perms_and_never_local_only_methods() {
    let owner = cloud(&["*"]);
    assert!(!owner.is_local() && !owner.is_owner());
    for m in proto::METHODS {
        let allowed = authorize(&owner, m.name);
        if m.local_only {
            let refused = allowed.unwrap_err();
            assert_eq!(refused.code, RpcError::FORBIDDEN, "{}", m.name);
            assert!(
                refused.message.contains("Raptr Cloud"),
                "{}",
                refused.message
            );
        } else {
            assert!(allowed.is_ok(), "{}", m.name);
        }
    }
    for method in [
        "link_start",
        "unlink",
        "machine_add",
        "open_path",
        "files_import",
    ] {
        assert!(authorize(&owner, method).is_err(), "{method}");
    }
    let viewer = cloud(&["status", "console.read", "not.a.permission"]);
    assert_eq!(
        viewer,
        Caller::Link(LinkCaller {
            user: "usr_1".into(),
            org: "org_1".into(),
            device: "dev_1".into(),
            perms: Perms::Only(vec![
                proto::Permission::Status,
                proto::Permission::ConsoleRead
            ]),
        })
    );
    assert!(authorize(&viewer, "list_servers").is_ok());
    assert!(authorize(&viewer, "console_tail").is_ok());
    assert_eq!(
        authorize(&viewer, "start").unwrap_err().code,
        RpcError::FORBIDDEN
    );
    assert!(!cloud(&[]).allows(proto::Permission::Status));
    assert!(Perms::from_names(&[]).is_empty());
    assert_eq!(viewer.key(), "link:usr_1:dev_1");
}

#[test]
fn cloud_callers_dont_see_this_computers_own_events() {
    let owner = cloud(&["*"]);
    assert!(owner.may_see(&proto::Event::ServersChanged));
    for private in [
        proto::Event::MachinesChanged,
        proto::Event::MachineOutput {
            machine: "box".into(),
            line: "x".into(),
        },
        proto::Event::LinkChanged,
    ] {
        assert!(!owner.may_see(&private), "{private:?}");
        assert!(Caller::Owner.may_see(&private));
    }
    let console = proto::Event::Console {
        id: "smp".into(),
        line: proto::ConsoleLine {
            seq: 1,
            source: "server".into(),
            text: "hi".into(),
        },
    };
    assert!(!cloud(&["status"]).may_see(&console));
    assert!(cloud(&["status", "console.read"]).may_see(&console));
}

/// A Cloud caller can't change whether (or how) the machine is reachable through Cloud,
/// and what it does is credited to it in the activity log.
#[test]
fn cloud_callers_cant_change_cloud_settings_and_are_credited() {
    use crate::storage::activity::Actor;
    let dir = tempfile::tempdir().unwrap();
    let core = Core::new(Paths::at(dir.path().to_path_buf())).unwrap();
    let ctx = Ctx {
        core: core.clone(),
        consoles: Arc::new(Consoles::default()),
        events: broadcast::channel(4).0,
        token: None,
        on_show: None,
        uploads: Default::default(),
        link: crate::integrations::link::Link::new(&core, super::Remote(std::sync::Weak::new())),
    };
    let actor = Actor::cloud("Ada", "Ada's Mac");
    let set = |caller: &Caller, params: Value| {
        core.block_on(call_as(
            &ctx,
            caller,
            actor.clone(),
            "settings_set",
            &params,
        ))
    };
    let refused = set(&cloud(&["*"]), json!({ "cloud_allow_unencrypted": true })).unwrap_err();
    assert_eq!(refused.code, RpcError::FORBIDDEN);
    assert!(set(&cloud(&["*"]), json!({ "cloud_link": false })).is_err());
    assert!(set(&cloud(&["*"]), json!({ "text_size": 18 })).is_ok());
    assert!(!core.settings().cloud_allow_unencrypted);
    set(&Caller::Owner, json!({ "cloud_allow_unencrypted": true })).unwrap();
    assert!(core.settings().cloud_allow_unencrypted);

    assert_eq!(actor.word(), "cloud");
    assert_eq!(
        actor.by().as_deref(),
        Some("Ada via Raptr Cloud (Ada's Mac)")
    );
    let entry = core.block_on(crate::storage::activity::acting_as(actor.clone(), async {
        crate::storage::activity::Event::new(crate::storage::activity::Kind::Power, "Started")
            .into_entry()
    }));
    assert_eq!(entry.actor.as_deref(), Some("cloud"));
    assert_eq!(entry.by.as_deref(), Some("Ada via Raptr Cloud (Ada's Mac)"));
    assert_eq!(
        Actor::cloud(" ", "").by().as_deref(),
        Some("Someone via Raptr Cloud")
    );
}

#[test]
fn only_the_owner_imports_from_any_path() {
    use crate::storage::activity::Actor;
    let dir = tempfile::tempdir().unwrap();
    let core = Core::new(Paths::at(dir.path().to_path_buf())).unwrap();
    let ctx = Ctx {
        core: core.clone(),
        consoles: Arc::new(Consoles::default()),
        events: broadcast::channel(4).0,
        token: None,
        on_show: None,
        uploads: Default::default(),
        link: crate::integrations::link::Link::new(&core, super::Remote(std::sync::Weak::new())),
    };
    let elsewhere = dir.path().join("elsewhere.json");
    std::fs::write(&elsewhere, "{}").unwrap();
    let admin = Caller::Granted(vec![proto::Permission::Admin]);
    for method in ["import_server", "egg_import"] {
        let refused = core
            .block_on(call_as(
                &ctx,
                &admin,
                Actor::You,
                method,
                &json!({ "path": elsewhere.display().to_string(), "confirm": true }),
            ))
            .unwrap_err();
        assert_eq!(
            refused.code,
            RpcError::FORBIDDEN,
            "{method}: {}",
            refused.message
        );
    }
    // A staged upload is fine (it fails later, for being no egg, not for its path).
    let uploads = crate::storage::files::upload::Uploads::default();
    let (up, staged) = uploads
        .begin_staged(core.paths(), &admin.key(), "egg.json", 2)
        .unwrap();
    uploads.chunk(&admin.key(), &up, 0, b"{}").unwrap();
    let sha = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(b"{}"));
    uploads.end(core.paths(), &admin.key(), &up, &sha).unwrap();
    let r = core.block_on(call_as(
        &ctx,
        &admin,
        Actor::You,
        "egg_import",
        &json!({ "path": staged.display().to_string(), "confirm": true }),
    ));
    assert_ne!(r.err().map(|e| e.code), Some(RpcError::FORBIDDEN));
    // And an upload begun by one caller isn't another's.
    let owner_ctx_upload = core
        .block_on(call_as(
            &ctx,
            &admin,
            Actor::You,
            "staging_upload_begin",
            &json!({ "name": "a.zip", "size": 1 }),
        ))
        .unwrap();
    let id = owner_ctx_upload["upload"].as_str().unwrap().to_string();
    let other = Caller::Granted(vec![proto::Permission::FilesWrite]);
    let r = core.block_on(call_as(
        &ctx,
        &other,
        Actor::You,
        "file_upload_chunk",
        &json!({ "upload": id, "offset": 0, "data": "QQ==" }),
    ));
    assert!(r.is_err());
}

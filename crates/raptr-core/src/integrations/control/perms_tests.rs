//! Team permissions (decision 0011, step 3): link tokens' `perms`, roles, grants by server
//! and by group, protected servers, reasons, and what listing and events show.

use std::cell::RefCell;
use std::collections::HashMap;

use serde_json::{Value, json};

use super::*;
use crate::protocol::Permission as P;

/// The machine-wide permissions each role's tokens carry (the contract's table).
const OPERATOR: &[&str] = &[
    "status",
    "console.read",
    "console.send",
    "power",
    "files.read",
    "files.write",
    "addons",
    "backups",
];
const VIEWER: &[&str] = &["status", "console.read"];

fn role_claim(role: &str) -> Value {
    match role {
        "owner" | "admin" => json!({ "machine": ["*"], "protected": true }),
        "operator" => json!({ "machine": OPERATOR }),
        "viewer" => json!({ "machine": VIEWER }),
        _ => json!({}),
    }
}

fn link(claim: Value) -> Caller {
    Caller::Link(LinkCaller {
        user: "usr_1".into(),
        org: "org_1".into(),
        device: "dev_1".into(),
        name: "Ada".into(),
        role: None,
        perms: Perms::from_claim(&claim).expect("a perms claim"),
    })
}

/// The servers as the engine knows them: id → (group, protected).
struct Servers(RefCell<HashMap<String, (Option<String>, bool)>>);

impl Servers {
    fn new() -> Servers {
        let mut map = HashMap::new();
        map.insert("smp".to_string(), (None, false));
        map.insert("lobby".to_string(), (Some("prod".to_string()), false));
        map.insert("survival".to_string(), (Some("prod".to_string()), true));
        map.insert("vault".to_string(), (None, true));
        Servers(RefCell::new(map))
    }

    fn lookup(&self, id: &str) -> Option<(Option<String>, bool)> {
        self.0.borrow().get(id).cloned()
    }

    fn set_group(&self, id: &str, group: Option<&str>) {
        if let Some(entry) = self.0.borrow_mut().get_mut(id) {
            entry.0 = group.map(str::to_string);
        }
    }

    fn check(&self, caller: &Caller, method: &str, params: Value) -> Result<(), RpcError> {
        authorize(caller, method, &params, &|id| self.lookup(id))
    }

    fn ok(&self, caller: &Caller, method: &str, params: Value) -> bool {
        self.check(caller, method, params).is_ok()
    }
}

/// Whether a method's parameters name a server (`id`).
fn takes_id(m: &proto::Method) -> bool {
    m.params_schema()["properties"].get("id").is_some()
}

/// The methods that need less than `admin` and name no server: their permission is
/// checked anywhere (in some scope). Anything new without an `id` must be added here on
/// purpose, after deciding what it shows.
const NO_SERVER: &[&str] = &[
    "hello",
    "list_servers",
    "eggs_search",
    "versions",
    "egg_export",
    "subscribe",
    "unsubscribe",
    "sftp_host_key",
    "router_info",
    "upnp_mappings",
    "doctor",
    "blueprint_servers",
    "file_upload_chunk",
    "file_upload_end",
    "file_upload_abort",
];

/// The rule "a non-admin method with an `id` acts on that server" holds for every method
/// in the table, so a new one can't slip past the server check.
#[test]
fn every_non_admin_method_names_its_server_or_is_known_not_to() {
    for m in proto::METHODS {
        if m.needs_permission() == P::Admin {
            continue;
        }
        if takes_id(m) {
            assert!(!NO_SERVER.contains(&m.name), "{} takes an id", m.name);
            let id = &m.params_schema()["properties"]["id"];
            let about = id["description"].as_str().unwrap_or("").to_lowercase();
            assert!(
                about.contains("server"),
                "{}'s id isn't a server: {about}",
                m.name
            );
        } else {
            assert!(
                NO_SERVER.contains(&m.name),
                "{} needs {} but names no server: add an `id`, make it admin, or add it to \
                 NO_SERVER after deciding what it shows",
                m.name,
                m.needs_permission().name()
            );
        }
    }
    for name in NO_SERVER {
        assert!(proto::method_named(name).is_some(), "{name}");
    }
}

#[test]
fn the_array_form_still_works() {
    let all = Perms::from_claim(&json!(["*"])).unwrap();
    assert_eq!(all, Perms::all());
    assert!(all.protected && all.machine.contains(&P::Admin));
    assert_eq!(
        all,
        Perms::from_claim(&json!({ "machine": ["*"], "protected": true })).unwrap()
    );
    let some = Perms::from_claim(&json!(["status", "console.read", "not.a.permission"])).unwrap();
    assert_eq!(some, Perms::machine(&[P::Status, P::ConsoleRead]));
    assert!(!some.protected);
    // Bad shapes are refused (the token fails as bad_claims).
    for bad in [
        json!(5),
        json!("*"),
        json!([1]),
        json!([""]),
        json!({ "machine": "status" }),
        json!({ "servers": { "smp": "status" } }),
        json!({ "groups": ["prod"] }),
        json!({ "protected": "yes" }),
    ] {
        assert!(Perms::from_claim(&bad).is_none(), "{bad}");
    }
}

#[test]
fn unknown_names_are_dropped_and_grants_never_give_admin() {
    let perms = Perms::from_claim(&json!({
        "machine": ["status", "fly"],
        "servers": { "smp": ["power", "admin", "*", "nope"], "empty": ["nope"] },
        "groups": { "prod": ["admin"] },
        "extra": true,
    }))
    .unwrap();
    assert_eq!(perms.machine, [P::Status].into_iter().collect());
    assert_eq!(perms.servers.len(), 1, "{perms:?}");
    assert_eq!(perms.servers["smp"], [P::Power].into_iter().collect());
    assert!(perms.groups.is_empty(), "{perms:?}");
    // Nothing anywhere: such a token is refused.
    for empty in [
        json!([]),
        json!({}),
        json!({ "protected": true }),
        json!({ "servers": { "smp": ["admin"] } }),
        json!({ "machine": ["flying"] }),
    ] {
        assert!(Perms::from_claim(&empty).unwrap().is_empty(), "{empty}");
    }
    assert!(
        !Perms::from_claim(&json!({ "groups": { "prod": ["status"] } }))
            .unwrap()
            .is_empty()
    );
    let servers = Servers::new();
    let granted_admin = link(json!({ "machine": ["status"], "servers": { "smp": ["admin"] } }));
    assert!(!servers.ok(&granted_admin, "create_server", json!({ "id": "smp" })));
    assert!(!servers.ok(&granted_admin, "settings_get", json!({})));
}

/// Each role's tokens on an ordinary server: every method in the table.
#[test]
fn each_roles_machine_perms_decide_every_method() {
    let servers = Servers::new();
    for role in ["owner", "admin", "operator", "viewer", "guest"] {
        let claim = role_claim(role);
        let perms = Perms::from_claim(&claim).unwrap();
        let caller = link(claim);
        for m in proto::METHODS {
            let params = if takes_id(m) {
                json!({ "id": "smp" })
            } else {
                json!({})
            };
            let expected = !m.local_only && perms.machine.contains(&m.needs_permission());
            assert_eq!(
                servers.ok(&caller, m.name, params),
                expected,
                "{role}: {}",
                m.name
            );
        }
    }
    let operator = link(role_claim("operator"));
    for refused in [
        "delete_server",
        "kill",
        "create_server",
        "server_settings_set",
    ] {
        let err = servers
            .check(&operator, refused, json!({ "id": "smp" }))
            .unwrap_err();
        assert_eq!(err.code, RpcError::FORBIDDEN, "{refused}");
    }
    // The owner, at this computer, may do everything.
    for m in proto::METHODS {
        assert!(
            servers.ok(&Caller::Owner, m.name, json!({ "id": "vault" })),
            "{}",
            m.name
        );
    }
    assert_eq!(
        servers
            .check(&operator, "no_such_method", json!({}))
            .unwrap_err()
            .code,
        RpcError::NO_METHOD
    );
}

#[test]
fn grants_by_server() {
    let servers = Servers::new();
    let guest = link(json!({ "servers": { "smp": ["status", "power"] } }));
    // Methods without a server need the permission somewhere.
    assert!(servers.ok(&guest, "list_servers", json!({})));
    assert!(servers.ok(&guest, "doctor", json!({})));
    assert!(servers.ok(&guest, "subscribe", json!({})));
    assert!(!servers.ok(&guest, "file_upload_chunk", json!({})));
    // Only on that server.
    assert!(servers.ok(&guest, "server_status", json!({ "id": "smp" })));
    assert!(servers.ok(&guest, "start", json!({ "id": "smp" })));
    assert!(servers.ok(&guest, "stop", json!({ "id": "smp" })));
    assert!(!servers.ok(&guest, "server_status", json!({ "id": "lobby" })));
    assert!(!servers.ok(&guest, "start", json!({ "id": "lobby" })));
    assert!(!servers.ok(&guest, "kill", json!({ "id": "smp" })));
    assert!(!servers.ok(&guest, "console_tail", json!({ "id": "smp" })));
    assert!(!servers.ok(&guest, "create_server", json!({})));
    // An unknown server: only machine-wide permissions count (and then it isn't found).
    assert!(!servers.ok(&guest, "server_status", json!({ "id": "ghost" })));
    let viewer = link(role_claim("viewer"));
    assert!(servers.ok(&viewer, "server_status", json!({ "id": "ghost" })));
    // An empty id is no server: the permission is needed somewhere.
    assert!(servers.ok(&guest, "server_status", json!({ "id": "" })));
}

#[test]
fn grants_by_group_follow_the_server_between_groups() {
    let servers = Servers::new();
    let guest = link(json!({
        "machine": [],
        "groups": { "prod": ["status", "console.read"] },
    }));
    assert!(servers.ok(&guest, "console_tail", json!({ "id": "lobby" })));
    assert!(!servers.ok(&guest, "console_tail", json!({ "id": "smp" })));
    assert!(!servers.ok(&guest, "send_command", json!({ "id": "lobby" })));
    servers.set_group("lobby", Some("dev"));
    assert!(!servers.ok(&guest, "console_tail", json!({ "id": "lobby" })));
    servers.set_group("smp", Some("prod"));
    assert!(servers.ok(&guest, "console_tail", json!({ "id": "smp" })));
    servers.set_group("smp", None);
    assert!(!servers.ok(&guest, "console_tail", json!({ "id": "smp" })));
    // Machine and server grants add up.
    let mixed = link(json!({
        "machine": ["status"],
        "servers": { "smp": ["console.send"] },
        "groups": { "prod": ["files.read"] },
    }));
    assert!(servers.ok(&mixed, "server_status", json!({ "id": "vault" })));
    assert!(servers.ok(&mixed, "send_command", json!({ "id": "smp" })));
    assert!(!servers.ok(&mixed, "send_command", json!({ "id": "vault" })));
    assert!(servers.ok(&mixed, "read_file", json!({ "id": "survival" })));
    assert!(!servers.ok(&mixed, "read_file", json!({ "id": "smp" })));
}

#[test]
fn protected_servers_keep_dangerous_actions_for_owners_and_admins() {
    let servers = Servers::new();
    // Everything but protected: what an operator with every grant would have.
    let strong = link(json!({ "machine": ["*"] }));
    let admin = link(role_claim("admin"));
    let reason = json!("Planned maintenance");
    for method in PROTECTED_ONLY {
        for id in ["vault", "survival"] {
            let params = json!({ "id": id, "reason": reason });
            let err = servers.check(&strong, method, params.clone()).unwrap_err();
            assert_eq!(err.code, RpcError::FORBIDDEN, "{method} on {id}");
            assert!(err.message.contains("protected"), "{}", err.message);
            assert!(servers.ok(&admin, method, params), "{method} on {id}");
        }
        // Not protected: allowed (with a reason, for kill's sake).
        assert!(
            servers.ok(&strong, method, json!({ "id": "smp", "reason": reason })),
            "{method}"
        );
    }
    // A server-scoped grant can't get round it either.
    let granted = link(json!({ "servers": { "vault": ["kill", "delete", "status"] } }));
    assert!(!servers.ok(&granted, "kill", json!({ "id": "vault", "reason": reason })));
    assert!(!servers.ok(&granted, "delete_server", json!({ "id": "vault" })));
    // Locally the owner always may.
    for method in PROTECTED_ONLY {
        assert!(
            servers.ok(&Caller::Owner, method, json!({ "id": "vault" })),
            "{method}"
        );
    }
}

#[test]
fn power_on_a_protected_server_through_cloud_needs_a_reason() {
    let servers = Servers::new();
    let operator = link(role_claim("operator"));
    let admin = link(role_claim("admin"));
    for method in ["start", "start_without_databases", "stop", "restart"] {
        for caller in [&operator, &admin] {
            for missing in [
                json!({ "id": "vault" }),
                json!({ "id": "vault", "reason": "  " }),
            ] {
                let err = servers.check(caller, method, missing).unwrap_err();
                assert_eq!(err.code, RpcError::REASON_REQUIRED, "{method}");
                assert_eq!(
                    err.message,
                    "This server is protected: say why you're doing this."
                );
            }
            assert!(servers.ok(
                caller,
                method,
                json!({ "id": "vault", "reason": "Restarting for the update" })
            ));
            // Unprotected: no reason needed.
            assert!(servers.ok(caller, method, json!({ "id": "smp" })));
        }
        // The owner never needs one.
        assert!(servers.ok(&Caller::Owner, method, json!({ "id": "vault" })));
    }
    let err = servers
        .check(&admin, "kill", json!({ "id": "vault" }))
        .unwrap_err();
    assert_eq!(err.code, RpcError::REASON_REQUIRED);
    assert!(servers.ok(&admin, "kill", json!({ "id": "vault", "reason": "Stuck" })));
    // At most 200 characters.
    let long = "x".repeat(201);
    let err = servers
        .check(&admin, "stop", json!({ "id": "vault", "reason": long }))
        .unwrap_err();
    assert_eq!(err.code, RpcError::INVALID_PARAMS);
    assert_eq!(reason_of(Some(" why ")).unwrap().as_deref(), Some("why"));
    assert_eq!(reason_of(Some("")).unwrap(), None);
    assert!(reason_of(Some(&"é".repeat(200))).is_ok());
}

#[test]
fn events_follow_the_same_scopes() {
    let servers = Servers::new();
    let lookup = |id: &str| servers.lookup(id);
    let console = |id: &str| proto::Event::Console {
        id: id.into(),
        line: proto::ConsoleLine {
            seq: 1,
            source: "server".into(),
            text: "hi".into(),
        },
    };
    let state = |id: &str| proto::Event::Busy {
        id: id.into(),
        busy: None,
    };
    let viewer = link(role_claim("viewer"));
    assert!(viewer.may_see(&console("smp"), &lookup));
    assert!(viewer.may_see(&proto::Event::ServersChanged, &lookup));
    let status_only = link(json!({ "machine": ["status"] }));
    assert!(
        !status_only.may_see(&console("smp"), &lookup),
        "console lines need console.read"
    );
    assert!(status_only.may_see(&state("smp"), &lookup));

    let guest =
        link(json!({ "groups": { "prod": ["status"] }, "servers": { "smp": ["console.read"] } }));
    assert!(guest.may_see(&state("lobby"), &lookup));
    assert!(!guest.may_see(&state("smp"), &lookup));
    assert!(guest.may_see(&console("smp"), &lookup));
    assert!(!guest.may_see(&console("lobby"), &lookup));
    assert!(guest.may_see(&proto::Event::ServersChanged, &lookup));
    assert!(guest.may_see(&proto::Event::ServerDeleted { id: "gone".into() }, &lookup));
    assert!(guest.may_see(&proto::Event::Lagged { missed: 1 }, &lookup));
    servers.set_group("lobby", None);
    assert!(!guest.may_see(&state("lobby"), &lookup));

    // Databases are admin's; this computer's own business is never a Cloud caller's.
    assert!(!viewer.may_see(&proto::Event::DatabasesChanged, &lookup));
    assert!(link(role_claim("admin")).may_see(&proto::Event::DatabasesChanged, &lookup));
    for private in [
        proto::Event::MachinesChanged,
        proto::Event::MachineOutput {
            machine: "box".into(),
            line: "x".into(),
        },
        proto::Event::LinkChanged,
    ] {
        assert!(
            !link(role_claim("owner")).may_see(&private, &lookup),
            "{private:?}"
        );
        assert!(Caller::Owner.may_see(&private, &lookup));
    }
    // A caller holding no status anywhere sees nothing machine-wide.
    let console_only = link(json!({ "servers": { "smp": ["console.read"] } }));
    assert!(!console_only.may_see(&proto::Event::ServersChanged, &lookup));
}

#[test]
fn hello_says_who_the_caller_is() {
    let owner = Caller::Owner.info();
    assert_eq!(owner.kind, proto::CallerKind::Owner);
    assert_eq!(owner.perms.machine, proto::Permission::ALL.to_vec());
    assert!(owner.perms.protected && owner.role.is_none());
    let Caller::Link(mut caller) = link(json!(["*"])) else {
        unreachable!()
    };
    caller.role = Some("admin".into());
    let info = Caller::Link(caller).info();
    assert_eq!(info.kind, proto::CallerKind::Link);
    // Expanded: never "*".
    assert_eq!(info.perms.machine.len(), 13);
    assert_eq!(info.role.as_deref(), Some("admin"));
    assert_eq!(info.name.as_deref(), Some("Ada"));
    let json = serde_json::to_value(&info).unwrap();
    assert_eq!(json["kind"], "link");
    assert!(!json.to_string().contains('*'));
    let guest = link(json!({ "groups": { "prod": ["status", "admin"] } })).info();
    assert_eq!(
        serde_json::to_value(&guest.perms).unwrap(),
        json!({
            "machine": [], "servers": {}, "groups": { "prod": ["status"] }, "protected": false,
        })
    );
}

/// The tools an AI tool is offered through Raptr Cloud: what the caller may call.
#[test]
fn a_callers_tools_are_what_it_may_call() {
    let tools = |claim: Value| -> Vec<&'static str> {
        let info = link(claim).info();
        proto::METHODS
            .iter()
            .filter(|m| m.tool && info.may_call(m))
            .map(|m| m.name)
            .collect()
    };
    let viewer = tools(role_claim("viewer"));
    assert!(viewer.contains(&"list_servers") && viewer.contains(&"console_tail"));
    assert!(viewer.contains(&"activity_export"));
    for not in [
        "start",
        "stop",
        "kill",
        "delete_server",
        "write_file",
        "create_server",
        "db_hosts_list",
    ] {
        assert!(!viewer.contains(&not), "{not}");
    }
    let operator = tools(role_claim("operator"));
    assert!(operator.contains(&"start") && operator.contains(&"write_file"));
    assert!(!operator.contains(&"kill") && !operator.contains(&"create_server"));
    let guest = tools(json!({ "servers": { "smp": ["power"] } }));
    assert!(guest.contains(&"start") && !guest.contains(&"list_servers"));
    let admin = tools(role_claim("admin"));
    assert!(admin.contains(&"create_server") && admin.contains(&"db_hosts_list"));
    assert!(!admin.contains(&"import_server"), "local_only never");
    let owner = Caller::Owner.info();
    assert!(proto::METHODS.iter().all(|m| owner.may_call(m)));
}

/// What list_servers, activity_export and settings changes show and allow, end to end
/// through the control API.
#[test]
fn listing_and_settings_are_scoped() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    for (id, group) in [
        ("smp", None),
        ("lobby", Some("prod")),
        ("hub", Some("prod")),
    ] {
        let mut config: crate::ServerConfig = serde_json::from_value(json!({
            "name": id, "recipe": "nope", "group": group,
        }))
        .unwrap();
        config.id = id.into();
        crate::storage::store::save(&paths, &config).unwrap();
        crate::storage::activity::record(
            &paths,
            id,
            crate::storage::activity::Kind::Power,
            format!("Started {id}"),
        );
    }
    let core = Core::new(paths).unwrap();
    let ctx = Ctx {
        core: core.clone(),
        consoles: Arc::new(console::Consoles::default()),
        events: broadcast::channel(4).0,
        token: None,
        on_show: None,
        uploads: Default::default(),
        link: crate::integrations::link::Link::new(&core, Remote(std::sync::Weak::new())),
    };
    let call = |caller: &Caller, method: &str, params: Value| {
        core.block_on(call_as(
            &ctx,
            caller,
            crate::storage::activity::Actor::cloud("Ada", "Mac", None),
            method,
            &params,
        ))
    };
    let ids = |v: Value| -> Vec<String> {
        let mut ids: Vec<String> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().unwrap().to_string())
            .collect();
        ids.sort();
        ids
    };
    let guest = link(json!({ "groups": { "prod": ["status"] }, "servers": { "smp": ["power"] } }));
    assert_eq!(
        ids(call(&guest, "list_servers", json!({})).unwrap()),
        ["hub", "lobby"]
    );
    let viewer = link(role_claim("viewer"));
    assert_eq!(
        ids(call(&viewer, "list_servers", json!({})).unwrap()),
        ["hub", "lobby", "smp"]
    );
    let listed = call(&Caller::Owner, "list_servers", json!({})).unwrap();
    assert!(
        listed
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["protected"] == false)
    );

    // The activity export: only what the caller may see.
    let export = call(&guest, "activity_export", json!({ "format": "json" })).unwrap();
    let rows: Value = serde_json::from_str(export["content"].as_str().unwrap()).unwrap();
    let mut servers: Vec<&str> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["server"].as_str().unwrap())
        .collect();
    servers.sort();
    assert_eq!(servers, ["hub", "lobby"]);
    assert_eq!(export["count"], 2);
    assert_eq!(export["truncated"], false);
    assert!(
        export["filename"]
            .as_str()
            .unwrap()
            .starts_with("raptr-activity-all-")
    );
    assert_eq!(
        call(
            &guest,
            "activity_export",
            json!({ "id": "smp", "format": "csv" })
        )
        .unwrap_err()
        .code,
        RpcError::FORBIDDEN
    );
    let csv = call(
        &viewer,
        "activity_export",
        json!({ "id": "smp", "format": "csv" }),
    )
    .unwrap();
    let text = csv["content"].as_str().unwrap();
    assert!(
        text.starts_with("time,server,kind,event,text,actor,by,detail,subject\n"),
        "{text}"
    );
    assert!(text.contains(",smp,power,,Started smp,"), "{text}");
    assert!(csv["filename"].as_str().unwrap().ends_with(".csv"));
    let future = call(
        &viewer,
        "activity_export",
        json!({ "format": "json", "since": "2999-01-01T00:00:00Z" }),
    )
    .unwrap();
    assert_eq!(future["count"], 0);
    assert_eq!(future["content"], "[]");

    // Protecting a server, and its group, need admin; other settings need settings there.
    let settings = link(json!({ "machine": ["settings", "status"] }));
    for change in [
        json!({ "id": "smp", "protected": true }),
        json!({ "id": "smp", "group": "prod" }),
    ] {
        let err = call(&settings, "server_settings_set", change).unwrap_err();
        assert_eq!(err.code, RpcError::FORBIDDEN, "{}", err.message);
        assert!(err.message.contains("admin"), "{}", err.message);
    }
    assert!(
        call(
            &settings,
            "server_settings_set",
            json!({ "id": "smp", "autostart": true })
        )
        .is_ok()
    );
    let admin = link(role_claim("admin"));
    let saved = call(
        &admin,
        "server_settings_set",
        json!({ "id": "smp", "protected": true }),
    )
    .unwrap();
    assert_eq!(saved["protected"], true);
    assert!(core.server("smp").unwrap().config.protected);
    let entry = &core.activity("smp", 1)[0];
    assert_eq!(entry.detail.as_deref(), Some("Protected: off → on"));
}

#[test]
fn csv_fields_are_quoted() {
    assert_eq!(manage::csv_field("plain"), "plain");
    assert_eq!(manage::csv_field("a,b"), "\"a,b\"");
    assert_eq!(manage::csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
    assert_eq!(manage::csv_field("two\nlines"), "\"two\nlines\"");
    assert_eq!(manage::csv_field("=cmd()"), "'=cmd()");
    assert_eq!(manage::csv_field("@x,y"), "\"'@x,y\"");
}

/// A data folder from before protected servers loads, unprotected.
#[test]
fn an_old_config_loads_unprotected() {
    let old = "name = \"SMP\"\nrecipe = \"minecraft/paper\"\nversion = \"1.21\"\n";
    let config: crate::ServerConfig = toml::from_str(old).unwrap();
    assert!(!config.protected);
    let saved = crate::storage::store::to_text(&config).unwrap();
    assert!(!saved.contains("protected"), "{saved}");
}

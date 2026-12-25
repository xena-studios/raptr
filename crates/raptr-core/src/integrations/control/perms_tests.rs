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

/// The servers as the engine knows them: id → its access (group, protected, native).
/// All run in containers but `home`, which runs on the computer itself.
struct Servers(RefCell<HashMap<String, Access>>);

impl Servers {
    fn new() -> Servers {
        let mut map = HashMap::new();
        let mut add = |id: &str, group: Option<&str>, protected: bool, native: bool| {
            map.insert(
                id.to_string(),
                Access {
                    group: group.map(str::to_string),
                    protected,
                    native,
                },
            );
        };
        add("smp", None, false, false);
        add("lobby", Some("prod"), false, false);
        add("survival", Some("prod"), true, false);
        add("vault", None, true, false);
        add("home", None, false, true);
        add("home-vault", None, true, true);
        Servers(RefCell::new(map))
    }

    fn lookup(&self, id: &str) -> Option<Access> {
        self.0.borrow().get(id).cloned()
    }

    fn set_group(&self, id: &str, group: Option<&str>) {
        if let Some(entry) = self.0.borrow_mut().get_mut(id) {
            entry.group = group.map(str::to_string);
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
    "blueprint_servers",
    "modpacks_search",
    "modpack_versions",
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
    // A deleted server's group is gone: only machine-wide status, or status on it by
    // its id, hears of it.
    let deleted = |id: &str| proto::Event::ServerDeleted { id: id.into() };
    assert!(!guest.may_see(&deleted("lobby"), &lookup));
    assert!(viewer.may_see(&deleted("gone"), &lookup));
    let one = link(json!({ "servers": { "gone": ["status"], "other": ["status"] } }));
    assert!(one.may_see(&deleted("gone"), &lookup));
    assert!(!one.may_see(&deleted("elsewhere"), &lookup));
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
        guest: None,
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

/// Machine-wide reads (the doctor, the router, its port mappings) say things about the
/// whole computer: they need admin.
#[test]
fn machine_wide_reads_need_admin() {
    let servers = Servers::new();
    let operator = link(role_claim("operator"));
    let admin = link(role_claim("admin"));
    for method in ["doctor", "router_info", "upnp_mappings"] {
        let err = servers.check(&operator, method, json!({})).unwrap_err();
        assert_eq!(err.code, RpcError::FORBIDDEN, "{method}");
        assert!(servers.ok(&admin, method, json!({})), "{method}");
        assert!(servers.ok(&Caller::Owner, method, json!({})), "{method}");
    }
}

/// On a server that runs on the computer itself, changing its files, add-ons or what it
/// runs is running programs as the owner: Raptr Cloud callers need machine-wide admin.
/// In a container, the usual permissions decide.
#[test]
fn native_servers_keep_what_runs_for_admins() {
    let servers = Servers::new();
    let operator = link(role_claim("operator"));
    let settings = link(json!({ "machine": ["status", "settings"] }));
    let admin = link(role_claim("admin"));
    // Every permission but admin, on that one server.
    let granted = link(json!({ "servers": { "home": [
        "status", "power", "files.read", "files.write", "addons", "settings", "backups"
    ] } }));
    let writes = [
        "write_file",
        "delete_file",
        "file_create",
        "file_rename",
        "file_extract",
        "files_pull",
        "files_sftp_import",
        "file_upload_begin",
        "trash_restore",
        "addons_install",
        "addon_update",
        "addon_set_enabled",
        "addon_remove",
        "game_mods_install",
        "workshop_set",
    ];
    for method in writes {
        for caller in [&operator, &granted] {
            let err = servers
                .check(caller, method, json!({ "id": "home" }))
                .unwrap_err();
            assert_eq!(err.code, RpcError::FORBIDDEN, "{method}");
            assert_eq!(err.message, NATIVE_REFUSED, "{method}");
        }
        assert!(
            servers.ok(&operator, method, json!({ "id": "smp" })),
            "{method}"
        );
        assert!(
            servers.ok(&admin, method, json!({ "id": "home" })),
            "{method}"
        );
        assert!(
            servers.ok(&Caller::Owner, method, json!({ "id": "home" })),
            "{method}"
        );
    }
    assert_eq!(
        NATIVE_REFUSED,
        "This server runs directly on its owner's computer, so changing its files, add-ons or \
         settings could run programs there. Only the owner or an admin of the whole machine \
         can. Ask them to make the change, or to set the server up again in a container, \
         which teammates can manage safely."
    );
    for method in [
        "change_version",
        "reinstall",
        "update_server",
        "blueprint_link",
        "blueprint_sync",
        "apply_fix",
    ] {
        let err = servers
            .check(&settings, method, json!({ "id": "home" }))
            .unwrap_err();
        assert_eq!(err.message, NATIVE_REFUSED, "{method}");
        assert!(
            servers.ok(&settings, method, json!({ "id": "smp" })),
            "{method}"
        );
        assert!(
            servers.ok(&admin, method, json!({ "id": "home" })),
            "{method}"
        );
    }
    // Settings values (the start command, flags) and Java change what runs; the rest
    // doesn't.
    for change in [
        json!({ "id": "home", "values": { "MEMORY": "4096" } }),
        json!({ "id": "home", "java": 21 }),
    ] {
        let err = servers
            .check(&settings, "server_settings_set", change.clone())
            .unwrap_err();
        assert_eq!(err.message, NATIVE_REFUSED, "{change}");
        assert!(servers.ok(&admin, "server_settings_set", change));
    }
    for fine in [
        json!({ "id": "home", "autostart": true, "motd": "hi", "name": "Home" }),
        json!({ "id": "home", "values": null }),
        json!({ "id": "smp", "values": { "MEMORY": "4096" }, "java": 21 }),
    ] {
        assert!(
            servers.ok(&settings, "server_settings_set", fine.clone()),
            "{fine}"
        );
    }
    // Reading, power, the console and backups stay as they are.
    for (method, caller) in [
        ("read_file", &operator),
        ("list_files", &operator),
        ("start", &operator),
        ("send_command", &operator),
        ("backup_create", &operator),
        ("world_switch", &settings),
    ] {
        assert!(
            servers.ok(caller, method, json!({ "id": "home" })),
            "{method}"
        );
    }
}

/// The protected-only additions: values, Java and automatic updates, blueprint changes,
/// and what can't be undone (a world reset, deleting a world or a backup). Files keep
/// their usual permission: deleted files go to the trash.
#[test]
fn protected_servers_keep_the_new_destructive_actions() {
    let servers = Servers::new();
    let strong = link(json!({ "machine": ["*"] }));
    let admin = link(role_claim("admin"));
    for method in [
        "world_reset",
        "game_world_delete",
        "backup_delete",
        "blueprint_sync",
        "blueprint_link",
        "blueprint_pin",
        "blueprint_settings",
    ] {
        let err = servers
            .check(&strong, method, json!({ "id": "vault" }))
            .unwrap_err();
        assert!(
            err.message.contains("protected"),
            "{method}: {}",
            err.message
        );
        assert!(
            servers.ok(&admin, method, json!({ "id": "vault" })),
            "{method}"
        );
    }
    for change in [
        json!({ "id": "vault", "values": { "VERSION": "1.20" } }),
        json!({ "id": "vault", "java": 17 }),
        json!({ "id": "vault", "auto_update": true }),
    ] {
        let err = servers
            .check(&strong, "server_settings_set", change.clone())
            .unwrap_err();
        assert!(err.message.contains("protected"), "{change}");
        assert!(servers.ok(&admin, "server_settings_set", change));
    }
    assert!(servers.ok(
        &strong,
        "server_settings_set",
        json!({ "id": "vault", "autostart": true })
    ));
    for method in ["delete_file", "trash_empty", "trash_purge", "file_rename"] {
        assert!(
            servers.ok(&strong, method, json!({ "id": "vault" })),
            "{method}"
        );
    }
    // Both rules on a protected server on the computer itself: an admin may.
    assert!(servers.ok(&admin, "update_server", json!({ "id": "home-vault" })));
}

#[test]
fn trusting_a_linked_blueprint_needs_admin() {
    let params = json!({ "id": "smp", "repo": "owner/repo", "server": "lobby", "trusted": true });
    let settings = link(json!({ "machine": ["status", "settings"] }));
    assert_eq!(
        methods::untrusted_unless_admin(&settings, &params)["trusted"],
        false
    );
    let without = json!({ "id": "smp", "repo": "owner/repo", "server": "lobby" });
    assert_eq!(
        methods::untrusted_unless_admin(&settings, &without)["trusted"],
        false
    );
    for trusted in [link(role_claim("admin")), Caller::Owner] {
        assert_eq!(
            methods::untrusted_unless_admin(&trusted, &params)["trusted"],
            true
        );
    }
}

#[test]
fn only_git_addresses_are_remote_repos() {
    use crate::server::blueprint::is_remote_repo;
    let folder = tempfile::tempdir().unwrap();
    for remote in [
        "https://github.com/owner/repo",
        "http://git.example.com/repo.git",
        "ssh://git@example.com/repo.git",
        "git://example.com/repo",
        "git@github.com:owner/repo.git",
        "owner/repo",
        "github.com/owner/repo",
    ] {
        assert!(is_remote_repo(remote), "{remote}");
    }
    for local in [
        "",
        "/",
        "/etc",
        "~/",
        ".",
        "..",
        folder.path().to_str().unwrap(),
        "file:///etc",
        "FILE:///etc",
        "ext::sh -c touch% /tmp/x",
        "C:\\Users",
        "/no/such/folder",
        "user@-oProxyCommand=x:repo",
        "fd::17",
    ] {
        assert!(!is_remote_repo(local), "{local}");
    }
}

/// A data folder with these servers (JSON configs with an `id`), and a control context
/// for it.
fn engine(configs: &[Value]) -> (tempfile::TempDir, Core, Ctx) {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    for config in configs {
        let mut fields = config.clone();
        let id = fields["id"].as_str().unwrap().to_string();
        fields.as_object_mut().unwrap().remove("id");
        let mut config: crate::ServerConfig = serde_json::from_value(fields).unwrap();
        config.id = id;
        crate::storage::store::save(&paths, &config).unwrap();
        std::fs::create_dir_all(paths.server(&config.id)).unwrap();
    }
    let core = Core::new(paths).unwrap();
    let ctx = Ctx {
        core: core.clone(),
        consoles: Arc::new(console::Consoles::default()),
        events: broadcast::channel(4).0,
        token: None,
        on_show: None,
        guest: None,
        uploads: Default::default(),
        link: crate::integrations::link::Link::new(&core, Remote(std::sync::Weak::new())),
    };
    (dir, core, ctx)
}

fn call_on(ctx: &Ctx, caller: &Caller, method: &str, params: Value) -> Result<Value, RpcError> {
    ctx.core.block_on(call_as(
        ctx,
        caller,
        crate::storage::activity::Actor::cloud("Ada", "Mac", None),
        method,
        &params,
    ))
}

/// Escalations through Raptr Cloud, end to end: a blueprint from a folder on the
/// computer, files on a server that runs on the computer itself, scheduled steps the
/// caller doesn't hold, and what hello says.
#[test]
fn escalations_through_cloud_are_refused() {
    let (dir, core, ctx) = engine(&[
        json!({ "id": "home", "name": "Home", "recipe": "nope" }),
        json!({ "id": "box", "name": "Box", "recipe": "nope", "backend": "docker" }),
        json!({ "id": "vault", "name": "Vault", "recipe": "nope", "backend": "docker",
                "protected": true }),
    ]);
    let status = link(json!({ "machine": ["status"] }));
    let settings = link(json!({ "machine": ["status", "settings"] }));
    let operator = link(role_claim("operator"));
    let admin = link(role_claim("admin"));

    // A blueprint from a folder (or anything not a Git address) reads the computer's
    // files: refused through Cloud, even for admins.
    let secret = dir.path().join("secret");
    std::fs::create_dir_all(&secret).unwrap();
    std::fs::write(secret.join("raptr.toml"), "password = \"hunter2\"\n").unwrap();
    let folder = secret.display().to_string();
    for (method, caller, params) in [
        ("blueprint_servers", &status, json!({ "repo": folder })),
        (
            "blueprint_servers",
            &status,
            json!({ "repo": "/", "path": "etc/hosts" }),
        ),
        (
            "blueprint_servers",
            &admin,
            json!({ "repo": "file:///etc" }),
        ),
        (
            "blueprint_link",
            &settings,
            json!({ "id": "box", "repo": folder, "server": "x", "trusted": true }),
        ),
        (
            "blueprint_create",
            &admin,
            json!({ "repo": folder, "servers": ["x"] }),
        ),
    ] {
        let err = call_on(&ctx, caller, method, params.clone()).unwrap_err();
        assert_eq!(
            err.code,
            RpcError::FORBIDDEN,
            "{method} {params}: {}",
            err.message
        );
        assert!(!err.message.contains("hunter2"), "{}", err.message);
    }
    // At the computer, a folder is fine (this one just isn't a good blueprint), and the
    // error doesn't quote the file.
    let err = call_on(
        &ctx,
        &Caller::Owner,
        "blueprint_servers",
        json!({ "repo": folder }),
    )
    .unwrap_err();
    assert_ne!(err.code, RpcError::FORBIDDEN, "{}", err.message);
    assert!(!err.message.contains("hunter2"), "{}", err.message);

    // Files on a server that runs on the computer itself: admin only. In a container,
    // an operator may.
    let write = |id: &str| json!({ "id": id, "path": "server.properties", "content": "motd=hi\n" });
    let err = call_on(&ctx, &operator, "write_file", write("home")).unwrap_err();
    assert_eq!(err.code, RpcError::FORBIDDEN);
    assert_eq!(err.message, NATIVE_REFUSED);
    call_on(&ctx, &operator, "write_file", write("box")).unwrap();
    call_on(&ctx, &admin, "write_file", write("home")).unwrap();
    let err = call_on(
        &ctx,
        &settings,
        "server_settings_set",
        json!({ "id": "home", "values": { "MEMORY": "8192" } }),
    )
    .unwrap_err();
    assert_eq!(err.message, NATIVE_REFUSED);
    let listed = call_on(&ctx, &status, "list_servers", json!({})).unwrap();
    let native: HashMap<String, bool> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["id"].as_str().unwrap().to_string(),
                s["native"].as_bool().unwrap(),
            )
        })
        .collect();
    assert!(native["home"]);
    assert!(!native["box"]);

    // Schedules: each step needs its own permission, when saved and when run.
    let schedule = |steps: Value| {
        json!({ "id": "box", "schedule": {
            "name": "Nightly", "steps": steps,
            "when": { "type": "daily", "time": "04:00", "days": ["mon"] },
        } })
    };
    for (steps, needs) in [
        (
            json!([{ "type": "command", "text": "op mallory" }]),
            "console.send",
        ),
        (json!([{ "type": "restart" }]), "power"),
        (json!([{ "type": "backup" }]), "backups"),
    ] {
        let err = call_on(&ctx, &settings, "schedule_save", schedule(steps)).unwrap_err();
        assert_eq!(err.code, RpcError::FORBIDDEN, "{}", err.message);
        assert!(err.message.contains(needs), "{}", err.message);
    }
    let wait = json!([{ "type": "wait", "seconds": 5 }]);
    call_on(&ctx, &settings, "schedule_save", schedule(wait)).unwrap();
    // An admin's schedule runs as a schedule; someone who lacks its steps can't run it
    // or turn it on.
    let saved = call_on(
        &ctx,
        &admin,
        "schedule_save",
        schedule(json!([{ "type": "command", "text": "say hi" }, { "type": "stop" }])),
    )
    .unwrap();
    let sid = saved["id"].as_str().unwrap().to_string();
    for (method, extra) in [
        ("schedule_run", json!({})),
        ("schedule_set_enabled", json!({ "enabled": true })),
    ] {
        let mut params = json!({ "id": "box", "schedule": sid });
        params
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let err = call_on(&ctx, &settings, method, params).unwrap_err();
        assert_eq!(err.code, RpcError::FORBIDDEN, "{method}: {}", err.message);
    }
    call_on(
        &ctx,
        &settings,
        "schedule_set_enabled",
        json!({ "id": "box", "schedule": sid, "enabled": false }),
    )
    .unwrap();
    // On a protected server, scheduled power and update steps are for owners and
    // admins: nobody gives a reason when it runs.
    let strong = link(json!({ "machine": ["status", "settings", "power", "console.send"] }));
    let mut protected = schedule(json!([{ "type": "restart" }]));
    protected["id"] = json!("vault");
    let err = call_on(&ctx, &strong, "schedule_save", protected.clone()).unwrap_err();
    assert!(err.message.contains("protected"), "{}", err.message);
    call_on(&ctx, &admin, "schedule_save", protected).unwrap();
    // An update step on a server on the computer itself is admin's, as update_server.
    let mut update = schedule(json!([{ "type": "update_server" }]));
    update["id"] = json!("home");
    let err = call_on(&ctx, &strong, "schedule_save", update).unwrap_err();
    assert_eq!(err.message, NATIVE_REFUSED);

    // hello doesn't tell Cloud callers where the data folder is.
    let hello = call_on(&ctx, &status, "hello", json!({})).unwrap();
    assert_eq!(hello["data_dir"], "");
    let hello = call_on(&ctx, &Caller::Owner, "hello", json!({})).unwrap();
    assert!(!hello["data_dir"].as_str().unwrap().is_empty());
    drop(core);
}

/// Exports, modpack files and shared logs through Raptr Cloud: an export goes to the
/// staging folder and comes back in pieces (never to a path on the machine), a pack file
/// must be one the caller uploaded, and a log preview hides secrets and needs only the
/// console.
#[test]
fn exports_packs_and_logs_through_cloud() {
    let (dir, core, ctx) = engine(&[json!({ "id": "box", "name": "Box", "recipe": "nope",
                                            "backend": "docker" })]);
    let admin = link(role_claim("admin"));
    let viewer = link(role_claim("viewer"));
    std::fs::write(dir.path().join("servers/box/world.dat"), b"world").unwrap();

    // A path on the machine: the owner's only.
    let to = dir.path().join("out.zip").display().to_string();
    let err = call_on(
        &ctx,
        &admin,
        "server_export",
        json!({ "id": "box", "path": to }),
    )
    .unwrap_err();
    assert_eq!(err.code, RpcError::FORBIDDEN, "{}", err.message);
    let err = call_on(&ctx, &viewer, "server_export", json!({ "id": "box" })).unwrap_err();
    assert_eq!(err.code, RpcError::FORBIDDEN, "{}", err.message);
    let job = call_on(&ctx, &admin, "server_export", json!({ "id": "box" })).unwrap()["job"]
        .as_u64()
        .unwrap();
    let done = core.block_on(async {
        loop {
            let t = core
                .transfers("box")
                .into_iter()
                .find(|t| t.job == job)
                .unwrap();
            if t.state != crate::storage::files::transfers::TransferState::Running {
                break t;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    });
    let export = done
        .path
        .clone()
        .unwrap_or_else(|| panic!("{:?}", done.error));
    assert!(
        export.starts_with("staged-") && export.ends_with("/Box.zip"),
        "{export}"
    );
    let piece = call_on(
        &ctx,
        &admin,
        "export_download",
        json!({ "id": "box", "export": export }),
    )
    .unwrap();
    assert_eq!(piece["eof"], true);
    assert!(piece["size"].as_u64().unwrap() > 0);
    let err = call_on(
        &ctx,
        &viewer,
        "export_download",
        json!({ "id": "box", "export": export }),
    )
    .unwrap_err();
    assert_eq!(err.code, RpcError::FORBIDDEN);
    let err = call_on(
        &ctx,
        &admin,
        "export_download",
        json!({ "id": "box", "export": "staged-00/../../servers/box/world.dat" }),
    )
    .unwrap_err();
    assert_ne!(err.code, RpcError::FORBIDDEN);
    assert!(err.message.contains("isn't there"), "{}", err.message);

    // A pack file from Cloud is one uploaded to the staging folder, never any path.
    let pack = dir.path().join("pack.mrpack").display().to_string();
    for method in ["modpack_plan", "modpack_create"] {
        let err = call_on(&ctx, &admin, method, json!({ "name": "P", "path": pack })).unwrap_err();
        assert_eq!(err.code, RpcError::FORBIDDEN, "{method}: {}", err.message);
    }

    // The log: secrets hidden, for anyone who can read the console; nothing is sent
    // without a preview.
    std::fs::create_dir_all(dir.path().join("servers/box/logs")).unwrap();
    std::fs::write(
        dir.path().join("servers/box/logs/latest.log"),
        "Done (3.1s)!\nrcon.password=hunter2\nSteve[/203.0.113.9:5000] logged in\n",
    )
    .unwrap();
    let preview = call_on(&ctx, &viewer, "share_log_preview", json!({ "id": "box" })).unwrap();
    let text = preview["text"].as_str().unwrap();
    assert!(text.starts_with("Done (3.1s)!"), "{text}");
    assert!(
        !text.contains("hunter2") && !text.contains("203.0.113.9"),
        "{text}"
    );
    assert_eq!(preview["source"], "logs/latest.log");
    assert_eq!(preview["lines"], 3);
    let err = call_on(
        &ctx,
        &viewer,
        "share_log",
        json!({ "id": "box", "preview": "nope" }),
    )
    .unwrap_err();
    assert!(err.message.contains("expired"), "{}", err.message);
    let guest = link(json!({ "servers": { "box": ["status"] } }));
    let err = call_on(&ctx, &guest, "share_log_preview", json!({ "id": "box" })).unwrap_err();
    assert_eq!(err.code, RpcError::FORBIDDEN);
}

/// The machine's sign-ins read private repos for its admins, and for the servers that
/// already follow one; nobody else gets at them, nor at the sign-in itself.
#[test]
fn private_repos_need_an_admin_first() {
    let blueprint = json!({ "repo": "https://127.0.0.1:9/a/b", "server": "x" });
    let (_dir, _core, ctx) = engine(&[
        json!({ "id": "box", "name": "Box", "recipe": "nope", "backend": "docker",
                "blueprint": blueprint }),
        json!({ "id": "other", "name": "Other", "recipe": "nope", "backend": "docker" }),
    ]);
    let code = |caller: &Caller, method: &str, params: Value| {
        call_on(&ctx, caller, method, params).unwrap_err().code
    };
    let followed = json!({ "repo": "https://127.0.0.1:9/a/b" });
    let unknown = json!({ "repo": "https://127.0.0.1:9/a/c" });
    let viewer = link(role_claim("viewer"));
    let only_other = link(json!({ "servers": { "other": ["status", "settings"] } }));

    // Nothing answers there, so an allowed look fails for another reason.
    assert_ne!(
        code(&viewer, "blueprint_servers", followed.clone()),
        RpcError::FORBIDDEN
    );
    assert_eq!(
        code(&viewer, "blueprint_servers", unknown.clone()),
        RpcError::FORBIDDEN
    );
    // A server they can't see following it doesn't count.
    assert_eq!(
        code(&only_other, "blueprint_servers", followed),
        RpcError::FORBIDDEN
    );
    let params = json!({ "id": "other", "repo": "https://127.0.0.1:9/a/c", "server": "x" });
    assert_eq!(
        code(&only_other, "blueprint_link", params),
        RpcError::FORBIDDEN
    );
    let admin = link(role_claim("admin"));
    assert_ne!(
        code(&admin, "blueprint_servers", unknown),
        RpcError::FORBIDDEN
    );

    // The sign-in itself is for admins, and its token never comes back in an error.
    for method in ["github_status", "github_connect", "github_disconnect"] {
        assert_eq!(code(&viewer, method, json!({})), RpcError::FORBIDDEN);
    }
    let e = call_on(
        &ctx,
        &admin,
        "github_connect",
        json!({ "access_token": ["ghp_secret"] }),
    )
    .unwrap_err();
    assert!(!e.message.contains("ghp_secret"), "{}", e.message);
    let status = call_on(&ctx, &admin, "github_status", json!({})).unwrap();
    assert_eq!(status["connected"], false);
}

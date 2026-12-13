use super::*;

#[test]
fn method_names_are_unique() {
    let mut names: Vec<&str> = METHODS.iter().map(|m| m.name).collect();
    names.sort_unstable();
    let count = names.len();
    names.dedup();
    assert_eq!(names.len(), count);
}

/// AI tools read these schemas: every parameter is described, unknown ones are refused,
/// and only destructive methods (and all of them) take `confirm`, which must be true;
/// methods AI tools must ask about first take it too.
#[test]
fn tool_schemas_are_complete() {
    for m in METHODS {
        let schema = m.params_schema();
        assert_eq!(schema["type"], "object", "{}", m.name);
        assert_eq!(schema["additionalProperties"], false, "{}", m.name);
        let properties = schema["properties"]
            .as_object()
            .cloned()
            .unwrap_or_default();
        for (name, property) in &properties {
            assert!(
                property["description"]
                    .as_str()
                    .is_some_and(|d| !d.is_empty()),
                "{}.{name} has no description",
                m.name
            );
        }
        let confirm = properties.get("confirm");
        assert_eq!(
            confirm.is_some(),
            m.destructive || m.ask_first || m.asks_sometimes,
            "{}",
            m.name
        );
        if m.destructive {
            assert_eq!(confirm.unwrap()["const"], true, "{}", m.name);
        }
        assert!(!m.description.is_empty());
        let _ = m.result_schema();
    }
}

#[test]
fn schemas_are_self_contained() {
    for m in METHODS {
        for schema in [m.params_schema(), m.result_schema()] {
            let text = schema.to_string();
            assert!(!text.contains("\"$ref\""), "{} has a $ref", m.name);
        }
    }
}

#[test]
fn params_read_like_the_docs_say() {
    let create: CreateServer = serde_json::from_value(serde_json::json!({
        "name": "smp", "egg": "minecraft/paper", "values": { "MEMORY": 4096, "WHITELIST": true },
        "backend": "docker"
    }))
    .unwrap();
    assert_eq!(create.values["MEMORY"], "4096");
    assert_eq!(create.values["WHITELIST"], "true");
    assert_eq!(create.runtime, Some(Runtime::Container));
    let typo = serde_json::from_value::<ServerId>(serde_json::json!({ "id": "a", "ids": 1 }));
    assert!(typo.is_err(), "unknown fields are refused");
    let action: PlayerAction = serde_json::from_value(
        serde_json::json!({ "id": "a", "action": "whitelist_add", "player": "Alex" }),
    )
    .unwrap();
    assert_eq!(action.action, PlayerActionKind::WhitelistAdd);
}

/// `web/packages/protocol/src/protocol.json` is the protocol for TypeScript (the client is
/// generated from it): `RAPTR_WRITE_PROTOCOL=1 cargo test -p raptr-core protocol`
/// rewrites it.
#[test]
fn the_published_protocol_is_current() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/packages/protocol/src/protocol.json");
    let mut current = serde_json::to_string_pretty(&document()).unwrap();
    current.push('\n');
    if std::env::var_os("RAPTR_WRITE_PROTOCOL").is_some() {
        std::fs::write(&path, &current).unwrap();
    }
    let saved = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        saved == current,
        "web/packages/protocol/src/protocol.json is out of date: run RAPTR_WRITE_PROTOCOL=1 cargo test -p raptr-core protocol"
    );
}

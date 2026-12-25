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

/// The first sentence of a description, for a table cell.
fn first_sentence(text: &str) -> String {
    let mut from = 0;
    while let Some(i) = text[from..].find(". ").map(|i| i + from) {
        let before = &text[..i];
        if !["e.g", "i.e", "etc", "vs"]
            .iter()
            .any(|a| before.ends_with(a))
        {
            return text[..=i].replace('|', "\\|");
        }
        from = i + 2;
    }
    text.replace('|', "\\|")
}

/// Replaces what's between `<!-- generated: name … -->` and `<!-- end: name -->`.
fn fill(doc: &str, name: &str, body: &str) -> String {
    let start = format!("<!-- generated: {name}");
    let end = format!("<!-- end: {name} -->");
    let s = doc
        .find(&start)
        .unwrap_or_else(|| panic!("no {start} marker"));
    let s = s + doc[s..].find("-->").expect("marker closes") + 3;
    let e = doc.find(&end).unwrap_or_else(|| panic!("no {end} marker"));
    format!("{}\n{body}{}", &doc[..s], &doc[e..])
}

/// The AI tools page lists every MCP tool and every one that asks first, from
/// [`METHODS`]: `RAPTR_WRITE_PROTOCOL=1 cargo test -p raptr-core protocol` rewrites it.
#[test]
fn the_ai_tools_page_lists_every_tool() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/apps/site/src/content/docs/docs/ai-tools.md");
    let saved = std::fs::read_to_string(&path).unwrap();
    let tools: Vec<&Method> = METHODS.iter().filter(|m| m.tool).collect();
    let names = |pick: fn(&Method) -> bool| {
        tools
            .iter()
            .filter(|m| pick(m))
            .map(|m| format!("`{}`", m.name))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let asks = format!(
        "- **Deletes or replaces something:** {}.\n- **Can run code on this computer, open a \
         server to the internet or send data away:** {}.\n",
        names(|m| m.destructive),
        names(|m| m.ask_first),
    );
    let mut groups = String::from("| Group | What's in it | Tools |\n|---|---|---|\n");
    for group in ToolGroup::ALL {
        let count = tools.iter().filter(|m| m.tool_group() == group).count();
        groups += &format!("| `{}` | {} | {count} |\n", group.name(), group.about());
    }
    let mut table =
        String::from("| Tool | Group | What it does | Asks you first |\n|---|---|---|---|\n");
    for m in &tools {
        let asks = if m.destructive || m.ask_first {
            "yes"
        } else {
            ""
        };
        table += &format!(
            "| `{}` | {} | {} | {asks} |\n",
            m.name,
            m.tool_group().name(),
            first_sentence(m.description)
        );
    }
    let current = fill(
        &fill(&fill(&saved, "asks-first", &asks), "tool-groups", &groups),
        "tools",
        &table,
    );
    if std::env::var_os("RAPTR_WRITE_PROTOCOL").is_some() {
        std::fs::write(&path, &current).unwrap();
        return;
    }
    assert!(
        saved == current,
        "ai-tools.md's tool list is out of date: run RAPTR_WRITE_PROTOCOL=1 cargo test -p raptr-core protocol"
    );
}

#[test]
fn first_sentences_skip_abbreviations() {
    assert_eq!(
        first_sentence("Search (e.g. paper). Then more."),
        "Search (e.g. paper)."
    );
    assert_eq!(first_sentence("One | two"), "One \\| two");
}

/// Every method says what it needs (decision 0005) and whether it needs this computer,
/// and both are published for the app.
#[test]
fn every_method_has_a_permission_and_says_if_its_local_only() {
    let doc = document();
    for m in METHODS {
        assert!(m.permission.is_some(), "{} has no permission", m.name);
        let published = &doc["methods"][m.name];
        assert!(published["permission"].is_string(), "{}", m.name);
        assert!(published["localOnly"].is_boolean(), "{}", m.name);
    }
    let local: Vec<&str> = METHODS
        .iter()
        .filter(|m| m.local_only)
        .map(|m| m.name)
        .collect();
    for name in [
        "open_path",
        "ask_ai",
        "ai_tool_setup",
        "files_import",
        "files_export",
        "import_server",
        "egg_import",
        "machine_add",
    ] {
        assert!(local.contains(&name), "{name} should be local_only");
    }
    for name in [
        "list_servers",
        "start",
        "file_upload_begin",
        "file_download",
    ] {
        assert!(!local.contains(&name), "{name} works on any machine");
    }
    // Destructive methods never need less than their kind of change.
    for m in METHODS.iter().filter(|m| m.destructive) {
        assert_ne!(m.permission, Some(Permission::Status), "{}", m.name);
    }
    let names: Vec<&str> = Permission::ALL.iter().map(|p| p.name()).collect();
    assert_eq!(
        serde_json::to_value(Permission::ALL).unwrap(),
        serde_json::json!(names)
    );
}

/// The connection takes `token` out of every call's parameters (it's how one signs in to
/// the engine), so a method that used it would never get it.
#[test]
fn no_method_uses_the_connections_token() {
    for m in METHODS.iter().filter(|m| m.name != "hello") {
        assert!(
            m.params_schema()["properties"].get("token").is_none(),
            "{} takes \"token\"",
            m.name
        );
    }
}

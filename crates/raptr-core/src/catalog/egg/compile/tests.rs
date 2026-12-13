use super::*;

const PAPER_EGG: &str = r##"{
    "meta": {"version": "PTDL_v2"},
    "name": "Paper",
    "description": "High performance Spigot fork.\nMore text.",
    "features": ["eula", "java_version"],
    "docker_images": {"Java 21": "ghcr.io/pterodactyl/yolks:java_21", "Java 17": "ghcr.io/pterodactyl/yolks:java_17@sha256:abc"},
    "startup": "java -Xms128M -XX:MaxRAMPercentage=95.0 -jar {{SERVER_JARFILE}}",
    "config": {
        "files": "{\"server.properties\":{\"parser\":\"properties\",\"find\":{\"server-ip\":\"0.0.0.0\",\"server-port\":\"{{server.build.default.port}}\",\"query.port\":\"{{server.build.default.port}}\"}},\"config.yml\":{\"parser\":\"yaml\",\"find\":{\"a\":\"b\",\"servers.*.address\":{\"regex:x\":\"y\"}}}}",
        "startup": "{\"done\":\")! For help, type \"}",
        "logs": "{}",
        "stop": "stop"
    },
    "scripts": {"installation": {"script": "#!/bin/ash\necho hi", "container": "ghcr.io/pterodactyl/installers:alpine", "entrypoint": "ash"}},
    "x-raptr": {"arch": ["x86_64"], "install": {"timeout": "1h30m"}},
    "variables": [
        {"name": "Server Jar File", "description": "The jar", "env_variable": "SERVER_JARFILE", "default_value": "server.jar", "user_viewable": true, "user_editable": true, "rules": "required|regex:/^([\\w\\d._-]+)(\\.jar)$/", "field_type": "text"},
        {"name": "Build Number", "description": "", "env_variable": "BUILD_NUMBER", "default_value": "latest", "user_viewable": true, "user_editable": true, "rules": "required|string|regex:/^(latest|[0-9]+)$/|max:20", "field_type": "text"},
        {"name": "Players", "description": "", "env_variable": "MAX_PLAYERS", "default_value": "20", "user_viewable": false, "user_editable": false, "rules": "required|integer|between:1,500", "field_type": "text"},
        {"name": "Stats", "description": "", "env_variable": "BSTATS", "default_value": "false", "user_viewable": true, "user_editable": true, "rules": "required|string|in:true,false", "field_type": "text"},
        {"name": "Token", "description": "", "env_variable": "TOKEN", "default_value": "", "user_viewable": true, "user_editable": true, "rules": "required|string", "field_type": "text"},
        {"name": "Query port", "description": "", "env_variable": "QUERY_PORT", "default_value": "27016", "user_viewable": true, "user_editable": true, "rules": "required|integer", "field_type": "text"}
    ]
}"##;

fn var<'a>(recipe: &'a Recipe, key: &str) -> &'a Variable {
    recipe.variables.iter().find(|v| v.key == key).unwrap()
}

#[test]
fn converts_a_paper_egg() {
    let recipe = convert(PAPER_EGG).unwrap();
    assert_eq!(recipe.id, "egg-paper");
    let docker = recipe.docker.as_ref().unwrap();
    assert_eq!(docker.image, "ghcr.io/pterodactyl/yolks:java_21");
    // Pinned images keep their digest (Docker pulls them by it).
    assert_eq!(
        docker.choices[1].image,
        "ghcr.io/pterodactyl/yolks:java_17@sha256:abc"
    );
    assert_eq!(recipe.backends, [BackendKind::Docker]);
    assert_eq!(recipe.description, "High performance Spigot fork.");
    assert_eq!(recipe.startup.done_any, [")! For help, type "]);
    assert!(recipe.eula.is_some());
    assert_eq!(recipe.arch, ["amd64"]);
    assert_eq!(recipe.game, "Minecraft: Java Edition");
    let props = &recipe.config_files[0];
    assert_eq!(props.set["server-port"], "{{PORT}}");
    assert_eq!(props.set["server-ip"], "0.0.0.0");
    assert_eq!(recipe.config_files[1].format, ConfigFormat::Yaml);
    let egg = recipe.egg.as_ref().unwrap();
    assert_eq!(egg.skipped, ["config.yml: servers.*.address"]);
    let install = egg.install.as_ref().unwrap();
    assert_eq!(install.entrypoint, "ash");
    assert_eq!(install.timeout_secs, Some(5400));
    let players = var(&recipe, "MAX_PLAYERS");
    assert_eq!(
        (players.kind, players.min, players.max, players.hidden),
        (VariableKind::Int, Some(1), Some(500), true)
    );
    assert!(recipe.is_done_line("[INFO] Done (1.2s)! For help, type \"help\""));

    // Rules: a regex with `|` inside, dropdowns, required, ports.
    let build = var(&recipe, "BUILD_NUMBER");
    assert!(build.check("latest").is_ok() && build.check("123").is_ok());
    assert!(build.check("abc").is_err());
    assert_eq!(build.max_len, Some(20));
    assert!(var(&recipe, "SERVER_JARFILE").check("x.zip").is_err());
    assert_eq!(var(&recipe, "BSTATS").options, ["true", "false"]);
    assert!(var(&recipe, "BSTATS").check("maybe").is_err());
    let token = var(&recipe, "TOKEN");
    assert!(token.required && !token.advanced && token.check("").is_err());
    assert_eq!(var(&recipe, "QUERY_PORT").kind, VariableKind::Port);
    let image = var(&recipe, IMAGE_VARIABLE);
    assert_eq!(image.label, "Java version");
    assert!(image.advanced);
    // The picked image is used.
    let mut values = recipe.default_values();
    assert_eq!(
        recipe.docker_image(&values, None).unwrap(),
        "ghcr.io/pterodactyl/yolks:java_21"
    );
    values.insert(IMAGE_VARIABLE.into(), "Java 17".into());
    assert_eq!(
        recipe.docker_image(&values, None).unwrap(),
        "ghcr.io/pterodactyl/yolks:java_17@sha256:abc"
    );
    // Without a ready line it would count as running after a few seconds.
    assert_eq!(recipe.ready_fallback(), None);
    // Java servers get save hooks for backups even without settings.
    let backup = recipe.backup.as_ref().unwrap();
    assert_eq!(backup.pause, ["save-off", "save-all flush"]);
}

#[test]
fn done_lines_can_be_patterns() {
    let egg = r#"{"name": "TS", "docker_images": {"a": "a:1"}, "startup": "./ts3server",
        "config": {"startup": "{\"done\": [\"regex:VirtualServerBase.*listening on\"]}", "stop": "^C"}}"#;
    let recipe = convert(egg).unwrap();
    assert!(recipe.startup.done_any.is_empty());
    assert!(
        recipe.is_done_line(
            "2026-12-07 07:02:08.657745|INFO    |VirtualServerBase|1  |listening on "
        )
    );
    assert!(!recipe.is_done_line("VirtualServerBase starting"));
    assert_eq!(recipe.ready_fallback(), None);
}

#[test]
fn install_timeouts_read_like_raptr_yaml() {
    let secs = |v: Value| duration_secs(&v);
    assert_eq!(secs(serde_json::json!("30m")), Some(1800));
    assert_eq!(secs(serde_json::json!("2h")), Some(7200));
    assert_eq!(secs(serde_json::json!("90s")), Some(90));
    assert_eq!(secs(serde_json::json!(600)), Some(600));
    assert_eq!(secs(serde_json::json!("soon")), None);
    let settings: crate::catalog::egg::Settings =
        serde_norway::from_str("arch: [amd64]\ninstall:\n  timeout: 45m\n").unwrap();
    assert_eq!(
        settings
            .install
            .and_then(|i| i.timeout)
            .as_ref()
            .and_then(duration_secs),
        Some(2700)
    );
}

#[test]
fn unknown_placeholders_are_skipped() {
    let keys = vec!["PORT".to_string(), "X".to_string()];
    assert_eq!(translate("{{env.X}}", &keys).as_deref(), Some("{{X}}"));
    assert_eq!(
        translate("{{server.environment.X}}", &keys).as_deref(),
        Some("{{X}}")
    );
    assert_eq!(
        translate("{{server.build.default.port}}", &keys).as_deref(),
        Some("{{PORT}}")
    );
    assert_eq!(
        translate("{{server.build.env.SERVER_PORT}}", &keys).as_deref(),
        Some("{{PORT}}")
    );
    assert_eq!(translate("{{server.allocations.0.port}}", &keys), None);
    assert_eq!(translate("{{config.docker.interface}}", &keys), None);
}

#[test]
fn rules_and_regexes() {
    assert_eq!(
        split_rules("required|regex:/^(a|b)$/|max:3"),
        ["required", "regex:/^(a|b)$/", "max:3"]
    );
    assert_eq!(php_regex("/^abc$/i").as_deref(), Some("(?i)^abc$"));
    assert_eq!(php_regex("(^[a-z]+$)").as_deref(), Some("^[a-z]+$"));
    // Lookarounds aren't supported: the rule is skipped, not failed.
    assert_eq!(php_regex("/^(?!x)y$/"), None);
    assert_eq!(rule_params(" a, b ,\"c,d\""), ["a", "b", "c,d"]);
    assert_eq!(
        wait_text("regex:Saved the (game|world)").as_deref(),
        Some("Saved the ")
    );
    assert_eq!(wait_text("World saved").as_deref(), Some("World saved"));
}

#[test]
fn multi_byte_regex_delimiters() {
    assert_eq!(php_regex("§a§").as_deref(), Some("a"));
    assert_eq!(php_regex("§a§i").as_deref(), Some("(?i)a"));
    assert_eq!(php_regex("§"), None);
    assert_eq!(split_rules("required|regex:§a§"), ["required", "regex:§a§"]);
    assert_eq!(split_rules("regex:§a|b§|max:3"), ["regex:§a|b§", "max:3"]);
}

#[test]
fn eggs_without_a_ready_line_run_after_a_while() {
    let egg = r#"{"name": "App", "docker_images": {"Node": "node:22"}, "startup": "node .",
        "config": {"startup": "{}", "stop": "^C"}}"#;
    let recipe = convert(egg).unwrap();
    assert_eq!(
        recipe.ready_fallback(),
        Some(std::time::Duration::from_secs(5))
    );
}

#[test]
fn an_egg_names_its_admin_ports() {
    let with = PAPER_EGG.replace(
        r#""x-raptr": {"arch": ["x86_64"]"#,
        r#""x-raptr": {"arch": ["x86_64"], "admin_ports": ["QUERY_PORT"]"#,
    );
    let recipe = convert(&with).unwrap();
    assert!(var(&recipe, "QUERY_PORT").admin);
    let values = recipe.default_values();
    assert_eq!(recipe.admin_ports(&values), [27016]);
    assert!(
        !recipe
            .public_ports(&values)
            .iter()
            .any(|(p, _)| *p == 27016)
    );
    // Without it, a player query port is public.
    let recipe = convert(PAPER_EGG).unwrap();
    assert!(recipe.admin_ports(&recipe.default_values()).is_empty());
}

#[test]
fn admin_ports_are_known_by_name() {
    use crate::catalog::recipe::is_admin_port;
    for key in [
        "RCON_PORT",
        "TELNET_PORT",
        "WEB_ADMIN_PORT",
        "TXHOST_TXA_PORT",
        "TSSERVER_QUERY_SSH_PORT",
        "TSSERVER_QUERY_HTTPS_PORT",
        "MANAGEMENT_PORT",
        "REMOTEAPI_PORT",
    ] {
        assert!(is_admin_port(key), "{key}");
    }
    for key in ["PORT", "QUERY_PORT", "SSH_PORT", "HTTP_PORT", "STEAM_PORT"] {
        assert!(!is_admin_port(key), "{key}");
    }
}

use super::*;

fn paper() -> Recipe {
    built_in()
        .into_iter()
        .find(|r| r.id == "minecraft-paper")
        .unwrap()
}

#[test]
fn per_os_commands_cover_every_platform() {
    let mut natives = 0;
    for id in [
        "minecraft/paper",
        "standalone/terraria",
        "steam/valheim",
        "steam/rust",
    ]
    .into_iter()
    .chain(
        crate::catalog::library::entries()
            .iter()
            .map(|e| e.id.as_str()),
    ) {
        let egg = crate::catalog::library::egg(id).unwrap();
        let Some(native) = &egg.native else {
            continue;
        };
        natives += 1;
        let platforms: Vec<&str> = native
            .get("platforms")
            .and_then(|p| p.as_array())
            .map(|a| a.iter().filter_map(|v| v.as_str()).collect())
            .unwrap_or_else(|| vec!["windows", "macos", "linux"]);
        if let Some(table) = native["startup"]["command"].as_object() {
            for platform in platforms {
                assert!(
                    table.contains_key(platform),
                    "{id} has no command for {platform}"
                );
            }
        }
    }
    assert!(natives >= 4);
}

#[test]
fn built_ins_parse() {
    let recipes = load_all(Path::new("/nonexistent"));
    assert_eq!(recipes.len(), 16);
    // Every recipe has a command for each platform it claims.
    for recipe in &recipes {
        if recipe.supports_this_os() {
            assert!(!recipe.startup.command.is_empty(), "{}", recipe.id);
        }
    }
}

#[test]
fn argv_never_splits_values() {
    let mut values = paper().default_values();
    values.insert("MEMORY".into(), "1024".into());
    let flags = vec![
        "-XX:+UseG1GC".to_string(),
        "-XX:+AlwaysPreTouch".to_string(),
    ];
    let ctx = TemplateContext {
        values: &values,
        java: Some("/opt/my java/bin/java"),
        java_major: None,
        jvm_flags: &flags,
        args_file: None,
        server_dir: None,
    };
    let argv = ctx.argv(&paper().startup.command).unwrap();
    assert_eq!(
        argv,
        [
            "/opt/my java/bin/java",
            "-Xms1024M",
            "-Xmx1024M",
            "-XX:+UseG1GC",
            "-XX:+AlwaysPreTouch",
            "-jar",
            "server.jar",
            "nogui"
        ]
    );

    values.insert("NAME".into(), "My \"server\"; rm -rf /".into());
    let ctx = TemplateContext {
        values: &values,
        java: None,
        java_major: None,
        jvm_flags: &[],
        args_file: None,
        server_dir: None,
    };
    assert_eq!(
        ctx.argv("run --name {{NAME}}").unwrap(),
        ["run", "--name", "My \"server\"; rm -rf /"]
    );
    assert_eq!(ctx.argv("\"two words\" x").unwrap(), ["two words", "x"]);
    assert!(ctx.argv("{{NOPE}}").is_err());
}

#[test]
fn values_are_checked() {
    let recipe = paper();
    let mut values = BTreeMap::new();
    values.insert("MEMORY".into(), "256".into());
    assert!(recipe.check_values(&values).is_err());
    values.insert("MEMORY".into(), " 4096 ".into());
    values.insert("PORT".into(), "80".into());
    assert!(recipe.check_values(&values).is_err());
    values.insert("PORT".into(), "25570".into());
    let checked = recipe.check_values(&values).unwrap();
    assert_eq!(checked["MEMORY"], "4096");
    assert_eq!(checked["MOTD"], "A Minecraft server");
    assert_eq!(recipe.main_port(&checked), Some(25570));
}

#[test]
fn done_needs_every_part() {
    let recipe = paper();
    assert!(recipe.is_done_line("[12:00:00 INFO]: Done (3.2s)! For help, type \"help\""));
    assert!(!recipe.is_done_line("[12:00:00 INFO]: Done (preparing spawn)"));
}

#[test]
fn stops_can_be_signals() {
    assert_eq!(StopSignal::of("^C"), Some(StopSignal::Interrupt));
    assert_eq!(StopSignal::of("^SIGTERM"), Some(StopSignal::Terminate));
    assert_eq!(StopSignal::of("^sigint"), Some(StopSignal::Interrupt));
    assert_eq!(
        StopSignal::of("^SIGKILL").map(StopSignal::name),
        Some("SIGKILL")
    );
    assert_eq!(StopSignal::of("stop"), None);
    assert_eq!(StopSignal::of("^X"), None);
    assert!(is_admin_port("RCON_PORT") && is_admin_port("VR_RCON_PORT"));
    assert!(is_admin_port("TELNET_PORT") && !is_admin_port("QUERY_PORT"));
    assert_eq!(
        duration_text(std::time::Duration::from_secs(30)),
        "30 seconds"
    );
    assert_eq!(
        duration_text(std::time::Duration::from_secs(180)),
        "3 minutes"
    );
}

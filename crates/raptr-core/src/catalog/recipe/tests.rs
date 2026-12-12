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
        db: None,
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
        db: None,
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

#[test]
fn console_players_read_each_games_lines() {
    let of = |id: &str| {
        crate::catalog::library::recipe(id)
            .unwrap()
            .console_players
            .unwrap()
            .patterns()
            .unwrap()
    };
    let terraria = of("standalone/terraria");
    assert_eq!(
        ConsolePlayers::read(&terraria, "Steve has joined."),
        Some((true, "Steve".into()))
    );
    assert_eq!(
        ConsolePlayers::read(&terraria, ": Steve has left."),
        Some((false, "Steve".into()))
    );
    assert_eq!(
        ConsolePlayers::read(
            &of("standalone/tshock"),
            "Big Steve (127.0.0.1) has joined."
        ),
        Some((true, "Big Steve".into()))
    );
    assert_eq!(
        ConsolePlayers::read(&terraria, "<Steve> lol has joined."),
        None,
        "chat isn't a join"
    );
    let factorio = of("standalone/factorio");
    assert_eq!(
        ConsolePlayers::read(
            &factorio,
            "2026-12-12 10:00:00 [JOIN] steve joined the game"
        ),
        Some((true, "steve".into()))
    );
    assert_eq!(
        ConsolePlayers::read(&factorio, "2026-12-12 10:05:00 [LEAVE] steve left the game"),
        Some((false, "steve".into()))
    );
    assert_eq!(
        ConsolePlayers::read(&factorio, "2026-12-12 [CHAT] steve: joined the game"),
        None
    );
    let luanti = of("standalone/luanti");
    assert_eq!(
        ConsolePlayers::read(
            &luanti,
            "2026-12-12 10:00:00: ACTION[Server]: sam [127.0.0.1] joins game. List of players: sam"
        ),
        Some((true, "sam".into()))
    );
    assert_eq!(
        ConsolePlayers::read(
            &luanti,
            "2026-12-12 10:00:09: ACTION[Server]: sam leaves game. List of players:"
        ),
        Some((false, "sam".into()))
    );
    let mindustry = of("standalone/mindustry");
    assert_eq!(
        ConsolePlayers::read(
            &mindustry,
            "[12-12-2026 10:00:00] [I] anuke has connected. [abc123]"
        ),
        Some((true, "anuke".into()))
    );
    // On this computer too, from the same egg.
    let native = crate::catalog::library::natives()
        .iter()
        .find(|r| r.id == "standalone-terraria")
        .unwrap();
    assert!(native.console_players.is_some());
}

#[test]
fn database_values_fill_templates() {
    let values = BTreeMap::new();
    let db = BTreeMap::from([
        ("db.luckperms.host".to_string(), "db-mariadb".to_string()),
        ("db.luckperms.port".to_string(), "3306".to_string()),
    ]);
    let ctx = TemplateContext {
        values: &values,
        java: None,
        java_major: None,
        jvm_flags: &[],
        args_file: None,
        server_dir: None,
        db: Some(&db),
    };
    assert_eq!(
        ctx.render("jdbc:mariadb://{{db.luckperms.host}}:{{ db.luckperms.port }}/x")
            .unwrap(),
        "jdbc:mariadb://db-mariadb:3306/x"
    );
    // A label the server has no link for.
    assert_eq!(
        ctx.render("{{db.coreprotect.host}}")
            .unwrap_err()
            .to_string(),
        "Link a database called coreprotect first."
    );
    // A linked label, but no such value: a typo.
    assert!(
        ctx.render("{{db.luckperms.hots}}")
            .unwrap_err()
            .to_string()
            .contains("unknown value")
    );
    // An egg's STARTUP: only the database values are filled in.
    assert_eq!(
        ctx.render_db("java -Xmx{{SERVER_MEMORY}}M -Ddb={{db.luckperms.host}} {{")
            .unwrap(),
        "java -Xmx{{SERVER_MEMORY}}M -Ddb=db-mariadb {{"
    );
    assert!(ctx.render_db("{{db.nope.host}}").is_err());

    // Started without its databases.
    let ctx = TemplateContext { db: None, ..ctx };
    assert!(
        ctx.render("{{db.luckperms.host}}")
            .unwrap_err()
            .to_string()
            .contains("skips databases")
    );
    assert_eq!(ctx.render_db("{{X}}").unwrap(), "{{X}}");
}

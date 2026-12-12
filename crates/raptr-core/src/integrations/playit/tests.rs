use std::path::Path;

use crate::storage::paths::Paths;

use super::agent::*;
use super::api::*;
use super::manager::*;
use super::*;

#[test]
fn tunnel_kinds_follow_the_game_and_protocol() {
    let java = "Minecraft: Java Edition";
    assert_eq!(
        TunnelKind::for_game(java, Protocol::Tcp),
        TunnelKind::MinecraftJava
    );
    // An imported Java egg whose port is marked TCP and UDP still gets a Java tunnel.
    assert_eq!(
        TunnelKind::for_game(java, Protocol::Both),
        TunnelKind::MinecraftJava
    );
    assert_eq!(
        TunnelKind::for_game("Minecraft: Bedrock Edition", Protocol::Udp),
        TunnelKind::MinecraftBedrock
    );
    assert_eq!(
        TunnelKind::for_game("Terraria", Protocol::Tcp),
        TunnelKind::Tcp
    );
    assert_eq!(
        TunnelKind::for_game("Valheim", Protocol::Udp),
        TunnelKind::Udp
    );
    assert_eq!(
        TunnelKind::for_game("Satisfactory", Protocol::Both),
        TunnelKind::Both
    );
    assert_eq!(
        TunnelKind::MinecraftJava.protocol_json("x"),
        json!({ "type": "tunnel-type", "details": "minecraft-java" })
    );
    assert_eq!(
        TunnelKind::Udp.protocol_json("Valheim")["details"]["port_type"],
        "udp"
    );
}

#[test]
fn built_in_recipes_get_the_right_tunnels() {
    let recipes = crate::catalog::recipe::load_all(Path::new("/nonexistent"));
    let kind = |id: &str| {
        let recipe = recipes.iter().find(|r| r.id == id).unwrap();
        let mut config: ServerConfig =
            toml::from_str(&format!("name = \"S\"\nrecipe = \"{id}\"")).unwrap();
        config.values = recipe.default_values();
        Target::new(recipe, &config).map(|t| (t.kind, t.port))
    };
    assert_eq!(
        kind("minecraft-paper"),
        Some((TunnelKind::MinecraftJava, 25565))
    );
    assert_eq!(
        kind("minecraft-bedrock").map(|k| k.0),
        Some(TunnelKind::MinecraftBedrock)
    );
    assert_eq!(
        kind("standalone-terraria").map(|k| k.0),
        Some(TunnelKind::Tcp)
    );
    assert_eq!(kind("steam-valheim").map(|k| k.0), Some(TunnelKind::Udp));
}

#[test]
fn replies_are_read() {
    assert_eq!(
        parse_reply(200, r#"{"status":"success","data":"WaitingForUserVisit"}"#).unwrap(),
        json!("WaitingForUserVisit")
    );
    assert!(matches!(
        parse_reply(400, r#"{"status":"fail","data":"CodeNotFound"}"#),
        Err(ApiError::Fail(v)) if v == "CodeNotFound"
    ));
    assert!(matches!(
        parse_reply(
            401,
            r#"{"status":"error","data":{"type":"auth","message":"InvalidAgentKey"}}"#
        ),
        Err(ApiError::BadSecret)
    ));
    assert!(matches!(
        parse_reply(502, "<html>bad gateway</html>"),
        Err(ApiError::Other(_))
    ));
    assert!(describe_fail(&json!("RequiresVerifiedAccount")).contains("verify your email"));
}

#[test]
fn secrets_are_hex_only() {
    assert_eq!(parse_secret(" 00aaff\n").as_deref(), Some("00aaff"));
    assert_eq!(parse_secret("secret_key = \"00\""), None);
    assert_eq!(parse_secret(""), None);
    assert_eq!(parse_secret("abc"), None);
    let code = claim_code();
    assert_eq!(code.len(), 10);
    assert!(code.chars().all(|c| c.is_ascii_hexdigit()));
}

#[test]
fn saved_state_round_trips_and_secret_is_private() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::at(dir.path().to_path_buf());
    assert_eq!(load_saved(&paths), Saved::default());
    let mut saved = Saved::default();
    saved.shared.insert("my-smp".into());
    saved.tunnels.insert(
        "my-smp".into(),
        SavedTunnel {
            id: "1b0e…".into(),
            kind: "minecraft-java".into(),
        },
    );
    save_saved(&paths, &saved);
    assert_eq!(load_saved(&paths), saved);

    write_secret(&paths, "00ff").unwrap();
    write_secret(&paths, "aabb").unwrap();
    assert_eq!(read_secret(&paths).as_deref(), Some("aabb"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(secret_path(&paths))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn addresses_and_states_come_from_the_api() {
    let tunnel = json!({
        "id": "t1",
        "user_enabled": true,
        "offline_reasons": [],
        "origin": { "type": "agent", "details": { "config_data": { "fields": [
            { "name": "local_ip", "value": "127.0.0.1" },
            { "name": "local_port", "value": "25565" },
        ]}}},
        "connect_addresses": [
            { "type": "ip4", "value": { "address": "147.185.221.1", "default_port": 4321 } },
            { "type": "auto", "value": { "address": "word-play.gl.joinmc.link" } },
        ],
    });
    assert_eq!(
        pick_address(&tunnel).as_deref(),
        Some("word-play.gl.joinmc.link")
    );
    assert_eq!(tunnel_local_port(&tunnel), Some(25565));

    let run = json!({ "agent_id": "a", "tunnels": [], "pending": [] });
    let live = tunnel_live(&run, &tunnel);
    assert!(live.online);
    assert_eq!(live.address.as_deref(), Some("word-play.gl.joinmc.link"));

    let run = json!({ "tunnels": [{ "id": "t1", "display_address": "x.joinmc.link" }],
                          "pending": [{ "id": "t1", "status_msg": "allocating" }] });
    let live = tunnel_live(&run, &tunnel);
    assert!(!live.online);
    assert_eq!(live.address.as_deref(), Some("x.joinmc.link"));
    assert!(live.message.unwrap().contains("allocating"));

    let mut over = tunnel.clone();
    over["offline_reasons"] = json!(["AgentOverLimit"]);
    let live = tunnel_live(&json!({}), &over);
    assert!(live.problem && live.message.unwrap().contains("free limit"));
}

#[test]
fn names_are_ascii_and_short() {
    assert_eq!(ascii("Zoë's  SMP!", 28), "Zo s SMP");
    assert_eq!(
        ascii("Minecraft: Java Edition", 32),
        "Minecraft Java Edition"
    );
    assert_eq!(ascii(&"a".repeat(50), 28).len(), 28);
}

#[test]
fn backoff_grows_and_caps() {
    assert_eq!(backoff(1), Duration::from_secs(5));
    assert_eq!(backoff(2), Duration::from_secs(10));
    assert_eq!(backoff(9), Duration::from_secs(80));
}

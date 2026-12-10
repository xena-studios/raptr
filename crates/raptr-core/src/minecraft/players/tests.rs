use super::*;

fn lines(text: &[&str]) -> Vec<String> {
    text.iter().map(|s| s.to_string()).collect()
}

#[test]
fn list_files_round_trip_keeping_unknown_fields() {
    let original = r#"[
  {
    "uuid": "069a79f4-44e9-4726-a5be-fca90e38aaf5",
    "name": "Notch",
    "level": 4,
    "bypassesPlayerLimit": true
  }
]"#;
    let added = with_entry(
        original,
        op_entry("Steve", "8667ba71-b85a-4004-af54-457a9734eed7", 4),
    )
    .unwrap();
    let list = read_list(&added);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].name, "Notch");
    assert_eq!(list[1].level, Some(4));
    // A field Raptr doesn't set is kept.
    assert!(added.contains("\"bypassesPlayerLimit\": true"));

    // Adding again replaces, matching names without case.
    let again = with_entry(&added, op_entry("STEVE", "x", 2)).unwrap();
    assert_eq!(read_list(&again).len(), 2);
    assert!(has(&again, "steve"));

    let (removed, was_there) = without(&again, "steve").unwrap();
    assert!(was_there);
    assert_eq!(read_list(&removed), read_list(original));
    let (_, was_there) = without(&removed, "nobody").unwrap();
    assert!(!was_there);
}

#[test]
fn empty_and_broken_files() {
    assert!(read_list("").is_empty());
    assert!(read_list("not json").is_empty());
    let text = with_entry("", whitelist_entry(Edition::Bedrock, "Gamer Tag", None)).unwrap();
    assert_eq!(read_list(&text)[0].name, "Gamer Tag");
    assert!(text.contains("ignoresPlayerLimit"));
    // A broken file is never overwritten.
    assert!(with_entry("{oops", json!({ "name": "x" })).is_err());
}

#[test]
fn bans_have_the_vanilla_shape() {
    let now = Local::now();
    let text = with_entry(
        "[]",
        ban_entry("Griefer", "u", Some("Broke the spawn"), now),
    )
    .unwrap();
    let player = &read_list(&text)[0];
    assert_eq!(player.reason.as_deref(), Some("Broke the spawn"));
    assert!(text.contains("\"expires\": \"forever\""));
    let value: Value = serde_json::from_str(&text).unwrap();
    // "2024-05-01 12:00:00 +0000"
    assert_eq!(value[0]["created"].as_str().unwrap().len(), 25);
}

#[test]
fn offline_uuids_match_the_server() {
    assert_eq!(
        offline_uuid("Notch"),
        "b50ad385-829d-3141-a216-7e7d7539ba7f"
    );
    assert_eq!(
        hyphenate("069a79f444e94726a5befca90e38aaf5"),
        "069a79f4-44e9-4726-a5be-fca90e38aaf5"
    );
}

#[test]
fn names_and_reasons_are_checked() {
    assert_eq!(check_name(Edition::Java, " Steve_1 ").unwrap(), "Steve_1");
    assert!(check_name(Edition::Java, "Steve; stop").is_err());
    assert!(check_name(Edition::Java, "seventeen_letters").is_err());
    assert!(check_name(Edition::Java, "").is_err());
    assert!(check_name(Edition::Bedrock, "Gamer Tag 7").is_ok());
    assert!(check_name(Edition::Bedrock, "a\"b").is_err());
    assert_eq!(
        clean_reason(Some(" spam\nstop ")).as_deref(),
        Some("spam stop")
    );
    assert_eq!(clean_reason(Some("  ")), None);
}

#[test]
fn actions_become_commands() {
    let cmd = |a: &str, reason| {
        Action::parse(a)
            .unwrap()
            .command(Edition::Java, "Steve", reason)
            .unwrap()
    };
    assert_eq!(cmd("ban", Some("griefing")), "ban Steve griefing");
    assert_eq!(cmd("pardon", None), "pardon Steve");
    assert_eq!(cmd("unban", None), "pardon Steve");
    assert_eq!(cmd("whitelist add", None), "whitelist add Steve");
    assert_eq!(cmd("allowlist-remove", None), "whitelist remove Steve");
    assert_eq!(cmd("whitelist_on", None), "whitelist on");
    assert_eq!(
        Action::WhitelistAdd
            .command(Edition::Bedrock, "Gamer Tag", None)
            .unwrap(),
        "allowlist add \"Gamer Tag\""
    );
    assert!(Action::Op.command(Edition::Bedrock, "x", None).is_err());
    assert!(Action::parse("explode").is_none());
}

#[test]
fn replies_are_read() {
    let java = |action, text: &[&str]| parse_reply(action, Edition::Java, "steve", &lines(text));
    let done = java(
        Action::Op,
        &[
            "[12:00:01] [Server thread/INFO]: Starting something else",
            "[12:00:01] [Server thread/INFO]: Made Steve a server operator",
        ],
    )
    .unwrap();
    assert_eq!(done.outcome, Outcome::Done);
    assert_eq!(done.message, "Made Steve a server operator");

    // Paper's prefix.
    let unchanged = java(
        Action::Op,
        &["[12:00:01 INFO]: Nothing changed. The player already is an operator"],
    )
    .unwrap();
    assert_eq!(unchanged.outcome, Outcome::Unchanged);
    assert_eq!(
        unchanged.message,
        "Nothing changed. The player already is an operator"
    );

    // "Made Steve no longer…" isn't op's success.
    assert_eq!(
        java(
            Action::Deop,
            &["[12:00:01 INFO]: Made Steve no longer a server operator"]
        )
        .unwrap()
        .outcome,
        Outcome::Done
    );
    assert_eq!(
        java(
            Action::Op,
            &["[12:00:01 INFO]: Made Steve no longer a server operator"]
        ),
        None
    );

    let failed = java(
        Action::WhitelistAdd,
        &["[12:00:01] [Server thread/INFO]: That player does not exist"],
    )
    .unwrap();
    assert_eq!(failed.outcome, Outcome::Failed);
    assert_eq!(
        java(Action::Kick, &["[12:00:01 INFO]: No player was found"])
            .unwrap()
            .outcome,
        Outcome::Failed
    );
    assert_eq!(
        java(
            Action::Ban,
            &["[12:00:01 INFO]: Banned Steve: Banned by an operator."]
        )
        .unwrap()
        .outcome,
        Outcome::Done
    );
    assert_eq!(
        java(
            Action::WhitelistOn,
            &["[12:00:01 INFO]: Whitelist is now turned on"]
        )
        .unwrap()
        .outcome,
        Outcome::Done
    );
    assert_eq!(java(Action::Kick, &["[12:00:01 INFO]: Steve moved"]), None);

    let bedrock = parse_reply(
        Action::WhitelistAdd,
        Edition::Bedrock,
        "Gamer Tag",
        &lines(&["[2024-01-01 12:00:00:000 INFO] Player added to allowlist"]),
    )
    .unwrap();
    assert_eq!(bedrock.outcome, Outcome::Done);
    assert_eq!(bedrock.message, "Player added to allowlist");
}

#[test]
fn colour_codes_and_broadcasts_keep_their_words() {
    assert_eq!(
        message_of("\u{1b}[0;32m[12:00:00 INFO]: §aMade Steve a server operator\u{1b}[m"),
        "Made Steve a server operator"
    );
    assert_eq!(
        message_of("[Server: Made Steve a server operator]"),
        "[Server: Made Steve a server operator]"
    );
}

#[test]
fn online_lists_are_read() {
    assert_eq!(
        parse_online(&lines(&[
            "[12:00:00] [Server thread/INFO]: There are 2 of a max of 20 players online: Steve, Alex"
        ])),
        Some(vec!["Steve".to_string(), "Alex".to_string()])
    );
    assert_eq!(
        parse_online(&lines(&[
            "[12:00:00 INFO]: There are 0 of a max of 20 players online: "
        ])),
        Some(Vec::new())
    );
    // Bedrock: the names come on the next line.
    let bedrock = lines(&["[2024-01-01 12:00:00:000 INFO] There are 1/10 players online:"]);
    assert_eq!(parse_online(&bedrock), None);
    let mut both = bedrock.clone();
    both.push("Gamer Tag".into());
    assert_eq!(parse_online(&both), Some(vec!["Gamer Tag".to_string()]));
    // Bukkit's grouped form.
    assert_eq!(
        parse_online(&lines(&[
            "[12:00:00 INFO]: There are 1 out of maximum 20 players online.",
            "[12:00:00 INFO]: default: Steve",
        ])),
        Some(vec!["Steve".to_string()])
    );
}

#[test]
fn lookups_come_from_the_cache_first() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("players.json");
    std::fs::write(
        &cache,
        r#"{"notch":{"name":"Notch","uuid":"069a79f4-44e9-4726-a5be-fca90e38aaf5"}}"#,
    )
    .unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    // The URL goes nowhere: a cache hit never asks.
    let found = rt
        .block_on(lookup(
            &reqwest::Client::new(),
            "http://127.0.0.1:9/",
            &cache,
            "NOTCH",
        ))
        .unwrap();
    assert_eq!(
        found,
        Some((
            "Notch".to_string(),
            "069a79f4-44e9-4726-a5be-fca90e38aaf5".to_string()
        ))
    );
}

#[test]
fn joins_and_leaves_are_read_from_server_lines_only() {
    let j = |l: &str| presence(Edition::Java, l);
    assert_eq!(
        j("[12:00:01] [Server thread/INFO]: Steve joined the game"),
        Some(Presence::Joined("Steve".into()))
    );
    assert_eq!(
        j("[12:00:01 INFO]: Alex_2 left the game"),
        Some(Presence::Left("Alex_2".into()))
    );
    assert_eq!(
        j(
            "[12:00:01] [Server thread/INFO] [minecraft/MinecraftServer]: .BedrockGuy joined the game"
        ),
        Some(Presence::Joined(".BedrockGuy".into()))
    );
    assert_eq!(
        j("[12:00:01] [Server thread/INFO]: Steve (formerly known as Bob) joined the game"),
        Some(Presence::Joined("Steve".into()))
    );
    assert_eq!(
        j("\x1b[0;33m[12:00:01 INFO]: Steve joined the game\x1b[m"),
        Some(Presence::Joined("Steve".into()))
    );
    // Chat, and lines that aren't the server's.
    assert_eq!(
        j("[12:00:01] [Server thread/INFO]: <Alex> Steve joined the game"),
        None
    );
    assert_eq!(
        j("[12:00:01] [Async Chat Thread - #0/INFO]: [Not Secure] <Alex> Steve left the game"),
        None
    );
    assert_eq!(j("Steve joined the game"), None);
    assert_eq!(
        j("[12:00:01] [Server thread/INFO]: Steve joined the game today"),
        None
    );
    let b = |l: &str| presence(Edition::Bedrock, l);
    assert_eq!(
        b("[2026-12-09 12:00:00:123 INFO] Player connected: Steve Two, xuid: 2535412345"),
        Some(Presence::Joined("Steve Two".into()))
    );
    assert_eq!(
        b(
            "[2026-12-09 12:00:00:123 INFO] Player disconnected: Steve Two, xuid: 2535412345, pfid: abc"
        ),
        Some(Presence::Left("Steve Two".into()))
    );
    assert_eq!(b("Player connected: Steve, xuid: 1"), None);
}

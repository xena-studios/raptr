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

/// Each egg's pages: Minecraft servers have players and worlds, Java ones the
/// optimizer too; proxies, Bedrock-protocol look-alikes and other games have none.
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
    for id in [
        "minecraft/velocity",
        "minecraft/bungeecord",
        "minecraft/geyser",
        "minecraft/nukkit",
        "minecraft/pocketmine-mp",
        "steam/valheim",
        "standalone/terraria",
        "software/grafana",
    ] {
        assert!(of(id).is_empty(), "{id}: {:?}", of(id));
    }
    for native in library::natives() {
        let f = super::methods::features(native);
        assert_eq!(
            f.contains(&Players),
            native.eula.is_some() || native.game.contains("Bedrock"),
            "{}",
            native.id
        );
    }
}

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
    assert_eq!(all["lines"].as_array().unwrap().len(), 5);
    assert_eq!(all["cursor"], (CONSOLE_KEEP + 10) as u64);
    let newer = c.tail(&paths, "s", 3, Some(5));
    assert_eq!(newer["missed"], 5);
    assert_eq!(newer["more"], true);
    assert_eq!(newer["lines"][0]["seq"], 11);
    let none = c.tail(&paths, "s", 3, Some((CONSOLE_KEEP + 10) as u64));
    assert!(none["lines"].as_array().unwrap().is_empty());
    assert_eq!(none["cursor"], (CONSOLE_KEEP + 10) as u64);
}

#[test]
fn a_deleted_servers_console_is_dropped() {
    let consoles = std::sync::Arc::new(Consoles::default());
    let tap = console_tap(&consoles);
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
fn long_lines_are_cut_on_a_char_boundary() {
    let c = Consoles::default();
    c.push("s", "server", "é".repeat(MAX_CONSOLE_LINE));
    let servers = c.servers.lock().unwrap();
    assert!(servers["s"].lines[0].2.len() <= MAX_CONSOLE_LINE + 3);
}

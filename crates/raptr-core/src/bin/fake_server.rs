//! A stand-in game server for tests: prints a ready line, echoes commands, exits on
//! `stop`, exits with code 3 on `crash`, and starts a long-lived child on `spawn`. With
//! a `broken-build` file in its folder it fails at once, like a bad server update.

use std::io::{BufRead, Write};

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--child") {
        std::thread::sleep(std::time::Duration::from_secs(600));
        return;
    }
    if std::path::Path::new("broken-build").exists() {
        eprintln!("Error: this build is broken");
        std::process::exit(1);
    }
    let mut out = std::io::stdout();
    writeln!(out, "Loading fake world").unwrap();
    writeln!(out, "Done (0.01s)! For help, type \"help\"").unwrap();
    out.flush().unwrap();
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap_or_default();
        match line.trim() {
            "stop" => {
                writeln!(out, "Saving and stopping").unwrap();
                return;
            }
            "crash" => {
                eprintln!("Something broke");
                std::process::exit(3);
            }
            "spawn" => {
                // Left running on purpose: the test checks that killing the server ends it.
                #[allow(clippy::zombie_processes)]
                let child = std::process::Command::new(std::env::current_exe().unwrap())
                    .arg("--child")
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .spawn()
                    .unwrap();
                writeln!(out, "child: {}", child.id()).unwrap();
            }
            "save-all flush" => writeln!(out, "Saved the game").unwrap(),
            "save-off" | "save-on" => writeln!(out, "ok: {}", line.trim()).unwrap(),
            // Answers like Minecraft, for the players tests.
            other if other.starts_with("op ") => writeln!(
                out,
                "[12:00:00 INFO]: Made {} a server operator",
                &other[3..]
            )
            .unwrap(),
            // A player joins; kicking one says what Minecraft says, the leave first.
            other if other.starts_with("mc-join ") => writeln!(
                out,
                "[12:00:00] [Server thread/INFO]: {} joined the game",
                &other[8..]
            )
            .unwrap(),
            other if other.starts_with("kick ") => {
                let name = other[5..].split(' ').next().unwrap_or_default();
                writeln!(
                    out,
                    "[12:00:00] [Server thread/INFO]: {name} lost connection: Kicked by an operator"
                )
                .unwrap();
                writeln!(out, "[12:00:00] [Server thread/INFO]: {name} left the game").unwrap();
                writeln!(
                    out,
                    "[12:00:00] [Server thread/INFO]: Kicked {name}: Kicked by an operator"
                )
                .unwrap();
            }
            "hang" => loop {
                std::thread::sleep(std::time::Duration::from_secs(60));
            },
            other => writeln!(out, "echo: {other}").unwrap(),
        }
        out.flush().unwrap();
    }
}

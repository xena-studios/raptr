//! Start, command, stop, crash, kill and restart against the fake server, through a
//! recipe, including the awkward timings.

mod common;

use std::time::Duration;

use raptr_core::{Event, ServerState};

use common::*;

#[test]
fn start_command_stop() {
    let (dir, core, id) = setup();
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    core.send_command(&id, "hello").unwrap();
    core.stop(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
    assert!(console.iter().any(|l| l == "echo: hello"), "{console:#?}");
    assert!(
        console.iter().any(|l| l == "Saving and stopping"),
        "{console:#?}"
    );
    // The recipe's config file was written from the server's values.
    let props = std::fs::read_to_string(dir.path().join("servers/fake/server.properties")).unwrap();
    let port = &core.server(&id).unwrap().config.values["PORT"];
    assert!(props.contains(&format!("server-port={port}")), "{props}");
}

/// Eggs whose stop is a signal (`^SIGTERM`) get that signal, not the text typed in.
#[cfg(unix)]
#[test]
fn a_signal_stop_is_sent_as_a_signal() {
    let (_dir, core, id) = setup_with_egg(|egg| {
        egg.replace(
            "    stop: stop\n",
            "    stop: ^SIGTERM\n    stop_timeout: 120\n",
        )
    });
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    let began = std::time::Instant::now();
    core.stop(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
    assert!(began.elapsed().as_secs() < 10, "{:?}", began.elapsed());
    assert!(
        !console.iter().any(|l| l.contains("^SIGTERM")),
        "{console:#?}"
    );
    assert!(
        !console.iter().any(|l| l.contains("killed")),
        "{console:#?}"
    );
}

/// A game whose console takes no commands says so, instead of typing into nothing.
#[test]
fn a_game_without_console_commands_says_so() {
    let (_dir, core, id) =
        setup_with_egg(|egg| egg.replace("native:\n", "native:\n  commands: false\n"));
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    let err = core.send_command(&id, "hello").unwrap_err().to_string();
    assert!(err.contains("takes no console commands"), "{err}");
    core.kill(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
    assert!(
        !console.iter().any(|l| l.contains("echo: hello")),
        "{console:#?}"
    );
}

/// A game counted from its console: joins and leaves make the player count, so "stop
/// when empty" and the activity log work for it.
#[test]
fn players_are_counted_from_the_console() {
    let (_dir, core, id) = setup_with_egg(|egg| {
        egg.replace(
            "native:\n",
            "native:\n  console_players:\n    join: '^echo: join (?P<name>\\w+)$'\n    leave: '^echo: leave (\\w+)$'\n",
        )
    });
    assert!(core.reports_players(&id));
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    let online = |core: &raptr_core::Core| {
        core.server(&id)
            .and_then(|s| s.players)
            .map(|p| (p.online, p.names))
    };
    assert_eq!(online(&core), Some((0, vec![])));
    let wait = |want: u32| {
        let began = std::time::Instant::now();
        while online(&core).map(|p| p.0) != Some(want) {
            assert!(
                began.elapsed() < Duration::from_secs(10),
                "{:?}",
                online(&core)
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    core.send_command(&id, "join Steve").unwrap();
    core.send_command(&id, "join Alex").unwrap();
    core.send_command(&id, "join Steve").unwrap();
    wait(2);
    core.send_command(&id, "leave Steve").unwrap();
    wait(1);
    assert_eq!(online(&core), Some((1, vec!["Alex".to_string()])));
    core.stop(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
    assert_eq!(online(&core), None);
}

#[test]
fn typing_stop_is_not_a_crash() {
    let (_dir, core, id) = setup();
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    core.send_command(&id, "stop").unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
}

#[test]
fn nonzero_exit_is_a_crash() {
    let (_dir, core, id) = setup();
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    core.send_command(&id, "crash").unwrap();
    wait_for(&core, ServerState::Crashed, &mut console);
    let info = core.server(&id).unwrap();
    assert!(info.last_error.unwrap().contains("exit code 3"));
    assert!(console.iter().any(|l| l == "Something broke"));
    // A crashed server can start again.
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    core.kill(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
}

/// Typing the stop command gets the Stop button's deadline: a server that doesn't exit
/// in time is killed.
#[test]
fn a_typed_stop_that_hangs_is_killed_after_the_timeout() {
    let (_dir, core, id) = setup_with_egg(|egg| {
        egg.replace("    stop: stop\n", "    stop: hang\n    stop_timeout: 1\n")
    });
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    core.send_command(&id, "hang").unwrap();
    assert_eq!(core.server(&id).unwrap().state, ServerState::Stopping);
    wait_for(&core, ServerState::Offline, &mut console);
    assert!(
        console.iter().any(|l| l.contains("so it was killed")),
        "{console:#?}"
    );
}

#[test]
fn kill_ends_a_hung_server() {
    let (_dir, core, id) = setup();
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    core.send_command(&id, "hang").unwrap();
    core.stop(&id).unwrap();
    core.kill(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
}

#[cfg(unix)]
#[test]
fn kill_ends_the_servers_children_too() {
    let (_dir, core, id) = setup();
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    core.send_command(&id, "spawn").unwrap();
    let events = core.events();
    let child_pid: u32 = core.block_on(async {
        loop {
            if let Event::Console { line, .. } = events.recv().await.unwrap()
                && let Some(pid) = line.text.strip_prefix("child: ")
            {
                return pid.parse().unwrap();
            }
        }
    });
    let alive = |pid: u32| {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .unwrap()
            .success()
    };
    assert!(alive(child_pid));
    core.kill(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!alive(child_pid), "the server's child process outlived it");
}

#[test]
fn auto_restart_brings_a_crashed_server_back() {
    let (_dir, core, id) = setup();
    core.set_auto_restart(&id, true).unwrap();
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    core.send_command(&id, "crash").unwrap();
    wait_for(&core, ServerState::Crashed, &mut console);
    // Restarts by itself after 5 seconds.
    wait_for(&core, ServerState::Running, &mut console);
    assert!(
        console.iter().any(|l| l.contains("Auto-restart is on")),
        "{console:#?}"
    );
    core.kill(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
}

#[test]
fn restart_stops_then_starts() {
    let (_dir, core, id) = setup();
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    core.restart(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
    wait_for(&core, ServerState::Running, &mut console);
    assert!(
        console.iter().any(|l| l == "Saving and stopping"),
        "{console:#?}"
    );
    core.kill(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
}

#[test]
fn stats_arrive_while_running() {
    let (_dir, core, id) = setup();
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    let events = core.events();
    let stats = core.block_on(async {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Event::Stats {
                    stats: Some(stats), ..
                } = events.recv().await.unwrap()
                {
                    return stats;
                }
            }
        })
        .await
        .expect("no stats within 10 seconds")
    });
    assert!(stats.memory_bytes > 0);
    core.kill(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
}

#[test]
fn stop_pressed_right_after_start_is_not_lost() {
    let (_dir, core, id) = setup();
    let mut console = Vec::new();
    for _ in 0..5 {
        core.start(&id).unwrap();
        core.stop(&id).unwrap();
        wait_for(&core, ServerState::Offline, &mut console);
    }
}

#[test]
fn kill_pressed_right_after_start_is_not_lost() {
    let (_dir, core, id) = setup();
    let mut console = Vec::new();
    for _ in 0..5 {
        core.start(&id).unwrap();
        core.kill(&id).unwrap();
        wait_for(&core, ServerState::Offline, &mut console);
    }
}

#[test]
fn a_very_long_console_line_is_cut() {
    let (_dir, core, id) = setup();
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_for(&core, ServerState::Running, &mut console);
    core.send_command(&id, &"x".repeat(100_000)).unwrap();
    core.send_command(&id, "after").unwrap();
    core.stop(&id).unwrap();
    wait_for(&core, ServerState::Offline, &mut console);
    let long = console.iter().find(|l| l.starts_with("echo: xxx")).unwrap();
    assert!(
        long.len() <= 8 * 1024 + 4 && long.ends_with('…'),
        "{}",
        long.len()
    );
    assert!(console.iter().any(|l| l == "echo: after"));
}

#[cfg(unix)]
#[test]
fn a_process_left_by_an_earlier_run_is_found_and_ended() {
    use std::os::unix::process::CommandExt;

    use raptr_core::Core;
    use raptr_core::storage::paths::Paths;

    let (dir, core, id) = setup();
    drop(core);
    let mut orphan = std::process::Command::new(env!("CARGO_BIN_EXE_raptr-fake-server"))
        // Sleeps instead of reading stdin, so it stays up.
        .arg("--child")
        .process_group(0)
        .spawn()
        .unwrap();
    std::fs::write(
        dir.path().join("servers/fake/raptr.pid"),
        orphan.id().to_string(),
    )
    .unwrap();
    // A real orphan is reaped by init; here something has to do it.
    let reaper = std::thread::spawn(move || orphan.wait().unwrap());
    let core = Core::new(Paths::at(dir.path().to_path_buf())).unwrap();
    assert_eq!(core.server(&id).unwrap().state, ServerState::Crashed);
    assert!(core.has_leftover(&id));
    assert!(core.start(&id).is_err());
    core.block_on(core.end_leftover(&id)).unwrap();
    assert_eq!(core.server(&id).unwrap().state, ServerState::Offline);
    assert!(!core.has_leftover(&id));
    // It really is gone.
    assert!(!reaper.join().unwrap().success());
}

/// A PID file naming some other process (the PID was reused, or the file was
/// written by someone else) isn't taken for the server, so nothing gets killed.
#[cfg(unix)]
#[test]
fn a_pid_file_naming_another_program_is_ignored() {
    use raptr_core::Core;
    use raptr_core::storage::paths::Paths;

    let (dir, core, id) = setup();
    drop(core);
    let mut other = std::process::Command::new("sleep")
        .arg("60")
        .spawn()
        .unwrap();
    let pid_file = dir.path().join("servers/fake/raptr.pid");
    std::fs::write(&pid_file, other.id().to_string()).unwrap();
    let core = Core::new(Paths::at(dir.path().to_path_buf())).unwrap();
    assert_eq!(core.server(&id).unwrap().state, ServerState::Offline);
    assert!(!core.has_leftover(&id));
    assert!(!pid_file.exists());
    // Still running: nothing ended it.
    assert!(other.try_wait().unwrap().is_none());
    other.kill().unwrap();
    other.wait().unwrap();
}

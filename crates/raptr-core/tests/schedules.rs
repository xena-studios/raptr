//! Schedules run against the fake server: steps in order, failures, and the scheduler.

mod common;

use std::time::{Duration, Instant};

use chrono::NaiveDate;
use raptr_core::schedules::{PlayersCondition, Schedule, Step, WEEK, When};
use raptr_core::storage::activity;
use raptr_core::storage::store;
use raptr_core::{Core, Event, ServerState};

use common::*;

fn drain(core: &Core, console: &mut Vec<String>) {
    while let Ok(event) = core.events().try_recv() {
        if let Event::Console { line, .. } = event {
            console.push(line.text);
        }
    }
}

/// Waits until `done` holds, collecting console text on the way.
fn wait_until(core: &Core, console: &mut Vec<String>, secs: u64, done: impl Fn(&Core) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while !done(core) {
        assert!(
            Instant::now() < deadline,
            "timed out; console: {console:#?}"
        );
        drain(core, console);
        std::thread::sleep(Duration::from_millis(50));
    }
    drain(core, console);
}

/// Waits until the console has shown `line`.
fn wait_for_line(core: &Core, console: &mut Vec<String>, secs: u64, line: &str) {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while !console.iter().any(|l| l == line) {
        assert!(
            Instant::now() < deadline,
            "no {line:?} in the console: {console:#?}"
        );
        drain(core, console);
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn state(core: &Core, id: &str) -> ServerState {
    core.server(id).unwrap().state
}

fn log(core: &Core, id: &str) -> Vec<String> {
    activity::list(core.paths(), id, 100)
        .into_iter()
        .map(|e| e.text)
        .collect()
}

fn schedule(name: &str, when: When, steps: Vec<Step>) -> Schedule {
    Schedule {
        name: name.into(),
        when,
        steps,
        ..Default::default()
    }
}

fn command(text: &str) -> Step {
    Step::Command { text: text.into() }
}

#[test]
fn steps_run_in_order_against_the_fake_server() {
    let (_dir, core, id) = setup();
    let mut console = Vec::new();
    core.start(&id).unwrap();
    wait_until(&core, &mut console, 10, |c| {
        state(c, &id) == ServerState::Running
    });

    let steps = vec![
        command("hello"),
        Step::Wait { seconds: 1 },
        Step::Backup,
        Step::Restart,
        command("after restart"),
        Step::Stop,
    ];
    let s = core
        .add_schedule(&id, schedule("Everything", When::every(60), steps))
        .unwrap();
    assert!(!s.id.is_empty());
    core.run_schedule_now(&id, &s.id).unwrap();
    assert!(core.schedule_running(&id, &s.id));
    // One run at a time.
    assert!(core.run_schedule_now(&id, &s.id).is_err());

    wait_until(&core, &mut console, 90, |c| !c.schedule_running(&id, &s.id));
    assert_eq!(state(&core, &id), ServerState::Offline, "{console:#?}");
    // Each line shows up after the one before it.
    let mut from = 0;
    for want in [
        "echo: hello",
        "Backing up…",
        "Restarting…",
        "Done (0.01s)! For help, type \"help\"",
        "> after restart",
        "Stopping the server…",
        "Saving and stopping",
        "Schedule \"Everything\" is done.",
    ] {
        from += console[from..]
            .iter()
            .position(|l| l == want)
            .unwrap_or_else(|| panic!("no {want:?} after line {from} in {console:#?}"))
            + 1;
    }
    assert_eq!(core.backups(&id).len(), 1);
    let log = log(&core, &id);
    assert!(
        log.iter().any(|l| l == "Ran schedule \"Everything\""),
        "{log:#?}"
    );
    // RUN NOW counts as a run, and it went fine.
    let after = &core.schedules(&id).unwrap()[0];
    assert!(after.last_run.is_some());
    assert_eq!(after.last_ok, Some(true));
    assert_eq!(after.last_message.as_deref(), Some("Done"));
}

#[test]
fn a_failed_step_stops_the_run_and_says_why() {
    let (_dir, core, id) = setup();
    let mut console = Vec::new();
    // The server is stopped, so the command can't be sent.
    let steps = vec![command("say hi"), Step::Backup];
    let s = core
        .add_schedule(&id, schedule("Warn", When::every(5), steps))
        .unwrap();
    core.run_schedule_now(&id, &s.id).unwrap();
    wait_until(&core, &mut console, 10, |c| !c.schedule_running(&id, &s.id));
    assert!(core.backups(&id).is_empty(), "the backup step must not run");
    let log = log(&core, &id);
    assert!(
        log.iter()
            .any(|l| l.contains("stopped at step 1") && l.contains("isn't running")),
        "{log:#?}"
    );
    let after = &core.schedules(&id).unwrap()[0];
    assert_eq!(after.last_ok, Some(false));
    let message = after.last_message.as_deref().unwrap();
    assert!(
        message.starts_with("Stopped at step 1 (say hi): ") && message.contains("isn't running"),
        "{message}"
    );
}

#[test]
fn a_started_schedule_runs_each_time_the_server_starts() {
    let (_dir, core, id) = setup();
    let mut console = Vec::new();
    let s = core
        .add_schedule(
            &id,
            schedule("After start", When::Started, vec![command("hello")]),
        )
        .unwrap();
    // It can't restart the server it just started.
    let looping = schedule("Loop", When::Started, vec![Step::Restart]);
    assert!(core.add_schedule(&id, looping).is_err());

    core.start(&id).unwrap();
    wait_until(&core, &mut console, 10, |c| {
        c.schedules(&id).unwrap()[0].last_ok.is_some()
    });
    // The echo can arrive after the run is recorded.
    wait_for_line(&core, &mut console, 10, "echo: hello");
    assert_eq!(core.schedules(&id).unwrap()[0].last_ok, Some(true));
    assert!(!core.schedule_running(&id, &s.id));

    core.kill(&id).unwrap();
    wait_until(&core, &mut console, 10, |c| {
        state(c, &id) == ServerState::Offline
    });
}

#[test]
fn games_that_cant_announce_or_count_players_refuse_those_schedules() {
    let (_dir, core, id) = setup();
    let warn = Step::Warn {
        minutes: 5,
        about: "The server restarts".into(),
    };
    let err = core
        .add_schedule(&id, schedule("Warn", When::every(60), vec![warn]))
        .unwrap_err();
    assert!(err.to_string().contains("warn"), "{err}");
    let empty = schedule("Empty", When::Empty { minutes: 10 }, vec![Step::Backup]);
    assert!(core.add_schedule(&id, empty).is_err());
    let quiet = Schedule {
        players: PlayersCondition::None,
        ..schedule("Quiet", When::every(60), vec![Step::Backup])
    };
    assert!(core.add_schedule(&id, quiet).is_err());
    assert!(
        core.schedule_when_problem(&id, &When::Empty { minutes: 10 })
            .is_some()
    );
    assert!(core.schedule_when_problem(&id, &When::Started).is_none());
}

#[test]
fn the_scheduler_runs_due_schedules_and_skips_stopped_servers() {
    let (_dir, core, id) = setup();
    let mut console = Vec::new();
    let backup = core
        .add_schedule(&id, schedule("Backup", When::every(5), vec![Step::Backup]))
        .unwrap();
    let morning = When::daily("08:00", &WEEK);
    let start = core
        .add_schedule(&id, schedule("Morning start", morning, vec![Step::Start]))
        .unwrap();
    let day = NaiveDate::from_ymd_opt(2030, 1, 7).unwrap();

    // 07:55: the backup is due but the server is stopped, so it's skipped.
    core.block_on(core.tick_schedules_at(day.and_hms_opt(7, 55, 0).unwrap()));
    assert!(!core.schedule_running(&id, &backup.id));
    assert!(core.schedules(&id).unwrap()[0].last_run.is_none());

    // 08:00: the start schedule runs although the server is stopped (it starts it);
    // the backup is skipped again, since the server was stopped at that tick.
    core.block_on(core.tick_schedules_at(day.and_hms_opt(8, 0, 0).unwrap()));
    assert!(core.schedules(&id).unwrap()[1].last_run.is_some());
    wait_until(&core, &mut console, 10, |c| {
        state(c, &id) == ServerState::Running && !c.schedule_running(&id, &start.id)
    });
    assert!(core.backups(&id).is_empty());

    // 08:05 with the server running: the backup runs, once.
    core.block_on(core.tick_schedules_at(day.and_hms_opt(8, 5, 0).unwrap()));
    core.block_on(core.tick_schedules_at(day.and_hms_opt(8, 5, 30).unwrap()));
    wait_until(&core, &mut console, 20, |c| {
        !c.schedule_running(&id, &backup.id)
    });
    assert_eq!(core.backups(&id).len(), 1, "{console:#?}");

    core.kill(&id).unwrap();
    wait_until(&core, &mut console, 10, |c| {
        state(c, &id) == ServerState::Offline
    });
}

/// Opened after runs were missed (Raptr closed, the computer asleep): a backup runs
/// once now; anything else is only noted in the activity log.
#[test]
fn missed_runs_are_caught_up_or_noted_at_launch() {
    let (dir, core, id) = setup();
    let daily = When::daily("04:00", &WEEK);
    let mut backup = schedule("Nightly backup", daily.clone(), vec![Step::Backup]);
    backup.only_when_running = false;
    let backup = core.add_schedule(&id, backup).unwrap();
    let mut hello = schedule("Nightly hello", daily, vec![command("hello")]);
    hello.only_when_running = false;
    core.add_schedule(&id, hello).unwrap();
    drop(core);
    // Both last ran the day before.
    let day = NaiveDate::from_ymd_opt(2030, 1, 7).unwrap();
    let paths = raptr_core::storage::paths::Paths::at(dir.path().to_path_buf());
    let mut config = store::load(&paths, &id).unwrap();
    for s in &mut config.schedules {
        s.last_run = chrono::TimeZone::from_local_datetime(
            &chrono::Local,
            &day.pred_opt().unwrap().and_hms_opt(4, 0, 0).unwrap(),
        )
        .earliest();
    }
    store::save(&paths, &config).unwrap();

    let core = Core::new(paths).unwrap();
    let mut console = Vec::new();
    core.block_on(core.tick_schedules_at(day.and_hms_opt(9, 0, 0).unwrap()));
    wait_until(&core, &mut console, 20, |c| {
        !c.schedule_running(&id, &backup.id) && c.backups(&id).len() == 1
    });
    assert!(
        console
            .iter()
            .any(|l| l.contains("missed its run at Jan 7, 4:00 AM")),
        "{console:#?}"
    );
    let log = log(&core, &id);
    assert!(
        log.iter()
            .any(|l| l.starts_with("Schedule \"Nightly hello\" didn't run at Jan 7, 4:00 AM")),
        "{log:#?}"
    );
    // The next minute finds nothing new to catch up on.
    core.block_on(core.tick_schedules_at(day.and_hms_opt(9, 1, 0).unwrap()));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(core.backups(&id).len(), 1);
}

#[test]
fn schedules_are_checked_saved_and_edited() {
    let (_dir, core, id) = setup();
    let unnamed = schedule("", When::every(60), vec![Step::Backup]);
    assert!(core.add_schedule(&id, unnamed).is_err());
    let fast = schedule("Fast", When::every(1), vec![Step::Backup]);
    assert!(core.add_schedule(&id, fast).is_err());
    // The fake game can't announce or count players: no warnings or player templates.
    let templates = core.schedule_templates(&id);
    assert_eq!(templates.len(), 5);
    for t in templates {
        core.add_schedule(&id, t.schedule).unwrap();
    }
    let list = core.schedules(&id).unwrap();
    assert_eq!(list.len(), 5);
    // Saved to raptr.toml and read back.
    let saved = store::load_all(core.paths()).unwrap();
    assert_eq!(saved[0].schedules, list);

    let mut edited = list[0].clone();
    edited.name = "Renamed".into();
    core.update_schedule(&id, edited).unwrap();
    core.set_schedule_enabled(&id, &list[1].id, false).unwrap();
    core.delete_schedule(&id, &list[2].id).unwrap();
    let list = core.schedules(&id).unwrap();
    assert_eq!(list.len(), 4);
    assert_eq!(list[0].name, "Renamed");
    assert!(!list[1].enabled);
}

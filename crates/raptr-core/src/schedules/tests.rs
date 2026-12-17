use super::*;
use chrono::NaiveDate;

fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(y, mo, d)
        .unwrap()
        .and_hms_opt(h, mi, 17)
        .unwrap()
}

fn daily(time: &str, days: &[Weekday]) -> Schedule {
    Schedule {
        id: "s".into(),
        name: "Test".into(),
        when: When::daily(time, days),
        steps: vec![Step::Backup],
        ..Default::default()
    }
}

#[test]
fn daily_on_chosen_weekdays() {
    // 2026-12-07 is a Monday.
    let s = daily("04:00", &WEEK[..5]);
    assert!(s.is_due_at(at(2026, 12, 7, 4, 0)));
    assert!(!s.is_due_at(at(2026, 12, 7, 4, 1)));
    assert!(!s.is_due_at(at(2026, 12, 7, 3, 59)));
    assert!(s.is_due_at(at(2026, 12, 11, 4, 0)), "Friday");
    assert!(!s.is_due_at(at(2026, 12, 12, 4, 0)), "Saturday");
    assert!(!s.is_due_at(at(2026, 12, 13, 4, 0)), "Sunday");
    let evening = daily("18:30", &[Weekday::Sun]);
    assert!(evening.is_due_at(at(2026, 12, 13, 18, 30)));
    assert!(!evening.is_due_at(at(2026, 12, 7, 18, 30)));
}

#[test]
fn disabled_or_no_days_is_never_due() {
    let mut s = daily("04:00", &WEEK);
    s.enabled = false;
    assert!(!s.is_due_at(at(2026, 12, 7, 4, 0)));
    let s = daily("04:00", &[]);
    assert!(!s.is_due_at(at(2026, 12, 7, 4, 0)));
}

#[test]
fn every_n_minutes_counts_from_midnight() {
    let s = Schedule {
        when: When::every(360),
        ..daily("00:00", &WEEK)
    };
    for h in [0, 6, 12, 18] {
        assert!(s.is_due_at(at(2026, 12, 7, h, 0)), "{h}:00");
    }
    assert!(!s.is_due_at(at(2026, 12, 7, 6, 1)));
    assert!(!s.is_due_at(at(2026, 12, 7, 3, 0)));
    let fifteen = Schedule {
        when: When::every(15),
        ..s.clone()
    };
    assert!(fifteen.is_due_at(at(2026, 12, 7, 13, 45)));
    assert!(!fifteen.is_due_at(at(2026, 12, 7, 13, 50)));
    // Too short to be valid: never due.
    let two = Schedule {
        when: When::every(2),
        ..s
    };
    assert!(!two.is_due_at(at(2026, 12, 7, 13, 50)));
}

#[test]
fn last_run_stops_a_second_run_in_the_same_minute() {
    let mut s = daily("04:00", &WEEK);
    let now = at(2026, 12, 7, 4, 0);
    s.last_run = Local.from_local_datetime(&now).earliest();
    assert!(!s.is_due_at(now));
    assert!(!s.is_due_at(now + chrono::Duration::seconds(30)));
    // Yesterday's run doesn't stop today's.
    s.last_run = Local
        .from_local_datetime(&(now - chrono::Duration::days(1)))
        .earliest();
    assert!(s.is_due_at(now));
}

#[test]
fn a_run_missed_while_closed_or_asleep_is_found_once() {
    let mut s = daily("04:00", &WEEK);
    let first = at(2026, 12, 8, 9, 0);
    // Never ran: nothing to catch up on.
    assert_eq!(run::missed_run(&s, None, first), None);
    s.last_run = Local.from_local_datetime(&at(2026, 12, 7, 4, 0)).earliest();
    // Opened at 9:00 the next day: today's 04:00 was missed.
    let missed = run::missed_run(&s, None, first).unwrap();
    assert_eq!(missed.format("%d %H:%M").to_string(), "08 04:00");
    // Raptr ran until 08:00 (and skipped it for a reason of its own): not missed.
    assert_eq!(
        run::missed_run(&s, Some(at(2026, 12, 8, 8, 0)), first),
        None
    );
    // Off, or already run: nothing.
    s.enabled = false;
    assert_eq!(run::missed_run(&s, None, first), None);
    s.enabled = true;
    s.last_run = Local.from_local_datetime(&at(2026, 12, 8, 4, 0)).earliest();
    assert_eq!(run::missed_run(&s, None, first), None);
}

#[test]
fn plain_words() {
    assert_eq!(
        daily("04:00", &WEEK).when.describe(),
        "Every day at 4:00 AM"
    );
    assert_eq!(
        daily("18:30", &WEEK[..5]).when.describe(),
        "Weekdays at 6:30 PM"
    );
    assert_eq!(
        daily("09:05", &WEEK[5..]).when.describe(),
        "Weekends at 9:05 AM"
    );
    assert_eq!(
        daily("12:00", &[Weekday::Mon, Weekday::Wed])
            .when
            .describe(),
        "Mon, Wed at 12:00 PM"
    );
    assert_eq!(When::every(360).describe(), "Every 6 hours");
    assert_eq!(When::every(60).describe(), "Every hour");
    assert_eq!(When::every(45).describe(), "Every 45 minutes");
    assert_eq!(short_duration(240), "4m");
    assert_eq!(short_duration(90), "1m 30s");
}

#[test]
fn validation() {
    assert!(daily("04:00", &WEEK).problem().is_none());
    assert!(daily("4am", &WEEK).problem().unwrap().contains("HH:MM"));
    assert!(daily("04:00", &[]).problem().unwrap().contains("day"));
    let mut s = daily("04:00", &WEEK);
    s.steps = vec![Step::Wait { seconds: 0 }];
    assert!(s.problem().unwrap().starts_with("Step 1"));
    s.steps.clear();
    assert!(s.problem().is_some());
    s.when = When::every(4);
    assert!(s.problem().is_some());
    for (warn, players) in [(true, true), (true, false), (false, true), (false, false)] {
        for t in templates(warn, players) {
            assert!(t.schedule.problem().is_none(), "{t:?}");
            assert!(game_problem(&t.schedule, warn, players).is_none(), "{t:?}");
        }
    }
}

#[test]
fn saves_as_toml() {
    let mut s = templates(true, true).remove(0).schedule;
    s.id = "abc".into();
    s.last_run = Some(Local::now());
    let text = toml::to_string(&s).unwrap();
    let back: Schedule = toml::from_str(&text).unwrap();
    assert_eq!(back, s, "{text}");
}

#[test]
fn next_run_for_daily_and_every() {
    // Monday 2026-12-07, 05:30.
    let now = at(2026, 12, 7, 5, 30);
    let next = |s: &Schedule| s.next_run(now).map(|t| t.format("%d %H:%M").to_string());
    assert_eq!(next(&daily("04:00", &WEEK)).unwrap(), "08 04:00");
    assert_eq!(next(&daily("18:00", &WEEK)).unwrap(), "07 18:00");
    assert_eq!(next(&daily("04:00", &[Weekday::Sun])).unwrap(), "13 04:00");
    let backup = automatic_backup(6);
    assert_eq!(next(&backup).unwrap(), "07 06:00");
    let evening = backup.next_run(at(2026, 12, 7, 18, 0)).unwrap();
    assert_eq!(evening.format("%d %H:%M").to_string(), "08 00:00");
    let off = Schedule {
        enabled: false,
        ..backup
    };
    assert_eq!(next(&off), None);
}

#[test]
fn old_settings_become_schedules_once() {
    let mut config: crate::ServerConfig = toml::from_str(
        "name = \"SMP\"\nrecipe = \"paper\"\nrestart_at = \"4:30\"\n\
         [backups]\nevery_hours = 12\nkeep = 5\n",
    )
    .unwrap();
    assert!(migrate_legacy(&mut config));
    assert_eq!(config.restart_at, None);
    assert_eq!(config.backups.every_hours, None);
    // The old number reads as "keep the newest 5", nothing more.
    assert_eq!(
        config.backups.keep,
        crate::protocol::Retention {
            last: 5,
            daily: 0,
            weekly: 0,
            monthly: 0
        }
    );
    let [restart, backup] = &config.schedules[..] else {
        panic!("{:?}", config.schedules);
    };
    assert_eq!(restart.name, "Daily restart");
    assert_eq!(restart.when, daily_restart("04:30", true).when);
    assert_eq!(restart.steps.last(), Some(&Step::Restart));
    assert!(restart.problem().is_none() && restart.is_restart());
    assert_eq!(backup.name, "Automatic backup");
    assert_eq!(backup.when, When::every(720));
    assert!(backup.problem().is_none() && backup.is_backup());
    assert_ne!(restart.id, backup.id);

    // Saved without the old fields, and nothing to do the next time.
    let text = toml::to_string(&config).unwrap();
    assert!(
        !text.contains("restart_at") && !text.contains("every_hours"),
        "{text}"
    );
    let mut again: crate::ServerConfig = toml::from_str(&text).unwrap();
    assert!(!migrate_legacy(&mut again));
    assert_eq!(again.schedules.len(), 2);

    // Off (0 hours) adds nothing; a time that doesn't parse is dropped.
    let mut off: crate::ServerConfig = toml::from_str(
        "name = \"A\"\nrecipe = \"paper\"\nrestart_at = \"late\"\n[backups]\nevery_hours = 0\n",
    )
    .unwrap();
    assert!(migrate_legacy(&mut off));
    assert!(off.schedules.is_empty());
}

/// The "every N hours" setting is one schedule, changed in place, and off removes it.
#[test]
fn the_backup_frequency_is_one_schedule() {
    let mut schedules: Vec<Schedule> = vec![daily_restart("04:00", false)];
    assert_eq!(backup_every_hours(&schedules), None);

    assert!(set_backup_every(&mut schedules, Some(6)));
    assert_eq!(backup_every_hours(&schedules), Some(6));
    let made = schedules.iter().find(|s| s.is_backup()).unwrap().clone();
    assert_eq!(made.name, "Automatic backup");
    assert!(!made.id.is_empty());

    // Changed in place: same id, no second one.
    assert!(set_backup_every(&mut schedules, Some(24)));
    let backups: Vec<&Schedule> = schedules.iter().filter(|s| s.is_backup()).collect();
    assert_eq!(backups.len(), 1);
    assert_eq!(backups[0].id, made.id);
    assert_eq!(backups[0].name, "Daily backup");
    assert_eq!(backup_every_hours(&schedules), Some(24));
    assert!(!set_backup_every(&mut schedules, Some(24)));

    // Off removes it; the daily restart (which backs up too) stays as it is.
    assert!(set_backup_every(&mut schedules, Some(0)));
    assert_eq!(backup_every_hours(&schedules), None);
    assert_eq!(schedules.len(), 1);
    assert!(schedules[0].is_restart() && schedules[0].enabled);

    // Duplicates (from older versions) become one; a backup at set times is turned off
    // so what's shown is what was set.
    let mut doubled = vec![
        Schedule {
            id: "a".into(),
            ..automatic_backup(6)
        },
        Schedule {
            id: "b".into(),
            ..automatic_backup(6)
        },
        Schedule {
            id: "c".into(),
            name: "Nightly".into(),
            ..daily("03:00", &WEEK)
        },
    ];
    assert_eq!(backup_every_hours(&doubled), Some(6));
    set_backup_every(&mut doubled, Some(12));
    assert_eq!(doubled.len(), 2);
    assert_eq!(doubled[0].id, "a");
    assert!(!doubled[1].enabled);
    assert_eq!(backup_every_hours(&doubled), Some(12));

    // Turned off by hand: setting it again turns it back on.
    doubled[0].enabled = false;
    assert_eq!(backup_every_hours(&doubled), None);
    set_backup_every(&mut doubled, Some(12));
    assert_eq!(backup_every_hours(&doubled), Some(12));
}

/// An old `every_hours` next to the schedule it already became adds no second one.
#[test]
fn old_frequency_never_duplicates_a_schedule() {
    let mut config: crate::ServerConfig = toml::from_str(
        "name = \"SMP\"\nrecipe = \"paper\"\n[backups]\nevery_hours = 12\n\
         [[schedules]]\nid = \"x\"\nname = \"Automatic backup\"\nsteps = [{ type = \"backup\" }]\n\
         [schedules.when]\ntype = \"every\"\nminutes = 360\n",
    )
    .unwrap();
    assert_eq!(config.schedules.len(), 1, "{:?}", config.schedules);
    assert!(migrate_legacy(&mut config));
    assert_eq!(config.schedules.len(), 1);
}

fn timed(when: When) -> Schedule {
    Schedule {
        when,
        ..daily("00:00", &WEEK)
    }
}

/// The next few runs after `now`, as "dd HH:MM".
fn runs(when: &When, now: NaiveDateTime, n: usize) -> Vec<String> {
    when.upcoming(now, chrono::Duration::days(5 * 366), n)
        .iter()
        .map(|t| t.format("%d %H:%M").to_string())
        .collect()
}

fn cron(expr: &str) -> When {
    When::Cron { expr: expr.into() }
}

#[test]
fn cron_parses_fields_lists_ranges_steps_and_names() {
    let c = Cron::parse("*/15 9-17/4 * * mon-FRI").unwrap();
    // Monday 2026-12-07.
    assert!(c.matches(at(2026, 12, 7, 9, 45)));
    assert!(c.matches(at(2026, 12, 7, 13, 0)));
    assert!(c.matches(at(2026, 12, 7, 17, 30)));
    assert!(!c.matches(at(2026, 12, 7, 10, 0)), "10 isn't in 9-17/4");
    assert!(!c.matches(at(2026, 12, 7, 9, 10)));
    assert!(!c.matches(at(2026, 12, 12, 9, 0)), "Saturday");
    let c = Cron::parse("0,30 4 1 jan,Jul *").unwrap();
    assert!(c.matches(at(2027, 1, 1, 4, 30)));
    assert!(c.matches(at(2027, 7, 1, 4, 0)));
    assert!(!c.matches(at(2027, 2, 1, 4, 0)));
    // 0 and 7 are both Sunday.
    for expr in ["0 12 * * 0", "0 12 * * 7", "0 12 * * sun"] {
        let c = Cron::parse(expr).unwrap();
        assert!(c.matches(at(2026, 12, 13, 12, 0)), "{expr}");
        assert!(!c.matches(at(2026, 12, 12, 12, 0)), "{expr}");
    }
    // `5/20` runs from 5 to the end of the range.
    let c = Cron::parse("5/20 * * * *").unwrap();
    assert!(c.matches(at(2026, 12, 7, 1, 45)) && !c.matches(at(2026, 12, 7, 1, 0)));
}

#[test]
fn cron_day_of_month_or_day_of_week() {
    // Both limited: the 13th or any Friday.
    let c = Cron::parse("0 0 13 * 5").unwrap();
    assert!(c.matches(at(2026, 12, 13, 0, 0)), "the 13th, a Sunday");
    assert!(c.matches(at(2026, 12, 11, 0, 0)), "a Friday");
    assert!(!c.matches(at(2026, 12, 12, 0, 0)));
    // Only one limited: just that one.
    let c = Cron::parse("0 0 13 * *").unwrap();
    assert!(!c.matches(at(2026, 12, 11, 0, 0)));
    let c = Cron::parse("0 0 * * 5").unwrap();
    assert!(!c.matches(at(2026, 12, 13, 0, 0)));
}

#[test]
fn cron_next_run_finds_far_dates() {
    let now = at(2026, 12, 7, 5, 30);
    let next = |w: &When| {
        timed(w.clone())
            .next_run(now)
            .map(|t| t.format("%Y-%m-%d %H:%M").to_string())
    };
    assert_eq!(next(&cron("0 12 29 2 *")).unwrap(), "2028-02-29 12:00");
    assert_eq!(next(&cron("30 5 * * *")).unwrap(), "2026-12-08 05:30");
    assert_eq!(next(&cron("31 5 * * *")).unwrap(), "2026-12-07 05:31");
    assert_eq!(next(&cron("0 0 1 1 *")).unwrap(), "2027-01-01 00:00");
    // Never: February 30th.
    assert_eq!(next(&cron("0 0 30 2 *")), None);
    assert_eq!(
        runs(&cron("*/20 6 * * *"), now, 4),
        ["07 06:00", "07 06:20", "07 06:40", "08 06:00"]
    );
    // A run every minute stops at the cap.
    assert_eq!(
        timed(cron("* * * * *"))
            .upcoming(now, chrono::Duration::days(7), 300)
            .len(),
        300
    );
}

#[test]
fn cron_problems_are_sentences() {
    for (expr, want) in [
        ("* * * *", "five parts"),
        ("60 * * * *", "minute"),
        ("* 24 * * *", "hour"),
        ("* * 0 * *", "day of the month"),
        ("* * * 13 *", "month"),
        ("* * * * 8", "day of the week"),
        ("* * * * funday", "isn't a number"),
        ("*/0 * * * *", "step"),
        ("5-1 * * * *", "backwards"),
        ("1,,2 * * * *", "empty"),
    ] {
        let p = cron(expr).problem().unwrap_or_else(|| panic!("{expr}"));
        assert!(p.contains(want) && p.ends_with('.'), "{expr}: {p}");
    }
    assert!(cron("0 4 * * 1-5").problem().is_none());
}

#[test]
fn cron_in_plain_words() {
    for (expr, want) in [
        ("*/15 * * * *", "Every 15 minutes"),
        ("* * * * *", "Every minute"),
        ("0 * * * *", "Every hour"),
        ("30 * * * *", "Every hour at 30 minutes past"),
        ("0 */6 * * *", "Every 6 hours"),
        ("0 4 * * *", "Every day at 4:00 AM"),
        ("30 18 * * 1-5", "Weekdays at 6:30 PM"),
        ("0 9 * * sat,sun", "Weekends at 9:00 AM"),
        ("0 12 * * 1,3", "Mon, Wed at 12:00 PM"),
        ("0 3 1 * *", "Monthly on the 1st at 3:00 AM"),
        ("0 3 1 6 *", "Custom: 0 3 1 6 *"),
        ("0 9-17 * * *", "Custom: 0 9-17 * * *"),
    ] {
        assert_eq!(cron(expr).describe(), want, "{expr}");
    }
}

#[test]
fn every_with_a_window_and_days() {
    let w = When::Every {
        minutes: 90,
        from: Some("09:00".into()),
        until: Some("13:00".into()),
        days: Some(WEEK[..5].to_vec()),
    };
    // Friday 2026-12-11, 10:00.
    assert_eq!(
        runs(&w, at(2026, 12, 11, 10, 0), 4),
        ["11 10:30", "11 12:00", "14 09:00", "14 10:30"]
    );
    let s = timed(w.clone());
    assert!(s.is_due_at(at(2026, 12, 7, 9, 0)));
    assert!(!s.is_due_at(at(2026, 12, 7, 13, 30)), "after the window");
    assert!(!s.is_due_at(at(2026, 12, 12, 9, 0)), "Saturday");
    assert_eq!(
        w.describe(),
        "Every 90 minutes from 9:00 AM to 1:00 PM on weekdays"
    );
    // The end is included.
    let to_the_end = When::Every {
        minutes: 60,
        from: Some("09:00".into()),
        until: Some("11:00".into()),
        days: None,
    };
    assert!(timed(to_the_end).is_due_at(at(2026, 12, 7, 11, 0)));
    // Only a start: counted from it until midnight.
    let from = When::Every {
        minutes: 120,
        from: Some("09:30".into()),
        until: None,
        days: None,
    };
    assert_eq!(
        runs(&from, at(2026, 12, 7, 20, 0), 3),
        ["07 21:30", "07 23:30", "08 09:30"]
    );
    assert_eq!(from.describe(), "Every 2 hours from 9:30 AM");
    // An end before the start, or no days, is a problem.
    let backwards = When::Every {
        minutes: 60,
        from: Some("22:00".into()),
        until: Some("06:00".into()),
        days: None,
    };
    assert!(backwards.problem().unwrap().contains("end time after"));
    let no_days = When::Every {
        minutes: 60,
        from: None,
        until: None,
        days: Some(vec![]),
    };
    assert!(no_days.problem().unwrap().contains("day"));
}

#[test]
fn daily_at_more_times() {
    let w = When::Daily {
        time: "16:00".into(),
        days: vec![Weekday::Mon],
        more_times: vec!["08:00".into(), "12:00".into()],
    };
    assert_eq!(
        runs(&w, at(2026, 12, 7, 9, 0), 4),
        ["07 12:00", "07 16:00", "14 08:00", "14 12:00"]
    );
    assert_eq!(w.describe(), "Mon at 8:00 AM, 12:00 PM and 4:00 PM");
    assert!(timed(w).is_due_at(at(2026, 12, 7, 8, 0)));
    let bad = When::Daily {
        time: "16:00".into(),
        days: WEEK.to_vec(),
        more_times: vec!["noon".into()],
    };
    assert!(bad.problem().unwrap().contains("HH:MM"));
}

#[test]
fn monthly_uses_the_last_day_of_short_months() {
    let w = When::Monthly {
        day: 31,
        time: "03:00".into(),
    };
    let next = |now| {
        timed(w.clone())
            .next_run(now)
            .unwrap()
            .format("%Y-%m-%d %H:%M")
            .to_string()
    };
    assert_eq!(next(at(2027, 2, 1, 0, 0)), "2027-02-28 03:00");
    assert_eq!(next(at(2028, 2, 1, 0, 0)), "2028-02-29 03:00");
    assert_eq!(next(at(2027, 4, 30, 4, 0)), "2027-05-31 03:00");
    assert_eq!(next(at(2026, 12, 31, 3, 0)), "2027-01-31 03:00");
    assert_eq!(
        w.describe(),
        "Monthly on the 31st at 3:00 AM (or the month's last day)"
    );
    assert_eq!(
        When::Monthly {
            day: 2,
            time: "03:00".into()
        }
        .describe(),
        "Monthly on the 2nd at 3:00 AM"
    );
    assert!(
        When::Monthly {
            day: 0,
            time: "03:00".into()
        }
        .problem()
        .is_some()
    );
}

#[test]
fn once_runs_at_its_minute_then_is_done() {
    let w = When::Once {
        at: "2026-12-16T16:00".into(),
    };
    let mut s = timed(w.clone());
    assert!(s.is_due_at(at(2026, 12, 16, 16, 0)));
    assert!(!s.is_due_at(at(2026, 12, 16, 16, 1)));
    assert!(!s.is_due_at(at(2026, 12, 17, 16, 0)));
    assert_eq!(runs(&w, at(2026, 12, 7, 0, 0), 3), ["16 16:00"]);
    assert_eq!(s.next_run(at(2026, 12, 16, 16, 0)), None);
    assert_eq!(w.describe(), "Once on Wed Dec 16 at 4:00 PM");
    // Long past: done.
    s.when = When::Once {
        at: "2020-01-01T00:00".into(),
    };
    assert!(s.status().ends_with("· done"), "{}", s.status());
    s.when = When::Once {
        at: "tomorrow".into(),
    };
    assert!(s.problem().unwrap().contains("YYYY-MM-DD"));
}

#[test]
fn event_triggers_never_run_on_the_clock() {
    for (w, words) in [
        (When::Started, "When the server starts"),
        (When::Crashed, "When the server crashes"),
        (
            When::Empty { minutes: 10 },
            "When nobody's been on for 10 minutes",
        ),
    ] {
        let s = timed(w.clone());
        assert_eq!(w.describe(), words);
        assert_eq!(s.status(), words);
        assert!(!s.is_due_at(at(2026, 12, 7, 0, 0)));
        assert_eq!(s.next_run(at(2026, 12, 7, 0, 0)), None);
        assert!(runs(&w, at(2026, 12, 7, 0, 0), 5).is_empty());
    }
    assert!(When::Empty { minutes: 0 }.problem().is_some());
    assert!(When::Empty { minutes: 1441 }.problem().is_some());
}

#[test]
fn event_triggers_that_would_fight_the_server_are_refused() {
    let mut s = timed(When::Started);
    s.steps = vec![Step::Restart];
    assert!(s.problem().unwrap().contains("starts"));
    s.steps = vec![Step::Backup];
    assert!(s.problem().is_none());
    // Starting again after a crash is fine.
    s.when = When::Crashed;
    s.steps = vec![Step::Start];
    assert!(s.problem().is_none());
    // Empty, but only with someone online, can never run.
    s.when = When::Empty { minutes: 5 };
    s.steps = vec![Step::Backup];
    s.players = PlayersCondition::Some;
    assert!(s.problem().is_some());
}

#[test]
fn new_steps_check_and_summarise() {
    let warn = Step::Warn {
        minutes: 5,
        about: "The server restarts".into(),
    };
    assert_eq!(warn.summary(), "warn 5m: The server restarts");
    assert_eq!(
        Step::WaitForEmpty { max_minutes: 30 }.summary(),
        "wait for empty (≤30m)"
    );
    let mut s = daily("04:00", &WEEK);
    for bad in [
        Step::Warn {
            minutes: 0,
            about: "x".into(),
        },
        Step::Warn {
            minutes: 61,
            about: "x".into(),
        },
        Step::Warn {
            minutes: 5,
            about: " ".into(),
        },
        Step::WaitForEmpty { max_minutes: 0 },
        Step::WaitForEmpty { max_minutes: 1441 },
    ] {
        s.steps = vec![bad.clone()];
        assert!(s.problem().unwrap().starts_with("Step 1"), "{bad:?}");
    }
    // What only some games can do.
    s.steps = vec![warn, Step::Restart];
    assert!(game_problem(&s, false, true).unwrap().contains("warn"));
    assert!(game_problem(&s, true, false).is_none());
    s.steps = vec![Step::WaitForEmpty { max_minutes: 30 }];
    assert!(game_problem(&s, true, false).unwrap().contains("count"));
    s.steps = vec![Step::Backup];
    s.players = PlayersCondition::None;
    assert!(game_problem(&s, true, false).is_some());
    s.players = PlayersCondition::Any;
    s.when = When::Empty { minutes: 5 };
    assert!(game_problem(&s, true, false).is_some());
    assert!(game_problem(&s, false, true).is_none());
}

#[test]
fn a_warning_takes_exactly_its_minutes() {
    let total = |plan: &[(std::time::Duration, Option<String>)]| {
        plan.iter().map(|(d, _)| d.as_secs()).sum::<u64>()
    };
    let plan = run::warn_plan(5, "The server restarts");
    assert_eq!(total(&plan), 300);
    let said: Vec<&str> = plan.iter().filter_map(|(_, t)| t.as_deref()).collect();
    assert_eq!(
        said,
        [
            "The server restarts in 5 minutes.",
            "The server restarts in 1 minute.",
            "The server restarts in 10 seconds."
        ]
    );
    // The 1-minute warning comes 4 minutes in.
    assert_eq!(plan[1].0.as_secs(), 240);
    let one = run::warn_plan(1, "The server stops.");
    assert_eq!(total(&one), 60);
    assert_eq!(one[0].1.as_deref(), Some("The server stops in 1 minute."));
    assert_eq!(one.len(), 3);
}

#[test]
fn players_conditions() {
    use PlayersCondition as P;
    assert_eq!(P::Any.blocks(Some(3)), None);
    assert!(P::None.blocks(Some(1)).is_some());
    assert_eq!(P::None.blocks(Some(0)), None);
    assert!(P::Some.blocks(Some(0)).is_some());
    assert_eq!(P::Some.blocks(Some(2)), None);
    // An unknown count never holds a run back.
    assert_eq!(P::None.blocks(None), None);
    assert_eq!(P::Some.blocks(None), None);
}

#[test]
fn old_raptr_toml_schedules_still_load() {
    #[derive(Deserialize)]
    struct File {
        schedules: Vec<Schedule>,
    }
    let file: File = toml::from_str(
        r#"
[[schedules]]
id = "a"
name = "Daily restart"
enabled = true
only_when_running = true
steps = [{ type = "backup" }, { type = "restart" }]
last_run = "2026-12-01T04:00:00-05:00"

[schedules.when]
type = "daily"
time = "04:00"
days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]

[[schedules]]
id = "b"
name = "Automatic backup"
steps = [{ type = "backup" }]

[schedules.when]
type = "every"
minutes = 360
"#,
    )
    .unwrap();
    let [restart, backup] = &file.schedules[..] else {
        panic!("{:?}", file.schedules);
    };
    assert_eq!(restart.when, When::daily("04:00", &WEEK));
    assert_eq!(restart.players, PlayersCondition::Any);
    assert_eq!(
        (restart.last_ok, restart.last_message.as_deref()),
        (None, None)
    );
    assert!(restart.last_run.is_some());
    assert_eq!(backup.when, When::every(360));
    // Written back the same way: nothing new appears for old schedules.
    let text = toml::to_string(&backup).unwrap();
    for new in ["players", "more_times", "from", "until", "last_ok"] {
        assert!(!text.contains(new), "{text}");
    }
}

#[test]
fn new_kinds_save_as_toml() {
    for when in [
        When::Every {
            minutes: 90,
            from: Some("09:00".into()),
            until: Some("17:00".into()),
            days: Some(vec![Weekday::Mon]),
        },
        When::Monthly {
            day: 15,
            time: "03:00".into(),
        },
        When::Once {
            at: "2026-12-16T16:00".into(),
        },
        cron("0 4 * * 1-5"),
        When::Started,
        When::Crashed,
        When::Empty { minutes: 10 },
    ] {
        let s = Schedule {
            players: PlayersCondition::None,
            last_ok: Some(false),
            last_message: Some("Stopped at step 1 (backup): no".into()),
            ..timed(when)
        };
        let text = toml::to_string(&s).unwrap();
        let back: Schedule = toml::from_str(&text).unwrap();
        assert_eq!(back, s, "{text}");
    }
}

#[test]
fn templates_follow_what_the_game_can_do() {
    let keys =
        |warn, players| -> Vec<&str> { templates(warn, players).iter().map(|t| t.key).collect() };
    assert_eq!(
        keys(true, true),
        [
            "nightly_restart",
            "backups",
            "update",
            "empty_backup",
            "bedtime",
            "morning",
            "empty_restart",
            "announce",
            "after_start"
        ]
    );
    assert_eq!(
        keys(false, false),
        ["nightly_restart", "backups", "update", "bedtime", "morning"]
    );
    let nightly = &templates(true, false)[0].schedule;
    assert_eq!(nightly.name, "Restart every night");
    assert!(matches!(nightly.steps[0], Step::Warn { minutes: 5, .. }));
    assert!(nightly.is_restart());
    assert_eq!(
        templates(false, false)[0].schedule.steps,
        [Step::Backup, Step::Restart]
    );
    // The Settings and Backups helpers keep their names.
    assert_eq!(automatic_backup(6).name, "Automatic backup");
    assert_eq!(daily_restart("04:00", true).name, "Daily restart");
    assert_eq!(automatic_update().name, "Automatic update");
}

// Against a core: players conditions, the empty trigger and how a run went. --------

fn core_with_server() -> (tempfile::TempDir, crate::Core) {
    let dir = tempfile::tempdir().unwrap();
    let paths = crate::storage::paths::Paths::at(dir.path().to_path_buf());
    let config = crate::ServerConfig {
        extra: Default::default(),
        id: "s".into(),
        name: "S".into(),
        recipe: "missing".into(),
        version: String::new(),
        values: Default::default(),
        eula_accepted: false,
        installed: Some(crate::Installed::default()),
        auto_restart: false,
        upnp: false,
        backend: Default::default(),
        autostart: false,
        restart_at: None,
        group: None,
        schedules: Vec::new(),
        modpack: None,
        loader_version: None,
        stop_when_empty_minutes: None,
        domain: None,
        backups: Default::default(),
        install_pending: None,
        blueprint: None,
        java: None,
        ask_before_start: false,
        protected: false,
    };
    crate::storage::store::save(&paths, &config).unwrap();
    let core = crate::Core::new(paths).unwrap();
    core.inner.set_state("s", ServerState::Running, None);
    (dir, core)
}

fn online(core: &crate::Core, n: Option<u32>) {
    core.inner.set_players(
        "s",
        n.map(|online| crate::Players {
            online,
            max: 20,
            names: Vec::new(),
        }),
    );
}

/// Saves a schedule straight to the config, skipping the game checks.
fn save(core: &crate::Core, schedule: Schedule) {
    core.inner
        .modify_config("s", |c| {
            c.schedules.push(schedule);
            Ok(())
        })
        .unwrap();
}

fn get(core: &crate::Core, id: &str) -> Schedule {
    core.schedules("s")
        .unwrap()
        .into_iter()
        .find(|s| s.id == id)
        .unwrap()
}

fn wait_idle(core: &crate::Core, id: &str) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while core.schedule_running("s", id) {
        assert!(std::time::Instant::now() < deadline, "still running");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_players_condition_skips_scheduled_runs() {
    let (_dir, core) = core_with_server();
    save(
        &core,
        Schedule {
            id: "quiet".into(),
            name: "Quiet".into(),
            players: PlayersCondition::None,
            when: When::every(5),
            steps: vec![Step::Wait { seconds: 1 }],
            ..Default::default()
        },
    );
    let day = NaiveDate::from_ymd_opt(2030, 1, 7).unwrap();
    online(&core, Some(2));
    core.block_on(core.tick_schedules_at(day.and_hms_opt(8, 0, 0).unwrap()));
    assert!(
        get(&core, "quiet").last_run.is_none(),
        "someone's on: skipped"
    );
    assert!(!core.schedule_running("s", "quiet"));
    // Unknown counts run anyway.
    online(&core, None);
    core.block_on(core.tick_schedules_at(day.and_hms_opt(8, 5, 0).unwrap()));
    assert!(get(&core, "quiet").last_run.is_some());
    wait_idle(&core, "quiet");
    let done = get(&core, "quiet");
    assert_eq!(done.last_ok, Some(true));
    assert_eq!(done.last_message.as_deref(), Some("Done"));
}

#[test]
fn the_empty_trigger_runs_once_per_empty_stretch() {
    let (_dir, core) = core_with_server();
    save(
        &core,
        Schedule {
            id: "e".into(),
            name: "Empty".into(),
            when: When::Empty { minutes: 10 },
            steps: vec![Step::Wait { seconds: 1 }],
            ..Default::default()
        },
    );
    let set_empty_at = |ago: i64| {
        core.inner
            .set_empty_at("s", Local::now() - chrono::Duration::minutes(ago));
    };
    online(&core, Some(0));
    core.inner.check_empty_servers();
    assert!(get(&core, "e").last_run.is_none(), "not 10 minutes yet");
    set_empty_at(11);
    core.inner.check_empty_servers();
    assert!(get(&core, "e").last_run.is_some());
    wait_idle(&core, "e");
    let first = get(&core, "e").last_run;
    // Still the same stretch: no second run.
    core.inner.check_empty_servers();
    assert_eq!(get(&core, "e").last_run, first);
    // Someone joins and leaves: a new stretch, which runs again once long enough.
    online(&core, Some(1));
    core.inner.check_empty_servers();
    online(&core, Some(0));
    core.inner.check_empty_servers();
    assert_eq!(get(&core, "e").last_run, first);
    // Pretend the new stretch began 10 minutes ago and the last run was before it.
    set_empty_at(10);
    core.inner
        .modify_config("s", |c| {
            c.schedules[0].last_run = Some(Local::now() - chrono::Duration::minutes(30));
            Ok(())
        })
        .unwrap();
    core.inner.check_empty_servers();
    assert!(get(&core, "e").last_run > first);
    wait_idle(&core, "e");
}

#[test]
fn a_crash_runs_crash_schedules_and_a_failed_step_is_remembered() {
    let (_dir, core) = core_with_server();
    save(
        &core,
        Schedule {
            id: "c".into(),
            name: "On crash".into(),
            when: When::Crashed,
            // No process: the command can't be sent, so the run fails.
            steps: vec![Step::Command { text: "x".into() }],
            ..Default::default()
        },
    );
    core.inner
        .set_state("s", ServerState::Crashed, Some("boom".into()));
    assert!(get(&core, "c").last_run.is_some());
    wait_idle(&core, "c");
    let s = get(&core, "c");
    assert_eq!(s.last_ok, Some(false));
    let message = s.last_message.unwrap();
    assert!(message.starts_with("Stopped at step 1 (x): "), "{message}");
}

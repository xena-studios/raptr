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
        when: When::Daily {
            time: time.into(),
            days: days.to_vec(),
        },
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
        when: When::Every { minutes: 360 },
        ..daily("00:00", &WEEK)
    };
    for h in [0, 6, 12, 18] {
        assert!(s.is_due_at(at(2026, 12, 7, h, 0)), "{h}:00");
    }
    assert!(!s.is_due_at(at(2026, 12, 7, 6, 1)));
    assert!(!s.is_due_at(at(2026, 12, 7, 3, 0)));
    let fifteen = Schedule {
        when: When::Every { minutes: 15 },
        ..s.clone()
    };
    assert!(fifteen.is_due_at(at(2026, 12, 7, 13, 45)));
    assert!(!fifteen.is_due_at(at(2026, 12, 7, 13, 50)));
    // Too short to be valid: never due.
    let two = Schedule {
        when: When::Every { minutes: 2 },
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
    assert_eq!(When::Every { minutes: 360 }.describe(), "Every 6 hours");
    assert_eq!(When::Every { minutes: 60 }.describe(), "Every hour");
    assert_eq!(When::Every { minutes: 45 }.describe(), "Every 45 minutes");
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
    s.when = When::Every { minutes: 4 };
    assert!(s.problem().is_some());
    for t in templates(true) {
        assert!(t.problem().is_none(), "{t:?}");
    }
}

#[test]
fn saves_as_toml() {
    let mut s = templates(true).remove(0);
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
    assert_eq!(backup.when, When::Every { minutes: 720 });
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

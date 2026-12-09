//! Which automatic backups to keep: grandfather-father-son. A backup stays if any rule
//! keeps it: the newest `last`; the newest of each of the `daily` most recent days that
//! have a backup; likewise for `weekly` (ISO weeks) and `monthly`. Manual backups never
//! reach this: they're only deleted by hand.

use std::collections::HashSet;

use chrono::{DateTime, Datelike, Local};

use crate::protocol::Retention;

/// What this computer keeps of a new server's automatic backups.
pub const LOCAL_DEFAULT: Retention = Retention {
    last: 6,
    daily: 7,
    weekly: 4,
    monthly: 0,
};

/// What a destination keeps of a server's automatic backups, unless the server says.
pub const DESTINATION_DEFAULT: Retention = Retention {
    last: 3,
    daily: 14,
    weekly: 8,
    monthly: 6,
};

/// Whether the rules keep nothing at all (which would delete each automatic backup
/// as soon as it's made).
pub fn keeps_nothing(r: &Retention) -> bool {
    r.last == 0 && r.daily == 0 && r.weekly == 0 && r.monthly == 0
}

/// Reads `keep` from a server's settings: rules, or a number from older versions
/// (keep the newest N), so a server that kept 10 still keeps its 10 newest.
pub fn deserialize_keep<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Retention, D::Error> {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Keep {
        Count(u32),
        Rules(Retention),
    }
    Ok(match serde::Deserialize::deserialize(d)? {
        Keep::Count(last) => Retention {
            last,
            daily: 0,
            weekly: 0,
            monthly: 0,
        },
        Keep::Rules(rules) => rules,
    })
}

/// The names of the backups to keep, out of `backups` (name, when it was made; any
/// order).
pub fn keep<'a>(
    backups: impl IntoIterator<Item = (&'a str, DateTime<Local>)>,
    r: &Retention,
) -> HashSet<&'a str> {
    let mut sorted: Vec<(&str, DateTime<Local>)> = backups.into_iter().collect();
    // Newest first; the name breaks ties so the choice never depends on input order.
    sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(a.0)));

    let mut kept: HashSet<&str> = sorted.iter().take(r.last as usize).map(|b| b.0).collect();
    let mut bucket = |count: u32, key: &dyn Fn(&DateTime<Local>) -> (i32, u32)| {
        let mut seen: Vec<(i32, u32)> = Vec::new();
        for (name, created) in &sorted {
            if seen.len() >= count as usize {
                break;
            }
            let k = key(created);
            if !seen.contains(&k) {
                seen.push(k);
                kept.insert(name);
            }
        }
    };
    bucket(r.daily, &|t| (t.year(), t.ordinal()));
    bucket(r.weekly, &|t| {
        let w = t.iso_week();
        (w.year(), w.week())
    });
    bucket(r.monthly, &|t| (t.year(), t.month()));
    kept
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    fn at(y: i32, m: u32, d: u32, h: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(y, m, d, h, 0, 0).unwrap()
    }

    fn rules(last: u32, daily: u32, weekly: u32, monthly: u32) -> Retention {
        Retention {
            last,
            daily,
            weekly,
            monthly,
        }
    }

    fn sorted(set: HashSet<&str>) -> Vec<&str> {
        let mut v: Vec<&str> = set.into_iter().collect();
        v.sort_unstable();
        v
    }

    #[test]
    fn keeps_the_newest_few() {
        let names: Vec<String> = (0..10).map(|n| format!("b{n}")).collect();
        let backups = names
            .iter()
            .enumerate()
            .map(|(n, name)| (name.as_str(), at(2026, 12, 1, n as u32)));
        assert_eq!(
            sorted(keep(backups, &rules(3, 0, 0, 0))),
            ["b7", "b8", "b9"]
        );
    }

    #[test]
    fn keeps_one_per_day_week_and_month() {
        // Every 6 hours for 70 days, newest Dec 9 2026 18:00.
        // (By wall-clock date, so a daylight saving change doesn't shift the hours.)
        let mut backups: Vec<(String, DateTime<Local>)> = Vec::new();
        let start = chrono::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        for day in 0..70 {
            let date = start + chrono::Duration::days(day);
            for hour in [0, 6, 12, 18] {
                let t = at(date.year(), date.month(), date.day(), hour);
                backups.push((t.format("%m-%d_%H").to_string(), t));
            }
        }
        let input = || backups.iter().map(|(n, t)| (n.as_str(), *t));

        // Daily: the last backup of each of the 3 newest days.
        assert_eq!(
            sorted(keep(input(), &rules(0, 3, 0, 0))),
            ["12-07_18", "12-08_18", "12-09_18"]
        );
        // Last 2 plus daily 2: the newest day's backup is in both.
        assert_eq!(
            sorted(keep(input(), &rules(2, 2, 0, 0))),
            ["12-08_18", "12-09_12", "12-09_18"]
        );
        // Weekly: the newest of each ISO week (weeks end on Sunday). Dec 9 2026 is a
        // Wednesday; Dec 6 and Nov 29 are Sundays.
        assert_eq!(
            sorted(keep(input(), &rules(0, 0, 3, 0))),
            ["11-29_18", "12-06_18", "12-09_18"]
        );
        // Monthly: the newest of each month.
        assert_eq!(
            sorted(keep(input(), &rules(0, 0, 0, 3))),
            ["10-31_18", "11-30_18", "12-09_18"]
        );
        // More months asked for than there are: one per month there is.
        assert_eq!(keep(input(), &rules(0, 0, 0, 12)).len(), 3);
        // Rules overlap rather than add up.
        let all = keep(input(), &rules(6, 7, 4, 0));
        assert!(all.len() < 6 + 7 + 4);
        assert!(all.contains("12-09_18"));
    }

    #[test]
    fn days_without_backups_dont_count() {
        // Backups on Dec 1, 5 and 9 only: daily 2 keeps the 9th and the 5th.
        let backups = [
            ("a", at(2026, 12, 1, 10)),
            ("b", at(2026, 12, 5, 10)),
            ("c", at(2026, 12, 5, 11)),
            ("d", at(2026, 12, 9, 10)),
        ];
        assert_eq!(sorted(keep(backups, &rules(0, 2, 0, 0))), ["c", "d"]);
    }

    #[test]
    fn nothing_kept_with_no_rules() {
        let backups = [("a", at(2026, 12, 1, 10))];
        assert!(keep(backups, &rules(0, 0, 0, 0)).is_empty());
        assert!(keeps_nothing(&rules(0, 0, 0, 0)));
        assert!(!keeps_nothing(&LOCAL_DEFAULT));
    }
}

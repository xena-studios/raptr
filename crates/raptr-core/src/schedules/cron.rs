//! A small five-field cron parser: minute hour day-of-month month day-of-week, with
//! `*`, numbers, lists (`1,15`), ranges (`1-5`), steps (`*/15`, `9-17/2`) and names
//! (`mon`, `jan`). Day of week 0 and 7 are both Sunday. When both the day of month and
//! the day of week are limited, a day matching either one counts, as in standard cron.

use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Weekday};

const DAY_NAMES: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
const MONTH_NAMES: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// A parsed cron expression. Each field is a bit set of the values it allows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cron {
    minutes: u64,
    hours: u32,
    /// Bits 1 to 31.
    month_days: u32,
    /// Bits 1 to 12.
    months: u16,
    /// Bits 0 (Sunday) to 6.
    week_days: u8,
    /// The day-of-month field starts with `*`, so it doesn't limit the day.
    any_month_day: bool,
    /// The day-of-week field starts with `*`.
    any_week_day: bool,
}

/// One field's name (for messages), its range and the names it takes.
struct Field {
    name: &'static str,
    min: u32,
    max: u32,
    names: &'static [&'static str],
    /// The number the first name stands for (0 for days, 1 for months).
    first_name: u32,
}

const FIELDS: [Field; 5] = [
    Field {
        name: "minute",
        min: 0,
        max: 59,
        names: &[],
        first_name: 0,
    },
    Field {
        name: "hour",
        min: 0,
        max: 23,
        names: &[],
        first_name: 0,
    },
    Field {
        name: "day of the month",
        min: 1,
        max: 31,
        names: &[],
        first_name: 0,
    },
    Field {
        name: "month",
        min: 1,
        max: 12,
        names: &MONTH_NAMES,
        first_name: 1,
    },
    Field {
        name: "day of the week",
        min: 0,
        max: 7,
        names: &DAY_NAMES,
        first_name: 0,
    },
];

impl Field {
    fn value(&self, text: &str) -> Result<u32, String> {
        let lower = text.to_ascii_lowercase();
        if let Some(i) = self.names.iter().position(|n| *n == lower) {
            return Ok(i as u32 + self.first_name);
        }
        let n: u32 = text.parse().map_err(|_| {
            format!(
                "The {} part of the cron expression has \"{text}\", which isn't a number.",
                self.name
            )
        })?;
        if n < self.min || n > self.max {
            return Err(format!(
                "The {} part of the cron expression has {n}; use {} to {}.",
                self.name, self.min, self.max
            ));
        }
        Ok(n)
    }

    /// The values `text` allows, as a bit set.
    fn parse(&self, text: &str) -> Result<u64, String> {
        let mut bits = 0u64;
        for part in text.split(',') {
            let (range, step) = match part.split_once('/') {
                Some((range, step)) => {
                    let step: u32 = step.parse().ok().filter(|s| *s > 0).ok_or_else(|| {
                        format!(
                            "The {} part of the cron expression has a step (\"/{step}\") that isn't a number above 0.",
                            self.name
                        )
                    })?;
                    (range, step)
                }
                None => (part, 1),
            };
            let (from, to) = if range == "*" {
                (self.min, self.max)
            } else if let Some((a, b)) = range.split_once('-') {
                (self.value(a)?, self.value(b)?)
            } else if range.is_empty() {
                return Err(format!(
                    "The {} part of the cron expression has an empty item.",
                    self.name
                ));
            } else {
                let a = self.value(range)?;
                // `5/15` means from 5 to the end, every 15.
                (a, if step > 1 { self.max } else { a })
            };
            if from > to {
                return Err(format!(
                    "The {} part of the cron expression has a range that runs backwards ({range}).",
                    self.name
                ));
            }
            for v in (from..=to).step_by(step as usize) {
                bits |= 1 << v;
            }
        }
        Ok(bits)
    }
}

impl Cron {
    /// Parses "minute hour day-of-month month day-of-week". The error is a sentence
    /// for the user.
    pub fn parse(expr: &str) -> Result<Self, String> {
        let parts: Vec<&str> = expr.split_whitespace().collect();
        let [minute, hour, dom, month, dow] = parts[..] else {
            return Err(
                "Write the cron expression as five parts: minute hour day month weekday, like \"0 4 * * *\"."
                    .into(),
            );
        };
        let mut week_days = FIELDS[4].parse(dow)?;
        // 7 is Sunday too.
        if week_days & (1 << 7) != 0 {
            week_days = (week_days | 1) & !(1 << 7);
        }
        Ok(Self {
            minutes: FIELDS[0].parse(minute)?,
            hours: FIELDS[1].parse(hour)? as u32,
            month_days: FIELDS[2].parse(dom)? as u32,
            months: FIELDS[3].parse(month)? as u16,
            week_days: week_days as u8,
            any_month_day: dom.starts_with('*'),
            any_week_day: dow.starts_with('*'),
        })
    }

    fn day_matches(&self, date: NaiveDate) -> bool {
        if self.months & (1 << date.month()) == 0 {
            return false;
        }
        let dom = self.month_days & (1 << date.day()) != 0;
        let dow = self.week_days & (1 << date.weekday().num_days_from_sunday()) != 0;
        match (self.any_month_day, self.any_week_day) {
            (true, true) => true,
            (true, false) => dow,
            (false, true) => dom,
            (false, false) => dom || dow,
        }
    }

    /// Whether it falls on the minute `t`.
    pub fn matches(&self, t: NaiveDateTime) -> bool {
        self.minutes & (1 << t.minute()) != 0
            && self.hours & (1 << t.hour()) != 0
            && self.day_matches(t.date())
    }

    /// The first minute at or after `start` (a whole minute) it matches, looking up to
    /// about 4 years ahead: day by day, then hour, then minute.
    pub fn next_at_or_after(&self, start: NaiveDateTime) -> Option<NaiveDateTime> {
        let mut date = start.date();
        for _ in 0..(4 * 366 + 1) {
            if self.day_matches(date) {
                let from = if date == start.date() {
                    start.time()
                } else {
                    NaiveTime::MIN
                };
                if let Some(t) = self.first_time_from(from) {
                    return Some(date.and_time(t));
                }
            }
            date = date.succ_opt()?;
        }
        None
    }

    /// The days of the week it allows, Monday first.
    pub fn week_days(&self) -> Vec<Weekday> {
        super::WEEK
            .into_iter()
            .filter(|d| self.week_days & (1 << d.num_days_from_sunday()) != 0)
            .collect()
    }

    fn first_time_from(&self, from: NaiveTime) -> Option<NaiveTime> {
        for h in from.hour()..24 {
            if self.hours & (1 << h) == 0 {
                continue;
            }
            let first = if h == from.hour() { from.minute() } else { 0 };
            if let Some(m) = (first..60).find(|m| self.minutes & (1 << m) != 0) {
                return NaiveTime::from_hms_opt(h, m, 0);
            }
        }
        None
    }
}

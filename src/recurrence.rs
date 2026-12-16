//! Recurrence grammar: how often an obligation comes due.
//!
//! Grammar (case-insensitive, whitespace-tolerant):
//! `monthly <1-31>` · `weekly <mon..sun>` · `yearly <MM-DD>` ·
//! `every <N> <days|weeks|months> from <YYYY-MM-DD>` · `once <YYYY-MM-DD>`

use std::fmt;
use std::str::FromStr;

use chrono::{Datelike, Days, Months, NaiveDate, Weekday};

mod series;
pub use series::{day_bit, End, MonthDay, Pattern, Series, WEEKDAYS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Days,
    Weeks,
    Months,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Schedule {
    Repeat(Series),
    Monthly { day: u32 },
    Weekly { weekday: Weekday },
    Yearly { month: u32, day: u32 },
    Every { n: u32, unit: Unit, from: NaiveDate },
    Once { date: NaiveDate },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleError(pub String);

impl fmt::Display for ScheduleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ScheduleError {}

const FORMS: &str = "expected one of: monthly <day>, weekly <mon..sun>, yearly <MM-DD>, \
every <N> <days|weeks|months> from <YYYY-MM-DD>, once <YYYY-MM-DD>";

fn err(msg: impl Into<String>) -> ScheduleError {
    ScheduleError(msg.into())
}

fn parse_date(s: &str) -> Result<NaiveDate, ScheduleError> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| err(format!("'{s}' is not a date (YYYY-MM-DD)")))
}

fn parse_weekday(s: &str) -> Result<Weekday, ScheduleError> {
    Ok(match s {
        "mon" => Weekday::Mon,
        "tue" => Weekday::Tue,
        "wed" => Weekday::Wed,
        "thu" => Weekday::Thu,
        "fri" => Weekday::Fri,
        "sat" => Weekday::Sat,
        "sun" => Weekday::Sun,
        _ => return Err(err(format!("'{s}' is not a weekday (mon, tue, wed, thu, fri, sat, sun)"))),
    })
}

impl FromStr for Schedule {
    type Err = ScheduleError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.trim().starts_with("repeat ") {
            return Ok(Self::Repeat(s.parse()?));
        }
        let lower = s.trim().to_ascii_lowercase();
        let w: Vec<&str> = lower.split_whitespace().collect();
        match w.as_slice() {
            ["monthly", day] => {
                let day: u32 = day.parse().map_err(|_| err(format!("'{day}' is not a day of month")))?;
                if !(1..=31).contains(&day) {
                    return Err(err("day of month must be 1-31"));
                }
                Ok(Schedule::Monthly { day })
            }
            ["weekly", wd] => Ok(Schedule::Weekly { weekday: parse_weekday(wd)? }),
            ["yearly", md] => {
                let (m, d) = md.split_once('-').ok_or_else(|| err("yearly needs MM-DD"))?;
                let month: u32 = m.parse().map_err(|_| err("yearly needs MM-DD"))?;
                let day: u32 = d.parse().map_err(|_| err("yearly needs MM-DD"))?;
                // Validate against a leap year so 02-29 is allowed.
                if NaiveDate::from_ymd_opt(2000, month, day).is_none() {
                    return Err(err(format!("'{md}' is not a valid month-day")));
                }
                Ok(Schedule::Yearly { month, day })
            }
            ["every", n, unit, "from", date] => {
                let n: u32 = n.parse().map_err(|_| err(format!("'{n}' is not a number")))?;
                if n == 0 {
                    return Err(err("every N needs N of at least 1"));
                }
                let unit = match *unit {
                    "day" | "days" => Unit::Days,
                    "week" | "weeks" => Unit::Weeks,
                    "month" | "months" => Unit::Months,
                    other => return Err(err(format!("'{other}' is not a unit (days, weeks, months)"))),
                };
                Ok(Schedule::Every { n, unit, from: parse_date(date)? })
            }
            ["once", date] => Ok(Schedule::Once { date: parse_date(date)? }),
            _ => Err(err(format!("can't read schedule '{}'; {FORMS}", s.trim()))),
        }
    }
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (ny, nm) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    NaiveDate::from_ymd_opt(ny, nm, 1).unwrap().pred_opt().unwrap().day()
}

/// Date in the given month with `day` clamped to the month's last day.
fn clamped(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day.min(days_in_month(year, month))).unwrap()
}

fn next_month(year: i32, month: u32) -> (i32, u32) {
    if month == 12 { (year + 1, 1) } else { (year, month + 1) }
}

impl Schedule {
    /// The first occurrence on or after `d`, or `None` if there is none.
    pub fn next_on_or_after(&self, d: NaiveDate) -> Option<NaiveDate> {
        match *self {
            Schedule::Repeat(ref series) => series.next_on_or_after(d),
            Schedule::Monthly { day } => {
                let this = clamped(d.year(), d.month(), day);
                if this >= d {
                    return Some(this);
                }
                let (y, m) = next_month(d.year(), d.month());
                Some(clamped(y, m, day))
            }
            Schedule::Weekly { weekday } => {
                let ahead = (7 + weekday.num_days_from_monday() - d.weekday().num_days_from_monday()) % 7;
                d.checked_add_days(Days::new(ahead as u64))
            }
            Schedule::Yearly { month, day } => {
                let this = clamped(d.year(), month, day);
                if this >= d {
                    return Some(this);
                }
                Some(clamped(d.year() + 1, month, day))
            }
            Schedule::Every { n, unit, from } => {
                if d <= from {
                    return Some(from);
                }
                match unit {
                    Unit::Days | Unit::Weeks => {
                        let step = n as i64 * if unit == Unit::Weeks { 7 } else { 1 };
                        let diff = (d - from).num_days();
                        let k = (diff + step - 1) / step;
                        from.checked_add_days(Days::new((k * step) as u64))
                    }
                    Unit::Months => {
                        let diff = (d.year() - from.year()) * 12 + d.month() as i32 - from.month() as i32;
                        let mut k = (diff.max(0) as u32) / n;
                        loop {
                            let occ = from.checked_add_months(Months::new(k * n))?;
                            if occ >= d {
                                return Some(occ);
                            }
                            k += 1;
                        }
                    }
                }
            }
            Schedule::Once { date } => (date >= d).then_some(date),
        }
    }

    /// Days before the target date an item starts showing as "due soon",
    /// when the item doesn't set `lead` itself.
    pub fn default_lead(&self) -> u32 {
        match *self {
            Schedule::Repeat(ref series) => match series.pattern {
                Pattern::Daily if series.interval <= 7 => 2,
                Pattern::Daily => 7,
                Pattern::Weekly { .. } if series.interval == 1 => 2,
                Pattern::Monthly { .. } if series.interval == 1 => 7,
                Pattern::Weekly { .. } => 7,
                Pattern::Monthly { .. } | Pattern::Yearly { .. } => 14,
            },
            Schedule::Monthly { .. } | Schedule::Once { .. } => 7,
            Schedule::Weekly { .. } => 2,
            Schedule::Yearly { .. } => 14,
            Schedule::Every { n, unit, .. } => match unit {
                Unit::Months if n >= 2 => 14,
                Unit::Months => 7,
                Unit::Weeks if n == 1 => 2,
                Unit::Weeks => 7,
                Unit::Days if n <= 7 => 2,
                Unit::Days => 7,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, Weekday};

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }
    fn p(s: &str) -> Schedule {
        s.parse().unwrap()
    }

    #[test]
    fn parses_all_forms() {
        assert_eq!(p("monthly 1"), Schedule::Monthly { day: 1 });
        assert_eq!(p("  Monthly   10 "), Schedule::Monthly { day: 10 });
        assert_eq!(p("weekly mon"), Schedule::Weekly { weekday: Weekday::Mon });
        assert_eq!(p("yearly 04-15"), Schedule::Yearly { month: 4, day: 15 });
        assert_eq!(
            p("every 6 months from 2026-06-01"),
            Schedule::Every { n: 6, unit: Unit::Months, from: d(2026, 6, 1) }
        );
        assert_eq!(p("every 1 week from 2026-01-05"), Schedule::Every { n: 1, unit: Unit::Weeks, from: d(2026, 1, 5) });
        assert_eq!(p("every 10 days from 2026-01-05"), Schedule::Every { n: 10, unit: Unit::Days, from: d(2026, 1, 5) });
        assert_eq!(p("once 2026-12-24"), Schedule::Once { date: d(2026, 12, 24) });
    }

    #[test]
    fn rejects_bad_input() {
        for s in [
            "", "monthly 0", "monthly 32", "monthly", "fortnightly", "weekly funday", "yearly 13-01",
            "yearly 02-30", "every 0 months from 2026-01-01", "every 2 months", "every 2 years from 2026-01-01",
            "once tomorrow", "monthly 1 extra",
        ] {
            assert!(s.parse::<Schedule>().is_err(), "{s:?} should be rejected");
        }
    }

    #[test]
    fn monthly_clamps_to_month_end() {
        let s = p("monthly 31");
        assert_eq!(s.next_on_or_after(d(2026, 2, 1)), Some(d(2026, 2, 28)));
        assert_eq!(s.next_on_or_after(d(2026, 3, 1)), Some(d(2026, 3, 31)));
    }

    #[test]
    fn monthly_same_day_counts() {
        let s = p("monthly 1");
        assert_eq!(s.next_on_or_after(d(2026, 12, 1)), Some(d(2026, 12, 1)));
        assert_eq!(s.next_on_or_after(d(2026, 12, 2)), Some(d(2027, 1, 1)));
    }

    #[test]
    fn weekly_next() {
        let s = p("weekly mon");
        assert_eq!(s.next_on_or_after(d(2026, 11, 25)), Some(d(2026, 11, 30)));
        assert_eq!(s.next_on_or_after(d(2026, 11, 30)), Some(d(2026, 11, 30)));
    }

    #[test]
    fn yearly_next_and_leap_clamp() {
        assert_eq!(p("yearly 04-15").next_on_or_after(d(2026, 11, 25)), Some(d(2027, 4, 15)));
        let leap = p("yearly 02-29");
        assert_eq!(leap.next_on_or_after(d(2027, 1, 1)), Some(d(2027, 2, 28)));
        assert_eq!(leap.next_on_or_after(d(2028, 1, 1)), Some(d(2028, 2, 29)));
    }

    #[test]
    fn every_months_anchor_based() {
        let s = p("every 6 months from 2026-06-01");
        assert_eq!(s.next_on_or_after(d(2026, 11, 25)), Some(d(2026, 12, 1)));
        assert_eq!(s.next_on_or_after(d(2026, 6, 1)), Some(d(2026, 6, 1)));
        assert_eq!(s.next_on_or_after(d(2026, 1, 1)), Some(d(2026, 6, 1)));
        let m = p("every 1 month from 2026-01-31");
        assert_eq!(m.next_on_or_after(d(2026, 3, 1)), Some(d(2026, 3, 31)));
        assert_eq!(m.next_on_or_after(d(2026, 2, 1)), Some(d(2026, 2, 28)));
    }

    #[test]
    fn every_weeks_and_days() {
        assert_eq!(p("every 2 weeks from 2026-11-02").next_on_or_after(d(2026, 11, 17)), Some(d(2026, 11, 30)));
        assert_eq!(p("every 10 days from 2026-11-01").next_on_or_after(d(2026, 11, 12)), Some(d(2026, 11, 21)));
    }

    #[test]
    fn once_after_date_is_none() {
        let s = p("once 2026-12-24");
        assert_eq!(s.next_on_or_after(d(2026, 12, 24)), Some(d(2026, 12, 24)));
        assert_eq!(s.next_on_or_after(d(2026, 12, 25)), None);
    }

    #[test]
    fn default_leads() {
        assert_eq!(p("monthly 1").default_lead(), 7);
        assert_eq!(p("weekly mon").default_lead(), 2);
        assert_eq!(p("yearly 04-15").default_lead(), 14);
        assert_eq!(p("once 2026-12-24").default_lead(), 7);
        assert_eq!(p("every 6 months from 2026-06-01").default_lead(), 14);
        assert_eq!(p("every 1 month from 2026-06-01").default_lead(), 7);
        assert_eq!(p("every 1 week from 2026-06-01").default_lead(), 2);
        assert_eq!(p("every 3 weeks from 2026-06-01").default_lead(), 7);
        assert_eq!(p("every 5 days from 2026-06-01").default_lead(), 2);
        assert_eq!(p("every 30 days from 2026-06-01").default_lead(), 7);
    }
}

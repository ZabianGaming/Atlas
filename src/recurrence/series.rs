use std::fmt;
use std::str::FromStr;

use chrono::{Datelike, Days, Months, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};

use super::{clamped, err, ScheduleError};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Series {
    pub start: NaiveDate,
    pub interval: u32,
    pub pattern: Pattern,
    pub end: End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pattern {
    Daily,
    Weekly { days: u8 },
    Monthly { on: MonthDay },
    Yearly { month: u32, on: MonthDay },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MonthDay {
    Day(u32),
    Weekday { ordinal: u32, day: Weekday },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    Never,
    On(NaiveDate),
    After(u32),
}

pub const WEEKDAYS: [Weekday; 7] = [
    Weekday::Mon,
    Weekday::Tue,
    Weekday::Wed,
    Weekday::Thu,
    Weekday::Fri,
    Weekday::Sat,
    Weekday::Sun,
];

pub fn day_bit(day: Weekday) -> u8 {
    1 << day.num_days_from_monday()
}

fn supported(date: NaiveDate) -> bool {
    (1..=9999).contains(&date.year())
}

impl MonthDay {
    fn in_month(self, year: i32, month: u32) -> NaiveDate {
        match self {
            Self::Day(day) => clamped(year, month, day),
            Self::Weekday { ordinal: 5, day } => {
                let last = clamped(year, month, 31);
                last - Days::new(u64::from((last.weekday() as u32 + 7 - day as u32) % 7))
            }
            Self::Weekday { ordinal, day } => {
                let first = clamped(year, month, 1);
                first
                    + Days::new(u64::from(
                        (day as u32 + 7 - first.weekday() as u32) % 7 + 7 * (ordinal - 1),
                    ))
            }
        }
    }

    fn valid(self) -> bool {
        match self {
            Self::Day(day) => (1..=31).contains(&day),
            Self::Weekday { ordinal, .. } => (1..=5).contains(&ordinal),
        }
    }

    fn label(self) -> String {
        match self {
            Self::Day(day) => format!("day {day}"),
            Self::Weekday { ordinal, day } => {
                let order = ["first", "second", "third", "fourth", "last"][ordinal as usize - 1];
                format!("the {order} {day}")
            }
        }
    }
}

impl Series {
    pub fn validate(&self) -> Result<(), ScheduleError> {
        if !supported(self.start) || self.interval == 0 {
            return Err(err(
                "Enter a valid start date and a repeat interval of at least 1.",
            ));
        }
        match self.pattern {
            Pattern::Weekly { days } if !(1..=127).contains(&days) => {
                return Err(err("Select at least one weekday."))
            }
            Pattern::Monthly { on } if !on.valid() => {
                return Err(err("Enter a valid day of the month."))
            }
            Pattern::Yearly { month, on } if !(1..=12).contains(&month) || !on.valid() => {
                return Err(err("Enter a valid month and day."))
            }
            Pattern::Yearly {
                month,
                on: MonthDay::Day(day),
            } if NaiveDate::from_ymd_opt(2000, month, day).is_none() => {
                return Err(err("That day does not occur in the selected month."))
            }
            _ => {}
        }
        if matches!(self.end, End::After(0)) {
            return Err(err("Enter at least one occurrence."));
        }
        if matches!(self.end, End::On(date) if !supported(date) || date < self.start) {
            return Err(err("The end date must be on or after the start date."));
        }
        if self.next_on_or_after(self.start).is_none() {
            return Err(err("The selected date range has no occurrences."));
        }
        Ok(())
    }

    fn week_anchor(&self) -> NaiveDate {
        self.start - Days::new(u64::from(self.start.weekday().num_days_from_monday()))
    }

    fn period_at(&self, date: NaiveDate) -> u64 {
        let distance = match self.pattern {
            Pattern::Daily => (date - self.start).num_days(),
            Pattern::Weekly { .. } => (date - self.week_anchor()).num_days() / 7,
            Pattern::Monthly { .. } => i64::from(
                (date.year() - self.start.year()) * 12 + date.month() as i32
                    - self.start.month() as i32,
            ),
            Pattern::Yearly { .. } => i64::from(date.year() - self.start.year()),
        };
        distance.max(0) as u64 / u64::from(self.interval)
    }

    fn day_in_period(&self, period: u64, index: u32) -> Option<NaiveDate> {
        let step = period.checked_mul(u64::from(self.interval))?;
        let date = match self.pattern {
            Pattern::Daily => self.start.checked_add_days(Days::new(step))?,
            Pattern::Weekly { days } => {
                let day = WEEKDAYS
                    .into_iter()
                    .filter(|day| days & day_bit(*day) != 0)
                    .nth(index as usize)?;
                self.week_anchor().checked_add_days(Days::new(
                    step.checked_mul(7)? + u64::from(day.num_days_from_monday()),
                ))?
            }
            Pattern::Monthly { on } => {
                let month = self
                    .start
                    .with_day(1)?
                    .checked_add_months(Months::new(step.try_into().ok()?))?;
                on.in_month(month.year(), month.month())
            }
            Pattern::Yearly { month, on } => {
                let year = self.start.year().checked_add(i32::try_from(step).ok()?)?;
                if year > 9999 {
                    return None;
                }
                on.in_month(year, month)
            }
        };
        supported(date).then_some(date)
    }

    fn period_size(&self) -> u32 {
        match self.pattern {
            Pattern::Weekly { days } => days.count_ones(),
            _ => 1,
        }
    }

    fn skipped_at_start(&self) -> u64 {
        (0..self.period_size())
            .take_while(|i| {
                self.day_in_period(0, *i)
                    .is_some_and(|date| date < self.start)
            })
            .count() as u64
    }

    pub fn next_on_or_after(&self, date: NaiveDate) -> Option<NaiveDate> {
        let lower = date.max(self.start);
        let period = self.period_at(lower);
        let size = self.period_size();
        let skipped = self.skipped_at_start();
        // Only the current period and its successor can contain the first match.
        for p in period..=period + 1 {
            for i in 0..size {
                let candidate = self.day_in_period(p, i)?;
                if candidate < lower {
                    continue;
                }
                let index = p * u64::from(size) + u64::from(i) - skipped;
                return match self.end {
                    End::On(end) if candidate > end => None,
                    End::After(count) if index >= u64::from(count) => None,
                    _ => Some(candidate),
                };
            }
        }
        None
    }

    pub fn previous_on_or_before(&self, date: NaiveDate) -> Option<NaiveDate> {
        let upper = match self.end {
            End::On(end) => date.min(end),
            _ => date,
        }
        .min(NaiveDate::from_ymd_opt(9999, 12, 31)?);
        if upper < self.start {
            return None;
        }
        let size = u64::from(self.period_size());
        let skipped = self.skipped_at_start();
        let period = self.period_at(upper);
        let last_index = match self.end {
            End::After(count) => (skipped + u64::from(count) - 1).min((period + 1) * size - 1),
            _ => (period + 1) * size - 1,
        };
        // In the upper period, some selected days may still be in the future.
        let earliest = (period.saturating_sub(1) * size)
            .min(last_index)
            .max(skipped);
        (earliest..=last_index).rev().find_map(|i| {
            self.day_in_period(i / size, (i % size) as u32)
                .filter(|candidate| *candidate <= upper)
        })
    }

    pub fn contains(&self, date: NaiveDate) -> bool {
        self.next_on_or_after(date) == Some(date)
    }

    pub fn between(
        &self,
        start: NaiveDate,
        end: NaiveDate,
    ) -> impl Iterator<Item = NaiveDate> + '_ {
        std::iter::successors(
            (start <= end)
                .then(|| self.next_on_or_after(start))
                .flatten()
                .filter(|date| *date <= end),
            move |date| {
                (date < &end)
                    .then(|| self.next_on_or_after(date.succ_opt()?))
                    .flatten()
                    .filter(|next| *next <= end)
            },
        )
    }

    pub fn label(&self) -> String {
        let (unit, detail) = match self.pattern {
            Pattern::Daily => ("day", String::new()),
            Pattern::Weekly { days } => (
                "week",
                format!(
                    " on {}",
                    WEEKDAYS
                        .into_iter()
                        .filter(|day| days & day_bit(*day) != 0)
                        .map(|day| day.to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ),
            Pattern::Monthly { on } => ("month", format!(" on {}", on.label())),
            Pattern::Yearly { month, on } => {
                let name = chrono::Month::try_from(month as u8)
                    .expect("validated month")
                    .name();
                ("year", format!(" in {name} on {}", on.label()))
            }
        };
        let range = match self.end {
            End::Never => String::new(),
            End::On(date) => format!(" through {date}"),
            End::After(1) => " for 1 occurrence".into(),
            End::After(count) => format!(" for {count} occurrences"),
        };
        let cadence = if self.interval == 1 {
            format!("Every {unit}")
        } else {
            format!("Every {} {unit}s", self.interval)
        };
        format!("{cadence}{detail}{range}")
    }
}

impl fmt::Display for Series {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "repeat {}",
            serde_json::to_string(self).map_err(|_| fmt::Error)?
        )
    }
}

impl FromStr for Series {
    type Err = ScheduleError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let raw = raw
            .trim()
            .strip_prefix("repeat ")
            .ok_or_else(|| err("Expected a repeat rule."))?;
        let series: Self = serde_json::from_str(raw).map_err(|_| err("Invalid repeat rule."))?;
        series.validate()?;
        Ok(series)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(raw: &str) -> NaiveDate {
        raw.parse().unwrap()
    }

    #[test]
    fn weekly_count_excludes_selected_days_before_start_and_in_skipped_weeks() {
        let repeat = Series {
            start: date("2026-11-25"),
            interval: 2,
            pattern: Pattern::Weekly {
                days: day_bit(Weekday::Mon) | day_bit(Weekday::Fri),
            },
            end: End::After(3),
        };
        assert_eq!(
            repeat
                .between(date("2026-11-01"), date("2026-12-31"))
                .collect::<Vec<_>>(),
            ["2026-11-27", "2026-12-07", "2026-12-11"].map(date)
        );
        assert_eq!(
            repeat.previous_on_or_before(date("2099-12-31")),
            Some(date("2026-12-11"))
        );
        assert_eq!(repeat.previous_on_or_before(date("2026-11-25")), None);
    }

    #[test]
    fn yearly_ordinal_and_short_month_day_queries() {
        let mut repeat = Series {
            start: date("2026-12-31"),
            interval: 1,
            pattern: Pattern::Yearly {
                month: 2,
                on: MonthDay::Weekday {
                    ordinal: 5,
                    day: Weekday::Sun,
                },
            },
            end: End::On(date("2028-02-29")),
        };
        assert_eq!(
            repeat
                .between(date("2026-01-01"), date("2040-01-01"))
                .collect::<Vec<_>>(),
            ["2027-02-28", "2028-02-27"].map(date)
        );
        repeat.pattern = Pattern::Yearly {
            month: 2,
            on: MonthDay::Day(29),
        };
        assert_eq!(
            repeat.next_on_or_after(date("2027-01-01")),
            Some(date("2027-02-28"))
        );
        assert_eq!(
            repeat.previous_on_or_before(date("2050-01-01")),
            Some(date("2028-02-29"))
        );
    }

    #[test]
    fn unbounded_daily_series_can_seek_far_ahead_without_allocating_history() {
        let repeat = Series {
            start: date("0001-01-01"),
            interval: 1,
            pattern: Pattern::Daily,
            end: End::Never,
        };
        let last = date("9999-12-31");
        assert_eq!(repeat.between(last, last).collect::<Vec<_>>(), [last]);
        assert_eq!(repeat.next_on_or_after(last.succ_opt().unwrap()), None);
        assert_eq!(
            repeat.previous_on_or_before(last.succ_opt().unwrap()),
            Some(last)
        );
    }
}

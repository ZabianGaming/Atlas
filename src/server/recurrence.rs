use chrono::{Datelike, NaiveDate};
use serde::Deserialize;

use crate::recurrence::{day_bit, End, MonthDay, Pattern, Schedule, Series, Unit, WEEKDAYS};

use super::calendar::parse_date;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct RecurrenceForm {
    pub repeat_mode: String,
    pub repeat_frequency: String,
    pub repeat_start: String,
    pub repeat_interval: String,
    pub repeat_days: String,
    pub repeat_month: String,
    pub repeat_month_style: String,
    pub repeat_month_day: String,
    pub repeat_ordinal: String,
    pub repeat_weekday: String,
    pub repeat_end: String,
    pub repeat_until: String,
    pub repeat_count: String,
}

impl RecurrenceForm {
    pub fn from_schedule(schedule: &Schedule, today: NaiveDate) -> Self {
        let (start, interval, pattern) = match *schedule {
            Schedule::Repeat(ref rule) => return Self::from_series(rule),
            Schedule::Once { date } => {
                return Self {
                    repeat_mode: "once".into(),
                    repeat_start: date.to_string(),
                    ..Self::default()
                }
            }
            Schedule::Monthly { day } => (
                today,
                1,
                Pattern::Monthly {
                    on: MonthDay::Day(day),
                },
            ),
            Schedule::Weekly { weekday } => (
                today,
                1,
                Pattern::Weekly {
                    days: day_bit(weekday),
                },
            ),
            Schedule::Yearly { month, day } => (
                today,
                1,
                Pattern::Yearly {
                    month,
                    on: MonthDay::Day(day),
                },
            ),
            Schedule::Every { n, unit, from } => (
                from,
                n,
                match unit {
                    Unit::Days => Pattern::Daily,
                    Unit::Weeks => Pattern::Weekly {
                        days: day_bit(from.weekday()),
                    },
                    Unit::Months => Pattern::Monthly {
                        on: MonthDay::Day(from.day()),
                    },
                },
            ),
        };
        let mut form = Self::from_series(&Series {
            start,
            interval,
            pattern,
            end: End::Never,
        });
        form.repeat_mode = "legacy".into();
        form
    }

    pub fn from_series(rule: &Series) -> Self {
        let mut form = Self {
            repeat_mode: "rule".into(),
            repeat_start: rule.start.to_string(),
            repeat_interval: rule.interval.to_string(),
            repeat_days: day_bit(rule.start.weekday()).to_string(),
            repeat_month: rule.start.month().to_string(),
            repeat_month_day: rule.start.day().to_string(),
            repeat_weekday: rule.start.weekday().num_days_from_monday().to_string(),
            ..Self::default()
        };
        let on = match rule.pattern {
            Pattern::Daily => {
                form.repeat_frequency = "daily".into();
                None
            }
            Pattern::Weekly { days } => {
                form.repeat_frequency = "weekly".into();
                form.repeat_days = days.to_string();
                None
            }
            Pattern::Monthly { on } => {
                form.repeat_frequency = "monthly".into();
                Some(on)
            }
            Pattern::Yearly { month, on } => {
                form.repeat_frequency = "yearly".into();
                form.repeat_month = month.to_string();
                Some(on)
            }
        };
        match on {
            Some(MonthDay::Day(day)) => form.repeat_month_day = day.to_string(),
            Some(MonthDay::Weekday { ordinal, day }) => {
                form.repeat_month_style = "weekday".into();
                form.repeat_ordinal = ordinal.to_string();
                form.repeat_weekday = day.num_days_from_monday().to_string();
            }
            None => {}
        }
        match rule.end {
            End::Never => form.repeat_end = "never".into(),
            End::On(date) => {
                form.repeat_end = "on".into();
                form.repeat_until = date.to_string();
            }
            End::After(count) => {
                form.repeat_end = "after".into();
                form.repeat_count = count.to_string();
            }
        }
        form
    }

    pub fn series(&self, event_date: Option<NaiveDate>) -> Result<Option<Series>, String> {
        match self.repeat_mode.as_str() {
            "" | "none" => return Ok(None),
            "rule" => {}
            _ => return Err("Choose a recurrence pattern.".into()),
        }
        let start = event_date
            .or_else(|| parse_date(&self.repeat_start))
            .ok_or("Enter a valid recurrence start date.")?;
        let interval = number(
            &self.repeat_interval,
            "Enter a repeat interval of at least 1.",
        )?;
        let pattern = match self.repeat_frequency.as_str() {
            "daily" => Pattern::Daily,
            "weekly" => Pattern::Weekly {
                days: self
                    .repeat_days
                    .parse()
                    .map_err(|_| "Select at least one weekday.")?,
            },
            "monthly" => Pattern::Monthly {
                on: self.month_day()?,
            },
            "yearly" => Pattern::Yearly {
                month: number(&self.repeat_month, "Select a month.")?,
                on: self.month_day()?,
            },
            _ => return Err("Choose a recurrence pattern.".into()),
        };
        let end = match self.repeat_end.as_str() {
            "never" => End::Never,
            "on" => End::On(parse_date(&self.repeat_until).ok_or("Enter a valid end date.")?),
            "after" => End::After(number(
                &self.repeat_count,
                "Enter at least one occurrence.",
            )?),
            _ => return Err("Choose when the recurrence ends.".into()),
        };
        let rule = Series {
            start,
            interval,
            pattern,
            end,
        };
        rule.validate().map_err(|error| error.to_string())?;
        Ok(Some(rule))
    }

    fn month_day(&self) -> Result<MonthDay, String> {
        if self.repeat_month_style == "weekday" {
            let index = self
                .repeat_weekday
                .parse::<usize>()
                .ok()
                .filter(|i| *i < WEEKDAYS.len())
                .ok_or("Select a weekday.")?;
            Ok(MonthDay::Weekday {
                ordinal: number(&self.repeat_ordinal, "Select which weekday of the month.")?,
                day: WEEKDAYS[index],
            })
        } else {
            Ok(MonthDay::Day(number(
                &self.repeat_month_day,
                "Enter a day from 1 to 31.",
            )?))
        }
    }

    pub fn summary(&self, event_date: &str, legacy: &str) -> String {
        match self.repeat_mode.as_str() {
            "legacy" => legacy.to_string(),
            "once" => format!("Once on {}", self.repeat_start),
            "rule" => self
                .series(parse_date(event_date))
                .ok()
                .flatten()
                .map_or_else(|| "Review recurrence".into(), |rule| rule.label()),
            _ if event_date.is_empty() => "Choose a schedule".into(),
            _ => "Does not repeat".into(),
        }
    }
}

fn number(value: &str, message: &str) -> Result<u32, String> {
    value
        .parse()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| message.into())
}

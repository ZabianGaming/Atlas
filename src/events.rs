//! Calendar events: one line each in `data/calendar/YYYY.md`.
//!
//! `- 2026-12-03 09:30 | Pediatrician | location: Main St Clinic | remind: 2d`

use std::collections::BTreeMap;

use chrono::{Datelike, Days, NaiveDate, NaiveTime, Weekday};

use crate::recurrence::Series;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub date: NaiveDate,
    pub time: Option<NaiveTime>,
    pub end_time: Option<NaiveTime>,
    pub repeat: Option<Series>,
    pub occurrence_completions: BTreeMap<NaiveDate, NaiveDate>,
    pub title: String,
    pub location: Option<String>,
    /// Reminder lead from the event file (default 1, with a seven-day display minimum).
    pub remind_days: u32,
    pub done_on: Option<NaiveDate>,
}

impl Event {
    pub fn reminder_end(&self, today: NaiveDate) -> NaiveDate {
        today.checked_add_days(Days::new(u64::from(self.remind_days.max(7)))).unwrap_or(NaiveDate::MAX)
    }

    pub fn completion(&self, date: NaiveDate) -> Option<NaiveDate> {
        if self.repeat.is_some() {
            self.occurrence_completions.get(&date).copied()
        } else {
            self.done_on
        }
    }

    pub fn time_label(&self) -> String {
        match (self.time, self.end_time) {
            (Some(start), Some(end)) => format!("{} – {}", start.format("%-I:%M %p"), end.format("%-I:%M %p")),
            (Some(start), None) => start.format("%-I:%M %p").to_string(),
            _ => "All day".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEvent {
    pub date: NaiveDate,
    pub time: Option<NaiveTime>,
    pub title: String,
}

impl From<&NewEvent> for Event {
    fn from(event: &NewEvent) -> Self {
        Self {
            date: event.date,
            time: event.time,
            end_time: None,
            repeat: None,
            occurrence_completions: BTreeMap::new(),
            title: event.title.replace('|', "/").split_whitespace().collect::<Vec<_>>().join(" "),
            location: None,
            remind_days: 1,
            done_on: None,
        }
    }
}

fn bullet(line: &str) -> Option<&str> {
    let t = line.trim();
    t.strip_prefix("- ").or_else(|| t.strip_prefix("* "))
}

fn parse_hm(s: &str) -> Option<NaiveTime> {
    let (h, m) = s.split_once(':')?;
    NaiveTime::from_hms_opt(h.parse().ok()?, m.parse().ok()?, 0)
}

/// Parse a calendar file. Lines that aren't `- <date> …` bullets are ignored;
/// date-looking bullets that don't parse are reported as `line N: …`.
pub fn parse_calendar(text: &str) -> (Vec<Event>, Vec<String>) {
    let (entries, errors) = parse_calendar_lines(text);
    (entries.into_iter().map(|(_, event)| event).collect(), errors)
}

pub(crate) fn parse_calendar_lines(text: &str) -> (Vec<(usize, Event)>, Vec<String>) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut events = Vec::new();
    let mut errors = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let Some(rest) = bullet(line) else { continue };
        // Plain bullets are free-form notes; a "| title" bullet must start with a date.
        if !rest.starts_with(|c: char| c.is_ascii_digit()) && !rest.contains('|') {
            continue;
        }
        let n = i + 1;
        let parts: Vec<&str> = rest.split('|').map(str::trim).collect();
        let mut when = parts[0].split_whitespace();
        let Some(date) = when.next().and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()) else {
            errors.push(format!("line {n}: bad date (use YYYY-MM-DD)"));
            continue;
        };
        let time = match when.next() {
            None => None,
            Some(t) => match parse_hm(t) {
                Some(t) => Some(t),
                None => {
                    errors.push(format!("line {n}: bad time (use HH:MM)"));
                    continue;
                }
            },
        };
        let title = parts.get(1).copied().unwrap_or("").to_string();
        if title.is_empty() {
            errors.push(format!("line {n}: missing title after '|'"));
            continue;
        }
        let mut location = None;
        let mut remind_days = 1;
        let mut done_on = None;
        let mut end_time = None;
        let mut repeat = None;
        let mut occurrence_completions = BTreeMap::new();
        let mut invalid = false;
        for field in &parts[2..] {
            if let Some((k, v)) = field.split_once(':') {
                match k.trim().to_lowercase().as_str() {
                    "location" => location = Some(v.trim().to_string()).filter(|v| !v.is_empty()),
                    "remind" => remind_days = v.trim().trim_end_matches('d').parse().unwrap_or(1),
                    "done" => match NaiveDate::parse_from_str(v.trim(), "%Y-%m-%d") {
                        Ok(date) => done_on = Some(date),
                        Err(_) => errors.push(format!("line {n}: bad completion date (use YYYY-MM-DD)")),
                    },
                    "end time" => match parse_hm(v.trim()) {
                        Some(end) if time.is_some_and(|start| start < end) => end_time = Some(end),
                        _ => {
                            errors.push(format!("line {n}: end time must follow the start time"));
                            invalid = true;
                        }
                    },
                    "recurrence" => match v.trim().parse::<Series>() {
                        Ok(rule) if rule.start == date => repeat = Some(rule),
                        Ok(_) => {
                            errors.push(format!("line {n}: recurrence start must match the event date"));
                            invalid = true;
                        }
                        Err(error) => {
                            errors.push(format!("line {n}: {error}"));
                            invalid = true;
                        }
                    },
                    "completed occurrences" => {
                        for pair in v.split_whitespace() {
                            if let Some((occurrence, completed)) = parse_completion(pair) {
                                occurrence_completions.insert(occurrence, completed);
                            } else {
                                errors.push(format!("line {n}: invalid occurrence completion"));
                                invalid = true;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if !invalid {
            events.push((n, Event { date, time, end_time, repeat, occurrence_completions, title, location, remind_days, done_on }));
        }
    }
    (events, errors)
}

fn parse_completion(pair: &str) -> Option<(NaiveDate, NaiveDate)> {
    let (occurrence, completed) = pair.split_once('=')?;
    Some((
        NaiveDate::parse_from_str(occurrence, "%Y-%m-%d").ok()?,
        NaiveDate::parse_from_str(completed, "%Y-%m-%d").ok()?,
    ))
}

fn event_key(line: &str) -> Option<(NaiveDate, Option<NaiveTime>)> {
    let rest = bullet(line)?;
    let head = rest.split('|').next()?.trim();
    let mut it = head.split_whitespace();
    let date = NaiveDate::parse_from_str(it.next()?, "%Y-%m-%d").ok()?;
    Some((date, it.next().and_then(parse_hm)))
}

/// Insert an event line in date/time order (all-day events first on a day).
pub fn add_event(text: &str, e: &NewEvent) -> String {
    let e = Event::from(e);
    insert_event_line(text, &e, &format_event_line(&e, None))
}

pub(crate) fn format_event_line(e: &Event, previous: Option<(&Event, &str)>) -> String {
    let time = e.time.map(|t| format!(" {}", t.format("%H:%M"))).unwrap_or_default();
    let prefix = previous.map_or("- ", |(_, line)| {
        let start = line.len() - line.trim_start().len();
        &line[..start + 2]
    });
    let mut line = format!("{prefix}{}{time} | {}", e.date, e.title);
    if let Some((old, raw)) = previous {
        for field in raw.split('|').skip(2) {
            let key = field.split_once(':').map_or("", |(key, _)| key.trim());
            if (key.eq_ignore_ascii_case("location") && old.location != e.location)
                || (key.eq_ignore_ascii_case("remind") && old.remind_days != e.remind_days)
                || (key.eq_ignore_ascii_case("done") && old.done_on != e.done_on)
                || (key.eq_ignore_ascii_case("end time") && old.end_time != e.end_time)
                || (key.eq_ignore_ascii_case("recurrence") && old.repeat != e.repeat)
                || (key.eq_ignore_ascii_case("completed occurrences") && old.occurrence_completions != e.occurrence_completions)
            {
                continue;
            }
            line.push_str(" | ");
            line.push_str(field.trim());
        }
    }
    if let Some(location) = e.location.as_ref().filter(|_| previous.is_none_or(|(old, _)| old.location != e.location)) {
        line.push_str(&format!(" | location: {location}"));
    }
    if e.remind_days != 1 && previous.is_none_or(|(old, _)| old.remind_days != e.remind_days) {
        line.push_str(&format!(" | remind: {}d", e.remind_days));
    }
    if let Some(done) = e.done_on.filter(|_| previous.is_none_or(|(old, _)| old.done_on != e.done_on)) {
        line.push_str(&format!(" | done: {done}"));
    }
    if let Some(end) = e.end_time.filter(|_| previous.is_none_or(|(old, _)| old.end_time != e.end_time)) {
        line.push_str(&format!(" | end time: {}", end.format("%H:%M")));
    }
    if let Some(rule) = e.repeat.as_ref().filter(|_| previous.is_none_or(|(old, _)| old.repeat != e.repeat)) {
        line.push_str(&format!(" | recurrence: {rule}"));
    }
    if !e.occurrence_completions.is_empty()
        && previous.is_none_or(|(old, _)| old.occurrence_completions != e.occurrence_completions)
    {
        line.push_str(" | completed occurrences:");
        for (date, done) in &e.occurrence_completions {
            line.push_str(&format!(" {date}={done}"));
        }
    }
    line
}

pub(crate) fn insert_event_line(text: &str, e: &Event, line: &str) -> String {
    let (bom, text) = split_bom(text);
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let new_line = format!("{line}{nl}");
    let key = (e.date, e.time);
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    let pos = lines.iter().position(|l| event_key(l).is_some_and(|k| k > key));
    match pos {
        Some(i) => lines.insert(i, new_line),
        None => {
            if let Some(last) = lines.last_mut() {
                if !last.ends_with('\n') {
                    last.push_str(nl);
                }
            }
            lines.push(new_line);
        }
    }
    format!("{bom}{}", lines.concat())
}

fn split_bom(text: &str) -> (&str, &str) {
    text.strip_prefix('\u{feff}').map_or(("", text), |body| ("\u{feff}", body))
}

pub(crate) fn raw_event_line(text: &str, line: usize) -> Option<&str> {
    split_bom(text).1.lines().nth(line.checked_sub(1)?)
}

/// Change the completion field while retaining the original event line's other fields.
pub(crate) fn event_completion_line(raw: &str, done_on: Option<NaiveDate>) -> String {
    let line = raw.split('|').enumerate().filter_map(|(index, field)| {
        let is_done_field = index >= 2 && field.split_once(':')
            .is_some_and(|(key, _)| key.trim().eq_ignore_ascii_case("done"));
        (!is_done_field).then_some(field)
    }).collect::<Vec<_>>().join("|");
    match done_on {
        Some(date) => format!("{} | done: {date}", line.trim_end()),
        None => line.trim_end().into(),
    }
}

/// The caller checks that the numbered line is the event it wants to change.
pub(crate) fn replace_event_line(text: &str, line: usize, replacement: Option<&str>) -> String {
    let (bom, body) = split_bom(text);
    let mut result = String::from(bom);
    for (index, original) in body.split_inclusive('\n').enumerate() {
        if index + 1 != line {
            result.push_str(original);
        } else if let Some(new) = replacement {
            result.push_str(new);
            if original.ends_with("\r\n") {
                result.push_str("\r\n");
            } else if original.ends_with('\n') {
                result.push('\n');
            }
        }
    }
    result
}

// ---------- Quick add: "event: fri 3pm Peds checkup" ----------

fn weekday(s: &str) -> Option<Weekday> {
    Some(match s {
        "mon" | "monday" => Weekday::Mon,
        "tue" | "tues" | "tuesday" => Weekday::Tue,
        "wed" | "wednesday" => Weekday::Wed,
        "thu" | "thur" | "thurs" | "thursday" => Weekday::Thu,
        "fri" | "friday" => Weekday::Fri,
        "sat" | "saturday" => Weekday::Sat,
        "sun" | "sunday" => Weekday::Sun,
        _ => return None,
    })
}

fn month(s: &str) -> Option<u32> {
    const M: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let p = s.get(..3)?;
    M.iter().position(|m| *m == p).map(|i| i as u32 + 1)
}

/// The next `month/day` on or after today (this year, else next year).
fn next_md(month: u32, day: u32, today: NaiveDate) -> Option<NaiveDate> {
    let this = NaiveDate::from_ymd_opt(today.year(), month, day);
    match this {
        Some(d) if d >= today => Some(d),
        _ => NaiveDate::from_ymd_opt(today.year() + 1, month, day),
    }
}

/// Date at the front of `toks`; returns (date, tokens used).
fn take_date(toks: &[String], today: NaiveDate) -> Option<(NaiveDate, usize)> {
    let first = toks.first()?.as_str();
    match first {
        "today" => return Some((today, 1)),
        "tomorrow" | "tmrw" => return Some((today.checked_add_days(Days::new(1))?, 1)),
        _ => {}
    }
    if let Some(wd) = weekday(first) {
        let ahead = (7 + wd.num_days_from_monday() as i64 - today.weekday().num_days_from_monday() as i64) % 7;
        let ahead = if ahead == 0 { 7 } else { ahead };
        return Some((today.checked_add_days(Days::new(ahead as u64))?, 1));
    }
    if let Ok(d) = NaiveDate::parse_from_str(first, "%Y-%m-%d") {
        return Some((d, 1));
    }
    let slash: Vec<&str> = first.split('/').collect();
    if slash.len() == 2 || slash.len() == 3 {
        let m: u32 = slash[0].parse().ok()?;
        let d: u32 = slash[1].parse().ok()?;
        let date = if slash.len() == 3 {
            let y: i32 = slash[2].parse().ok()?;
            let y = if y < 100 { 2000 + y } else { y };
            NaiveDate::from_ymd_opt(y, m, d)?
        } else {
            next_md(m, d, today)?
        };
        return Some((date, 1));
    }
    if let (Some(m), Some(day)) = (month(first), toks.get(1).and_then(|t| t.trim_end_matches(',').parse::<u32>().ok())) {
        return Some((next_md(m, day, today)?, 2));
    }

    None
}

/// Time at the front of `toks`: "9:30", "15:00", "3pm", "9:30am", "2:30 PM".
fn take_time(toks: &[String]) -> Option<(NaiveTime, usize)> {
    let first = toks.first()?.as_str();
    let (core, mut ampm, mut used) = if let Some(c) = first.strip_suffix("am") {
        (c, Some(false), 1)
    } else if let Some(c) = first.strip_suffix("pm") {
        (c, Some(true), 1)
    } else {
        (first, None, 1)
    };
    if ampm.is_none() {
        match toks.get(1).map(String::as_str) {
            Some("am") => (ampm, used) = (Some(false), 2),
            Some("pm") => (ampm, used) = (Some(true), 2),
            _ => {}
        }
    }
    let (h, m) = match core.split_once(':') {
        Some((h, m)) => (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?),
        None if ampm.is_some() => (core.parse::<u32>().ok()?, 0),
        None => return None,
    };
    let h = match ampm {
        Some(pm) if (1..=12).contains(&h) => (h % 12) + if pm { 12 } else { 0 },
        Some(_) => return None,
        None => h,
    };
    Some((NaiveTime::from_hms_opt(h, m, 0)?, used))
}

/// `"12/3 9:30 pediatrician"` → an event, or None if there's no date or title.
pub fn parse_quick_event(input: &str, today: NaiveDate) -> Option<NewEvent> {
    let original: Vec<&str> = input.split_whitespace().collect();
    let toks: Vec<String> = original.iter().map(|t| t.to_lowercase()).collect();
    let (date, used) = take_date(&toks, today)?;
    let (time, used_t) = match take_time(&toks[used..]) {
        Some((t, n)) => (Some(t), n),
        None => (None, 0),
    };
    let title = original[used + used_t..].join(" ");
    if title.trim().is_empty() {
        return None;
    }
    Some(NewEvent { date, time, title })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }
    fn t(h: u32, m: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, 0).unwrap()
    }

    const CAL: &str = "# 2026 calendar\n\n- 2026-12-03 09:30 | Pediatrician | location: Main St Clinic | remind: 2d\n- 2026-12-24 | Christmas Eve dinner\nnot an event line\n- 2026-13-01 | Bad date\n- 2026-12-05 25:00 | Bad time\n- 2026-12-06 |   \n";

    #[test]
    fn parses_events_and_reports_bad_lines() {
        let (events, errors) = parse_calendar(CAL);
        let got: Vec<_> = events.iter().map(|e| (e.date, e.time, e.title.as_str(), e.location.as_deref(), e.remind_days)).collect();
        assert_eq!(got, [
            (d(2026, 12, 3), Some(t(9, 30)), "Pediatrician", Some("Main St Clinic"), 2),
            (d(2026, 12, 24), None, "Christmas Eve dinner", None, 1),
        ]);
        assert_eq!(errors.len(), 3, "{errors:?}");
        assert!(errors[0].starts_with("line 6:"), "{errors:?}");
    }

    #[test]
    fn bullets_with_a_pipe_but_no_date_are_reported() {
        let (events, errors) = parse_calendar("- Dec 3 | Dentist\n- tomorrow | x\n- just a note without pipe\n");
        assert!(events.is_empty());
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert!(errors[0].starts_with("line 1:"));
    }

    #[test]
    fn crlf_and_star_bullets() {
        let (events, errors) = parse_calendar("* 2026-01-02 7:05 | Early\r\n");
        assert!(errors.is_empty());
        assert_eq!((events[0].time, events[0].title.as_str()), (Some(t(7, 5)), "Early"));
    }

    #[test]
    fn add_event_inserts_in_date_order() {
        let e = NewEvent { date: d(2026, 12, 10), time: Some(t(14, 0)), title: "Dentist".into() };
        let out = add_event(CAL, &e);
        assert!(out.contains("Main St Clinic | remind: 2d\n- 2026-12-10 14:00 | Dentist\n- 2026-12-24 | Christmas"), "{out}");
        let early = NewEvent { date: d(2026, 1, 1), time: None, title: "New year".into() };
        assert!(add_event(CAL, &early).contains("# 2026 calendar\n\n- 2026-01-01 | New year\n- 2026-12-03"));
        assert_eq!(add_event("", &early), "- 2026-01-01 | New year\n");
        let crlf = add_event("- 2026-02-01 | A\r\n", &early);
        assert_eq!(crlf, "- 2026-01-01 | New year\r\n- 2026-02-01 | A\r\n");
    }

    #[test]
    fn titles_with_pipes_are_flattened() {
        let e = NewEvent { date: d(2026, 1, 1), time: None, title: "a | b\nc".into() };
        assert_eq!(add_event("", &e), "- 2026-01-01 | a / b c\n");
    }

    #[test]
    fn quick_event_parsing() {
        let today = d(2026, 11, 25); // Wednesday
        let q = |s: &str| parse_quick_event(s, today).map(|e| (e.date, e.time, e.title));
        assert_eq!(q("12/3 9:30 pediatrician"), Some((d(2026, 12, 3), Some(t(9, 30)), "pediatrician".into())));
        assert_eq!(q("2027-01-15 Tax appt"), Some((d(2027, 1, 15), None, "Tax appt".into())));
        assert_eq!(q("tomorrow 3pm Team sync"), Some((d(2026, 11, 26), Some(t(15, 0)), "Team sync".into())));
        assert_eq!(q("today 10:15am call"), Some((d(2026, 11, 25), Some(t(10, 15)), "call".into())));
        assert_eq!(q("fri 2:30 PM Peds checkup"), Some((d(2026, 11, 27), Some(t(14, 30)), "Peds checkup".into())));
        assert_eq!(q("wed Gym"), Some((d(2026, 12, 2), None, "Gym".into())), "weekday names mean the next one, not today");
        assert_eq!(q("1/5 Dentist"), Some((d(2027, 1, 5), None, "Dentist".into())), "month/day already passed → next year");
        assert_eq!(q("dec 3 Pediatrician"), Some((d(2026, 12, 3), None, "Pediatrician".into())));
        assert_eq!(q("12/3"), None, "title required");
        assert_eq!(q("pediatrician"), None, "date required");
        assert_eq!(q("2/30 bad"), None);
    }
}

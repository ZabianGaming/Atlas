use std::path::Path;

use anyhow::{bail, Result};
use chrono::{Days, Local, NaiveDate};
use serde::Serialize;

use super::{valid_id, Cloud, Page};
use crate::config::PhoneSyncConfig;
use crate::store::{CalendarEntry, Store};

const MAX_SNAPSHOT: usize = 512 * 1024;

#[derive(Serialize)]
struct CalendarSnapshot<'a> {
    timezone: &'a str,
    from: NaiveDate,
    through: NaiveDate,
    series: Vec<CalendarSeries<'a>>,
}

#[derive(Serialize)]
struct CalendarSeries<'a> {
    id: &'a str,
    title: &'a str,
    location: Option<&'a str>,
    time: Option<String>,
    end_time: Option<String>,
    reminder_days: u32,
    repeat: Option<String>,
    dates: Vec<NaiveDate>,
    completed: Vec<NaiveDate>,
}

fn project<'a>(entries: &'a [CalendarEntry], timezone: &'a str, today: NaiveDate) -> Result<CalendarSnapshot<'a>> {
    let from = today.checked_sub_days(Days::new(31)).unwrap_or(today);
    let through = today.checked_add_days(Days::new(120)).unwrap_or(today);
    let mut series = Vec::new();
    let mut known = std::collections::BTreeSet::new();
    for entry in entries {
        let event = &entry.event;
        let Some(id) = entry.phone_id.as_deref() else {
            bail!("A calendar event changed while preparing the snapshot. Retry the import.");
        };
        if !known.insert(id) {
            bail!("Two calendar events have the same ID.");
        }
        let dates = if let Some(repeat) = &event.repeat {
            repeat.between(from, through).collect::<Vec<_>>()
        } else if (from..=through).contains(&event.date) {
            vec![event.date]
        } else {
            continue;
        };
        if dates.is_empty() {
            continue;
        }
        let completed = dates.iter().copied()
            .filter(|date| event.completion(*date).is_some()).collect();
        series.push(CalendarSeries {
            id,
            title: &event.title,
            location: event.location.as_deref(),
            time: event.time.map(|time| time.format("%H:%M").to_string()),
            end_time: event.end_time.map(|time| time.format("%H:%M").to_string()),
            reminder_days: event.remind_days.max(7),
            repeat: event.repeat.as_ref().map(|repeat| repeat.label()),
            dates,
            completed,
        });
    }
    Ok(CalendarSnapshot { timezone, from, through, series })
}

pub fn preview_calendar(root: &Path) -> (usize, usize) {
    let (entries, problems) = Store::new(root.to_owned()).load_calendar();
    (entries.len(), problems.len())
}

pub async fn publish_calendar(root: &Path, config: PhoneSyncConfig, timezone: &str) -> Result<(usize, usize)> {
    let cloud = Cloud::open(config)?;
    let page: Page = cloud.client.get(cloud.endpoint.clone()).send().await?
        .error_for_status()?.json().await?;
    if !valid_id(&page.workspace) {
        bail!("The phone Notes service returned an invalid workspace.");
    }
    let store = Store::new(root.to_owned());
    store.prepare_phone_calendar()?;
    let (entries, problems) = store.load_calendar();
    if problems.iter().any(|problem| problem.message.starts_with("can't read file")) {
        bail!("A calendar file could not be read. Check Desktop Atlas before publishing.");
    }
    let projection = project(&entries, timezone, Local::now().date_naive())?;
    let total = projection.series.len();
    let body = serde_json::to_vec(&projection)?;
    if body.len() > MAX_SNAPSHOT {
        bail!("The phone Calendar preview exceeds the 512 KiB snapshot limit.");
    }
    let mut url = cloud.endpoint.clone();
    url.set_path("/api/calendar");
    let response = cloud.client.put(url)
        .header("X-Atlas-Workspace", page.workspace)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body)
        .send().await?;
    if response.status() != reqwest::StatusCode::NO_CONTENT {
        bail!("Phone Calendar publish returned {}", response.status());
    }
    Ok((total, problems.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_ids_survive_retries_and_cross_year_moves() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("calendar");
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("2026.md");
        let original = "\u{feff}# Calendar\r\n- 2026-12-25 | One | custom: value\r\n- 2026-99-10 | Invalid\r\n";
        std::fs::write(&path, original).unwrap();
        let store = Store::new(temp.path().into());
        assert_eq!(preview_calendar(temp.path()), (1, 1));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        store.prepare_phone_calendar().unwrap();
        let tagged = std::fs::read_to_string(&path).unwrap();
        assert!(tagged.contains("custom: value | event id: "));
        assert!(tagged.ends_with("\r\n- 2026-99-10 | Invalid\r\n"));
        store.prepare_phone_calendar().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), tagged);
        let (entries, _) = store.load_calendar();
        let mut edit = entries[0].event.clone();
        edit.date = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        store.update_event(&entries[0].source, &edit).unwrap();
        let (after, _) = store.load_calendar();
        assert_eq!(entries[0].phone_id, after[0].phone_id);
    }

    #[test]
    fn recurrence_is_bounded_and_keeps_completion_dates() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("calendar");
        std::fs::create_dir(&dir).unwrap();
        let mut event: crate::events::Event = (&crate::events::NewEvent {
            date: NaiveDate::from_ymd_opt(2026, 12, 25).unwrap(),
            time: None,
            title: "Friday".into(),
        }).into();
        let completed = event.date;
        event.repeat = Some(crate::recurrence::Series {
            start: event.date,
            interval: 1,
            pattern: crate::recurrence::Pattern::Weekly { days: 16 },
            end: crate::recurrence::End::Never,
        });
        event.occurrence_completions.insert(completed, completed);
        let store = Store::new(temp.path().into());
        store.create_event(&event).unwrap();
        store.prepare_phone_calendar().unwrap();
        let (entries, _) = store.load_calendar();
        let snapshot = project(&entries, "America/New_York", completed).unwrap();
        assert_eq!(snapshot.series.len(), 1);
        assert_eq!(snapshot.series[0].completed, [completed]);
        assert!(snapshot.series[0].dates.len() < 25);
        assert!(snapshot.series[0].dates.iter().all(|day| *day <= snapshot.through));
    }
}

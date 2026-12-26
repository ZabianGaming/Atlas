use std::path::Path;
use std::time::Duration;

use anyhow::{bail, Result};
use chrono::{Datelike, Days, Local, NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};

use super::{valid_id, Cloud, Page};
use crate::config::{PhoneCalendarConfig, PhoneSyncConfig};
use crate::events::{Event, NewEvent};
use crate::recurrence::Series;
use crate::server::AppState;
use crate::store::{CalendarEntry, Store, StoreError};

const MAX_SNAPSHOT: usize = 512 * 1024;

#[derive(Serialize)]
struct CalendarSnapshot<'a> {
    timezone: &'a str,
    from: NaiveDate,
    through: NaiveDate,
    editable: bool,
    full_editor: bool,
    series: Vec<CalendarSeries<'a>>,
}

#[derive(Serialize)]
struct CalendarSeries<'a> {
    id: &'a str,
    revision: String,
    delete_revision: String,
    title: &'a str,
    location: Option<&'a str>,
    time: Option<String>,
    end_time: Option<String>,
    reminder_days: u32,
    repeat: Option<String>,
    start_date: NaiveDate,
    rule: Option<&'a Series>,
    remind_days: u32,
    dates: Vec<NaiveDate>,
    completed: Vec<NaiveDate>,
}

fn project<'a>(entries: &'a [CalendarEntry], timezone: &'a str, today: NaiveDate, editable: bool) -> Result<CalendarSnapshot<'a>> {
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
            revision: revision(event),
            delete_revision: delete_revision(event),
            title: &event.title,
            location: event.location.as_deref(),
            time: event.time.map(|time| time.format("%H:%M").to_string()),
            end_time: event.end_time.map(|time| time.format("%H:%M").to_string()),
            reminder_days: event.remind_days.max(7),
            repeat: event.repeat.as_ref().map(|repeat| repeat.label()),
            start_date: event.date,
            rule: event.repeat.as_ref(),
            remind_days: event.remind_days,
            dates,
            completed,
        });
    }
    Ok(CalendarSnapshot { timezone, from, through, editable, full_editor: editable, series })
}

fn revision(event: &Event) -> String {
    let details = (&event.title, &event.location, event.date, event.time, event.end_time, event.remind_days, &event.repeat);
    crate::notes::text_hash(&serde_json::to_string(&details).expect("serializable event details"))
}

fn delete_revision(event: &Event) -> String {
    let details = (revision(event), event.done_on, &event.occurrence_completions);
    crate::notes::text_hash(&serde_json::to_string(&details).expect("serializable event completions"))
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
    let projection = project(&entries, timezone, Local::now().date_naive(), false)?;
    let total = projection.series.len();
    upload(&cloud, &page.workspace, serde_json::to_vec(&projection)?).await?;
    Ok((total, problems.len()))
}

async fn upload(cloud: &Cloud, workspace: &str, body: Vec<u8>) -> Result<()> {
    if body.len() > MAX_SNAPSHOT {
        bail!("The phone Calendar preview exceeds the 512 KiB snapshot limit.");
    }
    let mut url = cloud.endpoint.clone();
    url.set_path("/api/calendar");
    let response = cloud.client.put(url)
        .header("X-Atlas-Workspace", workspace)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body)
        .send().await?;
    if response.status() != reqwest::StatusCode::NO_CONTENT {
        bail!("Phone Calendar publish returned {}", response.status());
    }
    Ok(())
}

#[derive(Deserialize)]
struct ChangePage {
    workspace: String,
    changes: Vec<Change>,
}

#[derive(Deserialize)]
struct Change {
    id: String,
    event_id: String,
    #[serde(flatten)]
    kind: ChangeKind,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum ChangeKind {
    Create {
        #[serde(flatten)]
        fields: EventFields,
    },
    Edit {
        base: String,
        #[serde(flatten)]
        fields: EventFields,
    },
    Delete { base: String },
    Completion { day: NaiveDate, done: bool },
}

#[derive(Deserialize)]
struct EventFields {
    title: String,
    location: Option<String>,
    day: NaiveDate,
    time: Option<String>,
    end_time: Option<String>,
    rule: Option<Series>,
    remind_days: Option<u32>,
}

impl EventFields {
    fn apply(&self, event: &mut Event) -> Result<(), StoreError> {
        if !(1..=9999).contains(&self.day.year()) {
            return Err(StoreError::Invalid("Invalid calendar date.".into()));
        }
        let parse = |value: &Option<String>| {
            value.as_ref().map(|value| NaiveTime::parse_from_str(value, "%H:%M")).transpose()
                .map_err(|_| StoreError::Invalid("Invalid calendar time.".into()))
        };
        event.title.clone_from(&self.title);
        event.location.clone_from(&self.location);
        event.date = self.day;
        event.time = parse(&self.time)?;
        event.end_time = parse(&self.end_time)?;
        event.repeat.clone_from(&self.rule);
        if let Some(days) = self.remind_days {
            event.remind_days = days;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Receipt {
    Applied,
    Conflict,
}

fn apply_change(store: &Store, change: &Change, today: NaiveDate) -> Result<Receipt, StoreError> {
    let (entries, errors) = store.load_calendar();
    if errors.iter().any(|problem| problem.message.starts_with("can't read file")) {
        return Err(std::io::Error::other("A calendar file could not be read.").into());
    }
    let mut found = entries.iter().filter(|entry| entry.phone_id.as_deref() == Some(&change.event_id));
    let entry = found.next();
    if found.next().is_some() {
        return Err(std::io::Error::other("Two calendar events have the same ID.").into());
    }
    if let ChangeKind::Create { fields } = &change.kind {
        if change.id != change.event_id {
            return Ok(Receipt::Conflict);
        }
        let mut event = Event::from(&NewEvent { date: fields.day, time: None, title: fields.title.clone() });
        fields.apply(&mut event)?;
        if let Some(entry) = entry {
            return Ok(if revision(&entry.event) == revision(&event) { Receipt::Applied } else { Receipt::Conflict });
        }
        return Ok(if store.create_phone_event(&event, &change.event_id)? { Receipt::Applied } else { Receipt::Conflict });
    }
    let Some(entry) = entry else {
        return Ok(if matches!(change.kind, ChangeKind::Delete { .. }) { Receipt::Applied } else { Receipt::Conflict });
    };
    match &change.kind {
        ChangeKind::Create { .. } => unreachable!("creation handled above"),
        ChangeKind::Edit { base, fields } => {
            if entry.event.repeat.is_some() && fields.remind_days.is_none() {
                // Older phone clients could not edit an entire series.
                return Ok(Receipt::Conflict);
            }
            let mut edit = entry.event.clone();
            fields.apply(&mut edit)?;
            if edit == entry.event {
                return Ok(Receipt::Applied);
            }
            if revision(&entry.event) != *base {
                return Ok(Receipt::Conflict);
            }
            store.update_event(&entry.source, &edit)?;
        }
        ChangeKind::Delete { base } => {
            if delete_revision(&entry.event) != *base {
                return Ok(Receipt::Conflict);
            }
            store.delete_event(&entry.source)?;
        }
        ChangeKind::Completion { day, done } => {
            let matches = entry.event.repeat.as_ref().map_or(entry.event.date == *day, |series| series.contains(*day));
            if !matches {
                return Ok(Receipt::Conflict);
            }
            store.set_event_completion(&entry.source, Some(*day), done.then_some(today))?;
        }
    }
    Ok(Receipt::Applied)
}

async fn sync_calendar(
    cloud: &Cloud,
    state: &AppState,
    timezone: &str,
    last: &mut Option<(String, Vec<u8>)>,
) -> Result<()> {
    let mut url = cloud.endpoint.clone();
    url.set_path("/api/calendar/changes");
    let page: ChangePage = cloud.client.get(url.clone()).send().await?
        .error_for_status()?.json().await?;
    if !valid_id(&page.workspace) || last.as_ref().is_some_and(|(workspace, _)| workspace != &page.workspace) {
        bail!("The phone Calendar workspace changed.");
    }
    let today = state.clock.today();
    state.store.prepare_phone_calendar()?;
    let mut receipts = Vec::new();
    for change in page.changes {
        if change.id.len() != 32 || !valid_id(&change.id) || change.event_id.len() != 32 || !valid_id(&change.event_id) {
            bail!("The phone Calendar service returned an invalid change ID.");
        }
        let result = match apply_change(&state.store, &change, today) {
            Err(StoreError::Conflict | StoreError::NotFound) => continue,
            Err(StoreError::Invalid(_)) if !matches!(change.kind, ChangeKind::Completion { .. }) => {
                // A malformed edit should not prevent other queued changes from reaching desktop.
                Receipt::Conflict
            }
            result => result?,
        };
        receipts.push((change.id, result));
    }
    if receipts.iter().any(|(_, receipt)| *receipt == Receipt::Applied) {
        state.notify_changed();
    }
    let (entries, problems) = state.store.load_calendar();
    if problems.iter().any(|problem| problem.message.starts_with("can't read file")) {
        bail!("A calendar file could not be read. Check Desktop Atlas before publishing.");
    }
    let projection = project(&entries, timezone, today, true)?;
    let body = serde_json::to_vec(&projection)?;
    if last.as_ref().is_none_or(|(_, published)| published != &body) || !receipts.is_empty() {
        upload(cloud, &page.workspace, body.clone()).await?;
        *last = Some((page.workspace.clone(), body));
    }
    // A phone can clear its draft once a fresh projection is available.
    for (id, status) in receipts {
        cloud.client.put(url.clone())
            .header("X-Atlas-Workspace", &page.workspace)
            .json(&serde_json::json!({ "id": id, "status": status }))
            .send().await?.error_for_status()?;
    }
    Ok(())
}

pub fn start_calendar(state: AppState, config: PhoneCalendarConfig) -> Result<()> {
    if config.timezone.trim().is_empty() {
        bail!("Set the desktop Calendar time zone before enabling phone sync.");
    }
    let cloud = Cloud::open(config.connection)?;
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(20));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut last = None;
        let mut dashboard = None;
        loop {
            tick.tick().await;
            if let Err(error) = sync_calendar(&cloud, &state, &config.timezone, &mut last).await {
                tracing::warn!("phone Calendar sync paused: {error}");
            }
            if config.include_dashboard {
                if let Some((workspace, _)) = &last {
                    if let Err(error) = super::dashboard::publish(&cloud, &state, workspace, &mut dashboard).await {
                        tracing::warn!("phone Dashboard sync paused: {error}");
                    }
                }
            }
        }
    });
    Ok(())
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
        let snapshot = project(&entries, "America/New_York", completed, false).unwrap();
        assert_eq!(snapshot.series.len(), 1);
        assert_eq!(snapshot.series[0].completed, [completed]);
        assert!(snapshot.series[0].dates.len() < 25);
        assert!(snapshot.series[0].dates.iter().all(|day| *day <= snapshot.through));
    }

    #[test]
    fn stale_edits_are_kept_separate_and_retries_preserve_the_desktop_event() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("calendar");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("2026.md"), "- 2026-12-25 09:30 | Desktop title | custom: value\n").unwrap();
        let store = Store::new(temp.path().into());
        store.prepare_phone_calendar().unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        let current = store.load_calendar().0.remove(0);
        let id = current.phone_id.unwrap();
        let original = revision(&current.event);
        let complete = Change {
            id: "a".repeat(32), event_id: id.clone(),
            kind: ChangeKind::Completion { day, done: true },
        };
        assert_eq!(apply_change(&store, &complete, day).unwrap(), Receipt::Applied);
        let edit = Change {
            id: "b".repeat(32), event_id: id.clone(),
            kind: ChangeKind::Edit {
                base: original.clone(),
                fields: EventFields { title: "Phone title".into(), location: None, day,
                    time: Some("09:35".into()), end_time: None, rule: None, remind_days: None },
            },
        };
        assert_eq!(apply_change(&store, &edit, day).unwrap(), Receipt::Applied);
        assert_eq!(apply_change(&store, &edit, day).unwrap(), Receipt::Applied);
        let stale = Change {
            id: "c".repeat(32), event_id: id,
            kind: ChangeKind::Edit { base: original, fields: EventFields {
                title: "Stale".into(), location: None, day, time: None, end_time: None, rule: None, remind_days: None,
            }},
        };
        assert_eq!(apply_change(&store, &stale, day).unwrap(), Receipt::Conflict);
        let text = std::fs::read_to_string(dir.join("2026.md")).unwrap();
        assert!(text.contains("09:35 | Phone title | custom: value"));
        assert!(text.contains("done: 2026-12-25"));
    }

    #[test]
    fn creating_and_deleting_a_series_can_be_retried_without_duplicates_or_resurrection() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::new(temp.path().into());
        let day = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        let id = "a".repeat(32);
        let rule = Series { start: day, interval: 1, pattern: crate::recurrence::Pattern::Daily,
            end: crate::recurrence::End::After(4) };
        let fields = |rule| EventFields {
            title: "Phone series".into(), location: None, day, time: None, end_time: None,
            rule: Some(rule), remind_days: Some(3),
        };
        let create = Change { id: id.clone(), event_id: id.clone(), kind: ChangeKind::Create { fields: fields(rule.clone()) } };
        assert_eq!(apply_change(&store, &create, day).unwrap(), Receipt::Applied);
        assert_eq!(apply_change(&store, &create, day).unwrap(), Receipt::Applied);
        let entries = store.load_calendar().0;
        assert_eq!(entries.len(), 1);
        let before = &entries[0];
        let delete = |base| Change { id: "d".repeat(32), event_id: id.clone(), kind: ChangeKind::Delete { base } };
        let edit = Change { id: "b".repeat(32), event_id: id.clone(), kind: ChangeKind::Edit {
            base: revision(&before.event), fields: fields(Series { interval: 2, ..rule }),
        } };
        assert_eq!(apply_change(&store, &edit, day).unwrap(), Receipt::Applied);
        assert_eq!(apply_change(&store, &delete(delete_revision(&before.event)), day).unwrap(), Receipt::Conflict);
        let entry = store.load_calendar().0.remove(0);
        assert_eq!(entry.event.repeat.as_ref().unwrap().interval, 2);
        assert_eq!(entry.event.remind_days, 3);
        let delete = delete(delete_revision(&entry.event));
        assert_eq!(apply_change(&store, &delete, day).unwrap(), Receipt::Applied);
        assert_eq!(apply_change(&store, &delete, day).unwrap(), Receipt::Applied);
        assert_eq!(apply_change(&store, &create, day).unwrap(), Receipt::Conflict);
        assert!(store.load_calendar().0.is_empty());
    }
}

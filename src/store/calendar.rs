use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::PoisonError;

use chrono::{Datelike, NaiveDate};

use super::{scan_md, write_atomic, Store, StoreError};
use crate::events::{
    event_completion_line, format_event_line, insert_event_line, parse_calendar_lines,
    raw_event_line, replace_event_line, Event,
};
use crate::model::LoadError;
use crate::notes::text_hash;

#[derive(Debug, Clone)]
pub struct EventRef {
    pub file: String,
    /// One-based line number in the file.
    pub line: usize,
    pub revision: String,
}

#[derive(Debug, Clone)]
pub struct CalendarEntry {
    pub source: EventRef,
    pub event: Event,
    pub(crate) phone_id: Option<String>,
}

#[derive(Clone, Copy)]
pub struct Occurrence<'a> {
    pub entry: &'a CalendarEntry,
    pub date: NaiveDate,
}

pub fn calendar_between(entries: &[CalendarEntry], start: NaiveDate, end: NaiveDate) -> Vec<Occurrence<'_>> {
    let mut result = Vec::new();
    for entry in entries {
        if let Some(rule) = &entry.event.repeat {
            result.extend(rule.between(start, end).map(|date| Occurrence { entry, date }));
        } else if (start..=end).contains(&entry.event.date) {
            result.push(Occurrence { entry, date: entry.event.date });
        }
    }
    result.sort_by_key(|occurrence| (occurrence.date, occurrence.entry.event.time));
    result
}

impl CalendarEntry {
    pub fn upcoming_reminder(&self, today: NaiveDate, include_completed: bool) -> Option<Occurrence<'_>> {
        let end = self.event.reminder_end(today);
        let pending = |date| include_completed || self.event.completion(date).is_none();
        let date = if let Some(rule) = &self.event.repeat {
            rule.between(today, end).find(|date| pending(*date))?
        } else {
            let date = self.event.date;
            ((today..=end).contains(&date) && pending(date)).then_some(date)?
        };
        Some(Occurrence { entry: self, date })
    }
}

impl Store {
    /// Tag valid legacy records without rewriting unrelated lines.
    pub(crate) fn prepare_phone_calendar(&self) -> Result<(), StoreError> {
        let _guard = self.calendar_lock.write().unwrap_or_else(PoisonError::into_inner);
        fs::read_dir(self.root.join("calendar"))?;
        let mut seen = std::collections::BTreeSet::new();
        let mut updates = Vec::new();
        for (_, path) in scan_md(&self.root, "calendar", &mut Vec::new()) {
            let Some(original) = read_year(&path)? else { return Err(StoreError::Conflict) };
            let (entries, _) = parse_calendar_lines(&original);
            let mut updated = None;
            for (line, _) in entries {
                let raw = raw_event_line(&original, line).ok_or(StoreError::Conflict)?;
                if let Some(id) = phone_event_id(raw)? {
                    if !seen.insert(id.to_owned()) {
                        return Err(StoreError::Invalid("Two calendar events have the same ID.".into()));
                    }
                    continue;
                }
                let id = new_phone_event_id();
                if !seen.insert(id.clone()) {
                    return Err(StoreError::Conflict);
                }
                let replacement = format!("{raw} | event id: {id}");
                updated = Some(replace_event_line(
                    updated.as_deref().unwrap_or(&original), line, Some(&replacement),
                ));
            }
            if let Some(updated) = updated {
                updates.push((path, original, updated));
            }
        }
        for (path, original, updated) in updates {
            if fs::read_to_string(&path)? != original {
                return Err(StoreError::Conflict);
            }
            write_atomic(&path, &updated)?;
        }
        Ok(())
    }

    pub fn load_calendar(&self) -> (Vec<CalendarEntry>, Vec<LoadError>) {
        let _guard = self
            .calendar_lock
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let mut entries = Vec::new();
        let mut errors = Vec::new();
        for (rel_path, path) in scan_md(&self.root, "calendar", &mut errors) {
            let text = match fs::read_to_string(&path) {
                Ok(text) => text,
                Err(err) => {
                    errors.push(LoadError {
                        rel_path,
                        message: format!("can't read file: {err}"),
                    });
                    continue;
                }
            };
            let (events, problems) = parse_calendar_lines(&text);
            let file = rel_path.trim_start_matches("calendar/");
            let revision = text_hash(&text);
            let raw_lines: Vec<_> = text.strip_prefix('\u{feff}').unwrap_or(&text).lines().collect();
            for (line, event) in events {
                let raw = raw_lines[line - 1];
                let phone_id = match phone_event_id(raw) {
                    Ok(id) => id.map(str::to_owned),
                    Err(_) => {
                        errors.push(LoadError {
                            rel_path: rel_path.clone(),
                            message: format!("line {line}: invalid event id"),
                        });
                        None
                    }
                };
                entries.push(CalendarEntry {
                    source: EventRef { file: file.into(), line, revision: revision.clone() },
                    event,
                    phone_id,
                });
            }
            errors.extend(problems.into_iter().map(|message| LoadError {
                rel_path: rel_path.clone(),
                message,
            }));
        }
        entries.sort_by_key(|entry| (entry.event.date, entry.event.time));
        (entries, errors)
    }

    pub fn create_event(&self, event: &Event) -> Result<(), StoreError> {
        self.write_calendar_event(event, None, None).map(|_| ())
    }

    pub(crate) fn create_phone_event(&self, event: &Event, id: &str) -> Result<bool, StoreError> {
        if !valid_phone_event_id(id) {
            return Err(StoreError::Invalid("Invalid phone Calendar ID.".into()));
        }
        let tombstone = self.root.join("calendar/.phone-deleted").join(id);
        self.write_calendar_event(event, Some(id), Some(&tombstone))
    }

    fn write_calendar_event(
        &self, event: &Event, id: Option<&str>, tombstone: Option<&Path>,
    ) -> Result<bool, StoreError> {
        validate(event)?;
        let _guard = self
            .calendar_lock
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let dir = self.root.join("calendar");
        fs::create_dir_all(&dir)?;
        if tombstone.map(Path::try_exists).transpose()?.unwrap_or(false) {
            return Ok(false);
        }
        let path = calendar_path(&dir, event.date);
        let text = read_year(&path)?.unwrap_or_else(|| new_year_text(event.date));
        let mut line = format_event_line(event, None);
        if let Some(id) = id {
            line.push_str(" | event id: ");
            line.push_str(id);
        }
        let new = insert_event_line(&text, event, &line);
        write_atomic(&path, &new)?;
        Ok(true)
    }

    pub fn read_event(&self, source: &EventRef) -> Result<Event, StoreError> {
        let _guard = self
            .calendar_lock
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let (_, _, event) = self.read_event_source(source)?;
        Ok(event)
    }

    pub fn update_event(&self, source: &EventRef, event: &Event) -> Result<(), StoreError> {
        validate(event)?;
        let _guard = self
            .calendar_lock
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let (path, text, old) = self.read_event_source(source)?;
        let mut event = event.clone();
        if let Some(rule) = &event.repeat {
            event.occurrence_completions = old.occurrence_completions.clone();
            if let Some(done) = old.done_on.filter(|_| rule.contains(old.date)) {
                event.occurrence_completions.entry(old.date).or_insert(done);
            }
            event.done_on = None;
        } else {
            event.done_on = old.completion(event.date).or(old.done_on);
            event.occurrence_completions = Default::default();
        }
        if old == event {
            return Ok(());
        }

        let raw = raw_event_line(&text, source.line).ok_or(StoreError::Conflict)?;
        let replacement = format_event_line(&event, Some((&old, raw)));
        if (old.date, old.time) == (event.date, event.time) {
            write_atomic(
                &path,
                &replace_event_line(&text, source.line, Some(&replacement)),
            )?;
            return Ok(());
        }

        let remaining = replace_event_line(&text, source.line, None);
        let destination = calendar_path(&self.root.join("calendar"), event.date);
        if old.date.year() == event.date.year() || same_year_file(&path, &destination) {
            write_atomic(&path, &insert_event_line(&remaining, &event, &replacement))?;
            return Ok(());
        }

        move_event(&path, &text, &remaining, &destination, &event, &replacement)
    }

    pub fn set_event_completion(&self, source: &EventRef, occurrence: Option<NaiveDate>, done_on: Option<NaiveDate>) -> Result<(), StoreError> {
        let _guard = self.calendar_lock.write().unwrap_or_else(PoisonError::into_inner);
        let (path, text, event) = self.read_event_source(source)?;
        if let Some(rule) = &event.repeat {
            let date = occurrence.filter(|date| rule.contains(*date)).ok_or(StoreError::NotFound)?;
            let mut updated = event.clone();
            if let Some(done) = done_on {
                updated.occurrence_completions.entry(date).or_insert(done);
            } else {
                updated.occurrence_completions.remove(&date);
            }
            if updated != event {
                let raw = raw_event_line(&text, source.line).ok_or(StoreError::Conflict)?;
                let line = format_event_line(&updated, Some((&event, raw)));
                write_atomic(&path, &replace_event_line(&text, source.line, Some(&line)))?;
            }
        } else if event.done_on.is_some() != done_on.is_some() {
            let raw = raw_event_line(&text, source.line).ok_or(StoreError::Conflict)?;
            let replacement = event_completion_line(raw, done_on);
            write_atomic(&path, &replace_event_line(&text, source.line, Some(&replacement)))?;
        }
        Ok(())
    }

    pub fn delete_event(&self, source: &EventRef) -> Result<(), StoreError> {
        let _guard = self
            .calendar_lock
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let (path, text, _) = self.read_event_source(source)?;
        let raw = raw_event_line(&text, source.line).ok_or(StoreError::Conflict)?;
        if let Ok(Some(id)) = phone_event_id(raw) {
            let dir = self.root.join("calendar/.phone-deleted");
            fs::create_dir_all(&dir)?;
            // Record the deletion first so retrying a phone creation cannot resurrect it.
            write_atomic(&dir.join(id), "")?;
        }
        write_atomic(&path, &replace_event_line(&text, source.line, None))?;
        Ok(())
    }

    fn read_event_source(&self, source: &EventRef) -> Result<(PathBuf, String, Event), StoreError> {
        // Resolve only filenames that the calendar reader found directly in its directory.
        let (_, path) = scan_md(&self.root, "calendar", &mut Vec::new())
            .into_iter()
            .find(|(_, path)| path.file_name() == Some(OsStr::new(&source.file)))
            .ok_or(StoreError::NotFound)?;
        let text = read_year(&path)?.ok_or(StoreError::NotFound)?;
        if text_hash(&text) != source.revision {
            return Err(StoreError::Conflict);
        }
        let event = parse_calendar_lines(&text)
            .0
            .into_iter()
            .find_map(|(line, event)| (line == source.line).then_some(event))
            .ok_or(StoreError::NotFound)?;
        Ok((path, text, event))
    }
}

fn phone_event_id(line: &str) -> Result<Option<&str>, StoreError> {
    let mut fields = line.split('|').skip(2).filter_map(|field| {
        let (key, value) = field.split_once(':')?;
        key.trim().eq_ignore_ascii_case("event id").then(|| value.trim())
    });
    let Some(id) = fields.next() else { return Ok(None) };
    if !valid_phone_event_id(id) || fields.next().is_some() {
        return Err(StoreError::Invalid("A calendar event has an invalid ID.".into()));
    }
    Ok(Some(id))
}

fn valid_phone_event_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b"0123456789abcdef".contains(&b))
}

fn new_phone_event_id() -> String {
    static SEQUENCE: AtomicU32 = AtomicU32::new(0);
    let stamp = chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default();
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("{stamp:016x}{:08x}{sequence:08x}", std::process::id())
}

fn validate(event: &Event) -> Result<(), StoreError> {
    if let Some(rule) = &event.repeat {
        rule.validate().map_err(|error| StoreError::Invalid(error.to_string()))?;
        if rule.start != event.date {
            return Err(StoreError::Invalid("The recurrence start must match the event date.".into()));
        }
    }
    if event.end_time.is_some_and(|end| event.time.is_none_or(|start| end <= start)) {
        return Err(StoreError::Invalid("End time must be after the start time on the same day.".into()));
    }
    if event.title.trim().is_empty() {
        return Err(StoreError::Invalid("Enter an event title.".into()));
    }
    if std::iter::once(event.title.as_str())
        .chain(event.location.as_deref())
        .any(|text| text.contains(['|', '\r', '\n']))
    {
        return Err(StoreError::Invalid(
            "Use one line without | in the title and location.".into(),
        ));
    }
    Ok(())
}

fn calendar_path(dir: &Path, date: NaiveDate) -> PathBuf {
    dir.join(format!("{}.md", date.format("%Y")))
}

fn new_year_text(date: NaiveDate) -> String {
    format!("# {} calendar\n\n", date.format("%Y"))
}

fn read_year(path: &Path) -> Result<Option<String>, StoreError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(StoreError::Invalid(format!(
            "calendar/{} can't be read ({err}). Check that it is a UTF-8 Markdown file.",
            path.file_name().unwrap_or_default().to_string_lossy()
        ))),
    }
}

fn same_year_file(source: &Path, destination: &Path) -> bool {
    source == destination
        || (cfg!(windows)
            && source
                .file_name()
                .zip(destination.file_name())
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)))
}

fn move_event(
    source: &Path,
    old_source: &str,
    new_source: &str,
    destination: &Path,
    event: &Event,
    replacement: &str,
) -> Result<(), StoreError> {
    let old_destination = read_year(destination)?;
    let base = old_destination
        .clone()
        .unwrap_or_else(|| new_year_text(event.date));
    let new_destination = insert_event_line(&base, event, replacement);

    // Write the copy first to keep the original available if either write fails.
    write_atomic(destination, &new_destination)?;
    let remove_original = (|| {
        if fs::read_to_string(source)? != old_source {
            return Err(StoreError::Conflict);
        }
        write_atomic(source, new_source)?;
        Ok(())
    })();
    if let Err(error) = remove_original {
        let rollback = match fs::read_to_string(destination) {
            Ok(text) if text == new_destination => match old_destination {
                Some(text) => write_atomic(destination, &text),
                None => fs::remove_file(destination),
            },
            _ => Err(io::Error::other("destination changed on disk")),
        };
        if let Err(rollback_error) = rollback {
            tracing::error!(
                ?error,
                ?rollback_error,
                "couldn't roll back calendar event move"
            );
            return Err(StoreError::Invalid(
                "The move could not be undone. Check both year files before retrying.".into(),
            ));
        }
        return Err(error);
    }
    Ok(())
}

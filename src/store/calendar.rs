use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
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
}

impl Store {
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
            entries.extend(events.into_iter().map(|(line, event)| CalendarEntry {
                source: EventRef {
                    file: file.into(),
                    line,
                    revision: revision.clone(),
                },
                event,
            }));
            errors.extend(problems.into_iter().map(|message| LoadError {
                rel_path: rel_path.clone(),
                message,
            }));
        }
        entries.sort_by_key(|entry| (entry.event.date, entry.event.time));
        (entries, errors)
    }

    pub fn create_event(&self, event: &Event) -> Result<(), StoreError> {
        validate(event)?;
        let _guard = self
            .calendar_lock
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let dir = self.root.join("calendar");
        fs::create_dir_all(&dir)?;
        let path = calendar_path(&dir, event.date);
        let text = read_year(&path)?.unwrap_or_else(|| new_year_text(event.date));
        let new = insert_event_line(&text, event, &format_event_line(event, None));
        write_atomic(&path, &new)?;
        Ok(())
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
        event.done_on = old.done_on;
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

    pub fn set_event_completion(&self, source: &EventRef, done_on: Option<NaiveDate>) -> Result<(), StoreError> {
        let _guard = self.calendar_lock.write().unwrap_or_else(PoisonError::into_inner);
        let (path, text, event) = self.read_event_source(source)?;
        if event.done_on.is_some() != done_on.is_some() {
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

fn validate(event: &Event) -> Result<(), StoreError> {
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

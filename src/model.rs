//! Data types for items loaded from the data folder.

use std::path::PathBuf;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::recurrence::Schedule;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Task,
    Verify,
}

impl Kind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Kind::Task => "task",
            Kind::Verify => "verify",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RecurringItem {
    pub id: String,
    pub path: PathBuf,
    pub title: String,
    pub category: String,
    pub kind: Kind,
    pub schedule: Schedule,
    pub schedule_raw: String,
    pub target: i32,
    /// Resolved lead: explicit value or the schedule's default.
    pub lead: u32,
    pub last_done: Option<NaiveDate>,
    /// Due date of the occurrence the last check-off was for (set by the UI).
    pub done_through: Option<NaiveDate>,
    pub snooze_until: Option<NaiveDate>,
    pub amount: Option<f64>,
    pub link: Option<String>,
    /// Optional icon name from the built-in set (see data/README.md).
    pub icon: Option<String>,
    pub body: String,
}

/// Fields for creating or updating a recurring item (from the UI form).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NewRecurring {
    pub title: String,
    pub category: String,
    pub kind: Kind,
    pub schedule: String,
    pub target: i32,
    pub lead: Option<u32>,
    pub amount: Option<f64>,
    pub link: Option<String>,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadError {
    /// Path relative to the data root, forward slashes (e.g. `recurring/x.md`).
    pub rel_path: String,
    pub message: String,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub dashboard_list_order: Vec<String>,
    pub recurring: Vec<RecurringItem>,
    pub lists: Vec<crate::lists::List>,
    pub notes: Vec<crate::notes::NoteRef>,
    pub quick_notes: Vec<crate::notes::QuickNote>,
    pub events: Vec<crate::store::CalendarEntry>,
    pub errors: Vec<LoadError>,
}

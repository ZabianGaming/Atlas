use std::collections::BTreeMap;

use askama::Template;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::Form;
use chrono::{Datelike, Days, Months, NaiveDate, NaiveTime};
use serde::Deserialize;

use super::dashboard::render;
use super::views::Shell;
use super::AppState;
use crate::events::Event;
use crate::model::LoadError;
use crate::store::{calendar_between, EventRef, StoreError};

use super::recurrence::RecurrenceForm;

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct CalendarQuery {
    dashboard: bool,
    dialog: bool,
    view: String,
    date: String,
    file: String,
    line: Option<usize>,
    revision: String,
    occurrence: Option<NaiveDate>,
}

impl CalendarQuery {
    fn period(&self, today: NaiveDate) -> Period {
        Period {
            anchor: parse_date(&self.date).unwrap_or(today),
            week: self.view == "week",
        }
    }

    fn source(&self) -> Result<EventRef, StoreError> {
        let line = self
            .line
            .filter(|line| *line > 0)
            .ok_or(StoreError::NotFound)?;
        if self.file.is_empty()
            || self.revision.len() != 16
            || !self.revision.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(StoreError::NotFound);
        }
        Ok(EventRef {
            file: self.file.clone(),
            line,
            revision: self.revision.clone(),
        })
    }

    fn occurrence_url(&self, url: String) -> String {
        match self.occurrence {
            Some(date) => format!("{url}&occurrence={date}"),
            None => url,
        }
    }
}

pub(super) fn parse_date(input: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(input, "%Y-%m-%d")
        .ok()
        .filter(|d| supported(*d))
}

fn supported(date: NaiveDate) -> bool {
    (1..=9999).contains(&date.year())
}

fn week_start(date: NaiveDate) -> NaiveDate {
    date - Days::new(date.weekday().num_days_from_sunday().into())
}

#[derive(Clone, Copy)]
struct Period {
    anchor: NaiveDate,
    week: bool,
}

impl Period {
    fn view(self) -> &'static str {
        if self.week {
            "week"
        } else {
            "month"
        }
    }

    fn at(self, date: NaiveDate) -> Self {
        Self {
            anchor: date,
            ..self
        }
    }

    fn url(self, path: &str) -> String {
        format!("{path}?view={}&date={}", self.view(), self.anchor)
    }

    fn event_url(self, path: &str, source: &EventRef) -> String {
        format!("{}&{}", self.url(path), event_query(source))
    }

    fn bounds(self) -> (NaiveDate, NaiveDate) {
        if self.week {
            let start = week_start(self.anchor);
            return (start, start + Days::new(6));
        }
        let first = self.anchor.with_day(1).unwrap();
        let last = first + Months::new(1) - Days::new(1);
        (week_start(first), week_start(last) + Days::new(6))
    }

    fn adjacent(self, next: bool) -> Option<String> {
        let date = match (self.week, next) {
            (true, true) => self.anchor + Days::new(7),
            (true, false) => self.anchor - Days::new(7),
            (false, true) => self.anchor + Months::new(1),
            (false, false) => self.anchor - Months::new(1),
        };
        supported(date).then(|| self.at(date).url("/calendar"))
    }

    fn label(self) -> String {
        if !self.week {
            return self.anchor.format("%B %Y").to_string();
        }
        let (start, end) = self.bounds();
        if start.year() != end.year() {
            format!(
                "{} – {}",
                start.format("%b %-d, %Y"),
                end.format("%b %-d, %Y")
            )
        } else if start.month() != end.month() {
            format!("{} – {}", start.format("%b %-d"), end.format("%b %-d, %Y"))
        } else {
            format!("{}–{}", start.format("%b %-d"), end.format("%-d, %Y"))
        }
    }
}

pub(super) fn event_query(source: &EventRef) -> String {
    let file: String = form_urlencoded::byte_serialize(source.file.as_bytes()).collect();
    format!("file={file}&line={}&revision={}", source.line, source.revision)
}

struct EventLink {
    title: String,
    time: String,
    start_time: String,
    location: Option<String>,
    href: String,
}

struct Day {
    date: NaiveDate,
    number: u32,
    label: String,
    outside: bool,
    current: bool,
    week_url: String,
    add_url: Option<String>,
    events: Vec<EventLink>,
    more: usize,
}

struct PeriodVm {
    week: bool,
    unit: &'static str,
    title: String,
    days: Vec<Day>,
    previous: Option<String>,
    next: Option<String>,
    today_url: String,
    month_url: String,
    week_url: String,
    add_url: String,
    errors: Vec<LoadError>,
}

impl PeriodVm {
    fn new(state: &AppState, period: Period, today: NaiveDate) -> Self {
        let (entries, errors) = state.store.load_calendar();
        let (start, end) = period.bounds();
        let mut events_by_day: BTreeMap<NaiveDate, Vec<EventLink>> = BTreeMap::new();
        for occurrence in calendar_between(&entries, start, end) {
            let entry = occurrence.entry;
            let event = &entry.event;
            let mut href = period.event_url("/calendar/event", &entry.source);
            if event.repeat.is_some() {
                href.push_str(&format!("&occurrence={}", occurrence.date));
            }
            events_by_day.entry(occurrence.date).or_default().push(EventLink {
                title: event.title.clone(),
                time: event.time_label(),
                start_time: event.time.map_or_else(|| "All day".into(), |time| time.format("%-I:%M %p").to_string()),
                location: event.location.clone(),
                href,
            });
        }

        let days = start
            .iter_days()
            .take_while(|date| *date <= end)
            .map(|date| {
                let mut events = events_by_day.remove(&date).unwrap_or_default();
                let more = if period.week {
                    0
                } else {
                    events.len().saturating_sub(3)
                };
                events.truncate(events.len() - more);
                let day_anchor = if supported(date) { date } else { period.anchor };
                let week = Period {
                    anchor: day_anchor,
                    week: true,
                };
                let week_url = format!("{}#day-{date}", week.url("/calendar"));
                Day {
                    date,
                    number: date.day(),
                    label: date.format("%a, %b %-d").to_string(),
                    outside: date.month() != period.anchor.month(),
                    current: date == today,
                    week_url,
                    add_url: supported(date).then(|| period.at(date).url("/calendar/new")),
                    events,
                    more,
                }
            })
            .collect();

        Self {
            week: period.week,
            unit: period.view(),
            title: period.label(),
            days,
            previous: period.adjacent(false),
            next: period.adjacent(true),
            today_url: period.at(today).url("/calendar"),
            month_url: Period {
                week: false,
                ..period
            }
            .url("/calendar"),
            week_url: Period {
                week: true,
                ..period
            }
            .url("/calendar"),
            add_url: period.url("/calendar/new"),
            errors,
        }
    }

    fn weeks(&self) -> std::slice::Chunks<'_, Day> {
        self.days.chunks(7)
    }
}

#[derive(Template)]
#[template(path = "calendar.html")]
struct CalendarPage {
    shell: Shell,
    vm: PeriodVm,
    refresh_url: String,
}

#[derive(Template)]
#[template(path = "partials/calendar_period.html")]
struct CalendarPeriod {
    vm: PeriodVm,
}

pub async fn page(State(state): State<AppState>, Query(query): Query<CalendarQuery>) -> Response {
    let today = state.clock.today();
    let period = query.period(today);
    render(&CalendarPage {
        shell: Shell::new("calendar", &state.store.load_all(), today),
        vm: PeriodVm::new(&state, period, today),
        refresh_url: period.url("/calendar/period"),
    })
}

pub async fn period(State(state): State<AppState>, Query(query): Query<CalendarQuery>) -> Response {
    let today = state.clock.today();
    render(&CalendarPeriod {
        vm: PeriodVm::new(&state, query.period(today), today),
    })
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct EventForm {
    title: String,
    date: String,
    time: String,
    end_time: String,
    location: String,
    remind: String,
    #[serde(flatten)]
    recurrence: RecurrenceForm,
}

impl EventForm {
    fn from_event(event: Event) -> Self {
        let recurrence = event.repeat.as_ref().map(RecurrenceForm::from_series).unwrap_or_default();
        Self {
            title: event.title,
            date: event.date.to_string(),
            time: event
                .time
                .map(|t| t.format("%H:%M").to_string())
                .unwrap_or_default(),
            end_time: event.end_time.map(|t| t.format("%H:%M").to_string()).unwrap_or_default(),
            location: event.location.unwrap_or_default(),
            remind: event.remind_days.to_string(),
            recurrence,
        }
    }

    fn event(&self) -> Result<Event, StoreError> {
        let date = parse_date(&self.date)
            .ok_or_else(|| StoreError::Invalid("Enter a valid date.".into()))?;
        let time = if self.time.is_empty() {
            None
        } else {
            Some(NaiveTime::parse_from_str(&self.time, "%H:%M").map_err(|_| {
                StoreError::Invalid(
                    "Enter a valid time or leave it blank for an all-day event.".into(),
                )
            })?)
        };
        let remind_days = if self.remind.trim().is_empty() {
            1
        } else {
            self.remind.trim().parse().map_err(|_| {
                StoreError::Invalid(
                    "Enter a whole number of reminder days, from 0 to 4294967295.".into(),
                )
            })?
        };
        let end_time = if self.end_time.is_empty() {
            None
        } else {
            let end = NaiveTime::parse_from_str(&self.end_time, "%H:%M")
                .map_err(|_| StoreError::Invalid("Enter a valid end time.".into()))?;
            if time.is_none_or(|start| end <= start) {
                return Err(StoreError::Invalid("End time must be after the start time on the same day.".into()));
            }
            Some(end)
        };
        let repeat = self.recurrence.series(Some(date)).map_err(StoreError::Invalid)?;
        Ok(Event {
            date,
            time,
            end_time,
            repeat,
            occurrence_completions: Default::default(),
            remind_days,
            done_on: None,
            title: self.title.trim().into(),
            location: Some(self.location.trim().into())
                .filter(|location: &String| !location.is_empty()),
        })
    }
}

#[derive(Template)]
#[template(path = "calendar_event.html")]
struct EventDetailsPage {
    shell: Shell,
    details: EventDetails,
}

#[derive(Template)]
#[template(path = "partials/calendar_event_details.html")]
struct EventDetailsDialog {
    details: EventDetails,
}

struct EventDetails {
    event: Event,
    date: NaiveDate,
    edit_url: String,
    back_url: String,
    in_dialog: bool,
}

impl EventDetails {
    fn completion(&self) -> Option<NaiveDate> {
        self.event.completion(self.date)
    }
}

pub async fn details(State(state): State<AppState>, Query(query): Query<CalendarQuery>) -> Response {
    let (source, event) = match query.source().and_then(|source| {
        state.store.read_event(&source).map(|event| (source, event))
    }) {
        Ok(found) => found,
        Err(error) => return super::dashboard::store_error(error),
    };
    let date = match query.occurrence {
        Some(date) if event.repeat.as_ref().is_some_and(|rule| rule.contains(date)) => date,
        Some(_) => return super::dashboard::store_error(StoreError::NotFound),
        None => event.repeat.as_ref().and_then(|rule| rule.next_on_or_after(event.date)).unwrap_or(event.date),
    };
    let today = state.clock.today();
    let period = query.period(today);
    let edit_url = period.event_url("/calendar/edit", &source);
    let edit_url = if event.repeat.is_some() { format!("{edit_url}&occurrence={date}") } else { edit_url };
    let details = EventDetails {
        event,
        date,
        edit_url,
        back_url: period.url("/calendar"),
        in_dialog: query.dialog,
    };
    if query.dialog {
        render(&EventDetailsDialog { details })
    } else {
        render(&EventDetailsPage { shell: Shell::new("calendar", &state.store.load_all(), today), details })
    }
}

#[derive(Clone, Copy)]
enum FormMode {
    New,
    Edit,
    Delete,
}

impl FormMode {
    fn path(self) -> &'static str {
        match self {
            Self::New => "/calendar/new",
            Self::Edit => "/calendar/edit",
            Self::Delete => "/calendar/delete",
        }
    }

    fn heading(self) -> &'static str {
        match self {
            Self::New => "Add event",
            Self::Edit => "Edit event",
            Self::Delete => "Delete event",
        }
    }
}

#[derive(Template)]
#[template(path = "calendar_form.html")]
struct FormPage {
    shell: Shell,
    heading: &'static str,
    confirm: bool,
    editor: EventEditor,
}

#[derive(Template)]
#[template(path = "partials/calendar_event_form.html")]
struct EventDialog {
    editor: EventEditor,
    confirm: bool,
}

struct EventEditor {
    form: EventForm,
    action: Option<String>,
    delete_url: Option<String>,
    back_url: String,
    in_dialog: bool,
    error: Option<String>,
    completion: Option<(NaiveDate, String)>,
    occurrence: Option<NaiveDate>,
}

fn form_page(
    state: &AppState,
    query: &CalendarQuery,
    mode: FormMode,
    form: EventForm,
    error: Option<StoreError>,
) -> Response {
    let today = state.clock.today();
    let period = query.period(today);
    let source = query.source().ok();
    let from_dashboard = query.dashboard && matches!(mode, FormMode::New);
    let in_dialog = query.dialog;
    let (status, message, can_save) = match error {
        None => (StatusCode::OK, None, true),
        Some(StoreError::Conflict) => (
            StatusCode::CONFLICT,
            Some("The calendar file changed. Return to Calendar and reopen the event before trying again.".into()),
            false,
        ),
        Some(StoreError::NotFound) => (StatusCode::NOT_FOUND, Some("This event is no longer available.".into()), false),
        Some(StoreError::Invalid(message)) => (StatusCode::UNPROCESSABLE_ENTITY, Some(message), true),
        Some(StoreError::Io(error)) => {
            tracing::error!(%error, "calendar write failed");
            (StatusCode::INTERNAL_SERVER_ERROR, Some("Atlas could not access the calendar file. Try again after checking the file.".into()), true)
        }
    };
    let action = match (mode, can_save) {
        (FormMode::New, true) if from_dashboard => Some(format!("/calendar/new?dashboard=true&date={}", period.anchor)),
        (FormMode::New, true) => Some(period.url(mode.path())),
        (FormMode::Delete, true) if form.title.is_empty() => None,
        (_, true) => source
            .as_ref()
            .map(|source| query.occurrence_url(period.event_url(mode.path(), source))),
        (_, false) => None,
    }.map(|url| if in_dialog { format!("{url}&dialog=true") } else { url });
    let delete_url = match (mode, &source, can_save) {
        (FormMode::Edit, Some(source), true) => {
            Some(query.occurrence_url(period.event_url(FormMode::Delete.path(), source)))
        }
        _ => None,
    };
    let completion = if matches!(mode, FormMode::Edit) && can_save {
        source.as_ref().and_then(|source| {
            let event = state.store.read_event(source).ok()?;
            let date = query.occurrence.unwrap_or(event.date);
            let done = event.completion(date)?;
            let mut url = query.occurrence_url(period.event_url("/calendar/reopen", source));
            if in_dialog {
                url.push_str("&dialog=true");
            }
            Some((done, url))
        })
    } else {
        None
    };
    let editor = EventEditor {
        form,
        action,
        delete_url,
        back_url: if from_dashboard { format!("/?date={}#cal", period.anchor) } else { period.url("/calendar") },
        in_dialog,
        error: message,
        completion,
        occurrence: query.occurrence,
    };
    let confirm = matches!(mode, FormMode::Delete);
    let response = if in_dialog {
        render(&EventDialog { editor, confirm })
    } else {
        render(&FormPage {
            shell: Shell::new("calendar", &state.store.load_all(), today),
            heading: mode.heading(),
            confirm,
            editor,
        })
    };
    if status.is_success() {
        response
    } else {
        (status, response).into_response()
    }
}

pub async fn new_event(
    State(state): State<AppState>,
    Query(query): Query<CalendarQuery>,
) -> Response {
    let date = query.period(state.clock.today()).anchor.to_string();
    form_page(
        &state,
        &query,
        FormMode::New,
        EventForm {
            date,
            ..EventForm::default()
        },
        None,
    )
}

fn open_form(state: &AppState, query: &CalendarQuery, mode: FormMode) -> Response {
    match query
        .source()
        .and_then(|source| state.store.read_event(&source))
    {
        Ok(event) => form_page(state, query, mode, EventForm::from_event(event), None),
        Err(error) => form_page(state, query, mode, EventForm::default(), Some(error)),
    }
}

pub async fn edit(State(state): State<AppState>, Query(query): Query<CalendarQuery>) -> Response {
    open_form(&state, &query, FormMode::Edit)
}

pub async fn confirm_delete(
    State(state): State<AppState>,
    Query(query): Query<CalendarQuery>,
) -> Response {
    open_form(&state, &query, FormMode::Delete)
}

fn save(state: &AppState, query: &CalendarQuery, mode: FormMode, form: EventForm) -> Response {
    let result = form.event().and_then(|event| {
        match mode {
            FormMode::New => state.store.create_event(&event)?,
            _ => state.store.update_event(&query.source()?, &event)?,
        }
        Ok(event.date)
    });
    match result {
        Ok(date) => {
            state.notify_changed();
            if query.dialog {
                return StatusCode::NO_CONTENT.into_response();
            }
            if query.dashboard && matches!(mode, FormMode::New) {
                return Redirect::to(&format!("/?date={date}#cal")).into_response();
            }
            Redirect::to(&query.period(state.clock.today()).at(query.occurrence.unwrap_or(date)).url("/calendar"))
                .into_response()
        }
        Err(error) => form_page(state, query, mode, form, Some(error)),
    }
}

pub async fn create(
    State(state): State<AppState>,
    Query(query): Query<CalendarQuery>,
    Form(form): Form<EventForm>,
) -> Response {
    save(&state, &query, FormMode::New, form)
}

pub async fn update(
    State(state): State<AppState>,
    Query(query): Query<CalendarQuery>,
    Form(form): Form<EventForm>,
) -> Response {
    save(&state, &query, FormMode::Edit, form)
}

pub async fn complete(State(state): State<AppState>, Query(query): Query<CalendarQuery>) -> Response {
    let result = query.source().and_then(|source| {
        state.store.set_event_completion(&source, query.occurrence, Some(state.clock.today()))
    });
    match result {
        Ok(()) => {
            state.notify_changed();
            ([super::dashboard::CHANGED], StatusCode::NO_CONTENT).into_response()
        }
        Err(error) => super::dashboard::store_error(error),
    }
}

pub async fn reopen(State(state): State<AppState>, Query(query): Query<CalendarQuery>) -> Response {
    match query.source().and_then(|source| state.store.set_event_completion(&source, query.occurrence, None)) {
        Ok(()) => {
            state.notify_changed();
            if query.dialog {
                return StatusCode::NO_CONTENT.into_response();
            }
            Redirect::to(&query.period(state.clock.today()).url("/calendar")).into_response()
        }
        Err(error) => super::dashboard::store_error(error),
    }
}

pub async fn delete(State(state): State<AppState>, Query(query): Query<CalendarQuery>) -> Response {
    match query
        .source()
        .and_then(|source| state.store.delete_event(&source))
    {
        Ok(()) => {
            state.notify_changed();
            if query.dialog {
                return StatusCode::NO_CONTENT.into_response();
            }
            Redirect::to(&query.period(state.clock.today()).url("/calendar")).into_response()
        }
        Err(error) => form_page(
            &state,
            &query,
            FormMode::Delete,
            EventForm::default(),
            Some(error),
        ),
    }
}

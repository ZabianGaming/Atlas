//! Dashboard page and the complete / undo / snooze actions.

use askama::Template;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::{Form, Json};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::panels::{calendar, overdue_titles, CalendarVm};
use super::views::{build_dashboard, DashboardVm, Shell};
use super::AppState;
use crate::store::StoreError;

pub const CHANGED: (&str, &str) = ("HX-Trigger", "atlas:changed");

#[derive(Template)]
#[template(path = "dashboard.html")]
struct DashboardPage {
    shell: Shell,
    vm: DashboardVm,
}

#[derive(Template)]
#[template(path = "partials/dashboard_main.html")]
struct DashboardFragment {
    vm: DashboardVm,
}

#[derive(Template)]
#[template(path = "partials/toast.html")]
struct Toast {
    id: String,
    title: String,
    prev: String,
    prev_through: String,
}

pub fn render(t: &impl Template) -> Response {
    match t.render() {
        Ok(html) => Html(html).into_response(),
        Err(e) => {
            tracing::error!("template error: {e}");
            (StatusCode::INTERNAL_SERVER_ERROR, "template error").into_response()
        }
    }
}

pub fn store_error(e: StoreError) -> Response {
    match e {
        StoreError::NotFound => (StatusCode::NOT_FOUND, "not found").into_response(),
        StoreError::Conflict => (StatusCode::CONFLICT, StoreError::Conflict.to_string()).into_response(),
        StoreError::Invalid(msg) => (StatusCode::UNPROCESSABLE_ENTITY, msg).into_response(),
        StoreError::Io(e) => {
            tracing::error!("io error: {e}");
            (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response()
        }
    }
}

fn unprocessable(msg: &str) -> Response {
    (StatusCode::UNPROCESSABLE_ENTITY, msg.to_string()).into_response()
}

pub async fn index(State(state): State<AppState>, axum::extract::Query(query): axum::extract::Query<MiniCalendarQuery>) -> Response {
    let today = state.clock.today();
    let snap = state.store.load_all();
    let vm = build_dashboard(&snap, today, query.view(&snap, today));
    render(&DashboardPage { shell: Shell::new("dashboard", &snap, today), vm })
}

pub async fn fragment(State(state): State<AppState>, axum::extract::Query(query): axum::extract::Query<MiniCalendarQuery>) -> Response {
    let today = state.clock.today();
    let snap = state.store.load_all();
    let vm = build_dashboard(&snap, today, query.view(&snap, today));
    render(&DashboardFragment { vm })
}

#[derive(Serialize)]
struct DailySummary<'a> {
    date: NaiveDate,
    total: usize,
    titles: Vec<&'a str>,
}

pub async fn daily_summary(State(state): State<AppState>) -> Response {
    let date = state.clock.today();
    let snap = state.store.load_all();
    let mut overdue = overdue_titles(&snap, date);
    let titles: Vec<_> = overdue.by_ref().take(3).collect();
    let total = titles.len() + overdue.count();
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(DailySummary { date, total, titles }),
    )
        .into_response()
}

#[derive(Template)]
#[template(path = "partials/calendar.html")]
struct CalendarFragment {
    cal: CalendarVm,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct MiniCalendarQuery {
    month: String,
    date: String,
}

impl MiniCalendarQuery {
    fn view(&self, snap: &crate::model::Snapshot, today: NaiveDate) -> CalendarVm {
        use chrono::Datelike;
        use super::calendar::parse_date;
        let selected = parse_date(self.date.trim());
        let anchor = parse_date(&format!("{}-01", self.month.trim())).or(selected).unwrap_or(today);
        calendar(snap, today, anchor.year(), anchor.month(), selected)
    }
}

pub async fn calendar_fragment(State(state): State<AppState>, axum::extract::Query(query): axum::extract::Query<MiniCalendarQuery>) -> Response {
    render(&CalendarFragment { cal: query.view(&state.store.load_all(), state.clock.today()) })
}

#[derive(Template)]
#[template(path = "partials/shell.html")]
struct ShellFragment {
    shell: Shell,
}

#[derive(Deserialize)]
pub struct NavQuery {
    #[serde(default)]
    nav: String,
}

/// `GET /fragments/shell?nav=…` — sidebar counts and header, swapped out of band.
pub async fn shell_fragment(State(state): State<AppState>, axum::extract::Query(q): axum::extract::Query<NavQuery>) -> Response {
    let nav = match q.nav.as_str() {
        "lists" => "lists",
        "recurring" => "recurring",
        "notes" => "notes",
        "calendar" => "calendar",
        _ => "dashboard",
    };
    let mut shell = Shell::new(nav, &state.store.load_all(), state.clock.today());
    shell.oob = true;
    render(&ShellFragment { shell })
}

pub async fn complete(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let prev = match state.store.complete(&id, state.clock.today()) {
        Ok(prev) => prev,
        Err(e) => return store_error(e),
    };
    state.notify_changed();
    let title = state
        .store
        .load_all()
        .recurring
        .into_iter()
        .find(|i| i.id == id)
        .map(|i| i.title)
        .unwrap_or_else(|| id.clone());
    let fmt = |d: Option<NaiveDate>| d.map(|d| d.to_string()).unwrap_or_default();
    let toast = Toast { id, title, prev: fmt(prev.last_done), prev_through: fmt(prev.done_through) };
    ([CHANGED], render(&toast)).into_response()
}

#[derive(Deserialize)]
pub struct UndoForm {
    #[serde(default)]
    prev: String,
    #[serde(default)]
    prev_through: String,
}

fn optional_date(s: &str) -> Result<Option<NaiveDate>, ()> {
    match s.trim() {
        "" => Ok(None),
        s => NaiveDate::parse_from_str(s, "%Y-%m-%d").map(Some).map_err(|_| ()),
    }
}

pub async fn undo(State(state): State<AppState>, Path(id): Path<String>, Form(form): Form<UndoForm>) -> Response {
    let (Ok(last_done), Ok(done_through)) = (optional_date(&form.prev), optional_date(&form.prev_through)) else {
        return unprocessable("prev and prev_through must be YYYY-MM-DD or empty");
    };
    if let Err(e) = state.store.undo_complete(&id, &crate::store::Undo { last_done, done_through }) {
        return store_error(e);
    }
    state.notify_changed();
    ([CHANGED], Html("")).into_response()
}

#[derive(Deserialize)]
pub struct SnoozeForm {
    #[serde(default)]
    until: String,
}

pub async fn snooze(State(state): State<AppState>, Path(id): Path<String>, Form(form): Form<SnoozeForm>) -> Response {
    let Ok(until) = NaiveDate::parse_from_str(form.until.trim(), "%Y-%m-%d") else {
        return unprocessable("until must be a date (YYYY-MM-DD)");
    };
    if until <= state.clock.today() {
        return unprocessable("snooze date must be after today");
    }
    if let Err(e) = state.store.snooze(&id, until) {
        return store_error(e);
    }
    state.notify_changed();
    (StatusCode::NO_CONTENT, [CHANGED]).into_response()
}

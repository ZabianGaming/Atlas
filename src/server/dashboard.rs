//! Dashboard page and the complete / undo / snooze actions.

use askama::Template;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use axum::Form;
use chrono::NaiveDate;
use serde::Deserialize;

use super::views::{build_dashboard, header_date, DashboardVm};
use super::AppState;
use crate::store::StoreError;

pub const CHANGED: (&str, &str) = ("HX-Trigger", "atlas:changed");

#[derive(Template)]
#[template(path = "dashboard.html")]
struct DashboardPage {
    nav: &'static str,
    header_date: String,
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

pub async fn index(State(state): State<AppState>) -> Response {
    let today = state.clock.today();
    let vm = build_dashboard(&state.store.load_all(), today);
    render(&DashboardPage { nav: "dashboard", header_date: header_date(today), vm })
}

pub async fn fragment(State(state): State<AppState>) -> Response {
    let vm = build_dashboard(&state.store.load_all(), state.clock.today());
    render(&DashboardFragment { vm })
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
    let toast = Toast { id, title, prev: prev.map(|d| d.to_string()).unwrap_or_default() };
    ([CHANGED], render(&toast)).into_response()
}

#[derive(Deserialize)]
pub struct UndoForm {
    #[serde(default)]
    prev: String,
}

pub async fn undo(State(state): State<AppState>, Path(id): Path<String>, Form(form): Form<UndoForm>) -> Response {
    let prev = match form.prev.trim() {
        "" => None,
        s => match NaiveDate::parse_from_str(s, "%Y-%m-%d") {
            Ok(d) => Some(d),
            Err(_) => return unprocessable("prev must be YYYY-MM-DD or empty"),
        },
    };
    if let Err(e) = state.store.undo_complete(&id, prev) {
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

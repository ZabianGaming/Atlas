//! Lists page, checklist actions, and Quick Add.

use askama::Template;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Form;
use chrono::NaiveDate;
use serde::Deserialize;

use super::dashboard::{render, store_error, CHANGED};
use super::listviews::{list_card, ListCardVm};
use super::views::Shell;
use super::AppState;
use crate::lists::route_quick;
use crate::model::LoadError;

#[derive(Template)]
#[template(path = "lists.html")]
struct ListsPage {
    shell: Shell,
    cards: Vec<ListCardVm>,
    errors: Vec<LoadError>,
}

#[derive(Template)]
#[template(path = "partials/quick_toast.html")]
struct QuickToast {
    list_title: String,
    text: String,
}

#[derive(Deserialize)]
pub struct TextForm {
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
pub struct ToggleForm {
    #[serde(default)]
    text: String,
    /// "true"/"false": the state the page wants; absent = toggle.
    #[serde(default)]
    done: Option<String>,
}

#[derive(Deserialize)]
pub struct TitleForm {
    #[serde(default)]
    title: String,
}

#[derive(Deserialize)]
pub struct EditForm {
    expected_text: String,
    expected_due: String,
    text: String,
    due: String,
}

#[derive(Deserialize)]
pub struct MoveForm {
    neighbor: String,
    earlier: bool,
}

fn unprocessable(msg: &str) -> Response {
    (StatusCode::UNPROCESSABLE_ENTITY, msg.to_string()).into_response()
}

fn changed_no_content() -> Response {
    (StatusCode::NO_CONTENT, [CHANGED]).into_response()
}

pub async fn page(State(state): State<AppState>) -> Response {
    let today = state.clock.today();
    let snap = state.store.load_all();
    let cards = snap.lists.iter().enumerate().map(|(i, l)| list_card(l, i, today, None)).collect();
    let errors = crate::index::all_problems(&snap, today);
    render(&ListsPage { shell: Shell::new("lists", &snap, today), cards, errors })
}

pub async fn create(State(state): State<AppState>, Form(form): Form<TitleForm>) -> Response {
    match state.store.create_list(&form.title) {
        Ok(_) => {
            state.notify_changed();
            (StatusCode::SEE_OTHER, [(header::LOCATION, "/lists")]).into_response()
        }
        Err(e) => store_error(e),
    }
}

pub async fn add(State(state): State<AppState>, Path(id): Path<String>, Form(form): Form<TextForm>) -> Response {
    if let Err(e) = state.store.add_to_list(&id, &form.text) {
        return store_error(e);
    }
    state.notify_changed();
    changed_no_content()
}

pub async fn toggle(
    State(state): State<AppState>,
    Path((id, index)): Path<(String, usize)>,
    Form(form): Form<ToggleForm>,
) -> Response {
    let want = match form.done.as_deref().map(str::trim) {
        None | Some("") => None,
        Some("true") => Some(true),
        Some("false") => Some(false),
        Some(_) => return unprocessable("done must be true or false"),
    };
    if let Err(e) = state.store.toggle_list_item(&id, index, &form.text, want, state.clock.today()) {
        return store_error(e);
    }
    state.notify_changed();
    changed_no_content()
}

pub async fn archive(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if let Err(e) = state.store.archive_list(&id) {
        return store_error(e);
    }
    state.notify_changed();
    changed_no_content()
}

fn optional_date(value: &str) -> Result<Option<NaiveDate>, chrono::ParseError> {
    let value = value.trim();
    if value.is_empty() {
        Ok(None)
    } else {
        value.parse().map(Some)
    }
}

pub async fn update(
    State(state): State<AppState>,
    Path((id, index)): Path<(String, usize)>,
    Form(form): Form<EditForm>,
) -> Response {
    let (Ok(expected_due), Ok(due)) = (optional_date(&form.expected_due), optional_date(&form.due)) else {
        return unprocessable("Enter a valid due date.");
    };
    if let Err(error) = state.store.update_list_item(&id, index, (&form.expected_text, expected_due), (&form.text, due)) {
        return store_error(error);
    }
    state.notify_changed();
    changed_no_content()
}

pub async fn delete(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    if let Err(error) = state.store.delete_list(&id) {
        return store_error(error);
    }
    state.notify_changed();
    changed_no_content()
}

pub async fn move_card(State(state): State<AppState>, Path(id): Path<String>, Form(form): Form<MoveForm>) -> Response {
    if let Err(error) = state.store.move_dashboard_list(&id, &form.neighbor, form.earlier, state.clock.today()) {
        return store_error(error);
    }
    state.notify_changed();
    changed_no_content()
}

/// `event: …` / `appt: …` / `cal: …` → the rest, else None.
fn event_prefix(input: &str) -> Option<&str> {
    let (p, rest) = input.split_once(':')?;
    let rest = rest.trim();
    (matches!(p.trim().to_lowercase().as_str(), "event" | "appt" | "appointment" | "cal") && !rest.is_empty()).then_some(rest)
}

/// `note: text` (or `notes:`) → the text, else None.
fn note_prefix(input: &str) -> Option<&str> {
    let (p, rest) = input.split_once(':')?;
    let rest = rest.trim();
    (matches!(p.trim().to_lowercase().as_str(), "note" | "notes") && !rest.is_empty()).then_some(rest)
}

/// `POST /quick` — "list: text" goes to that list, anything else to the inbox.
pub async fn quick(State(state): State<AppState>, Form(form): Form<TextForm>) -> Response {
    if form.text.trim().is_empty() {
        return unprocessable("type something to add");
    }
    if let Some(rest) = event_prefix(&form.text) {
        let Some(ev) = crate::events::parse_quick_event(rest, state.clock.today()) else {
            return unprocessable("couldn't read a date and title, e.g. \"event: fri 3pm Peds checkup\" or \"event: 12/3 9:30 Dentist\"");
        };
        if let Err(e) = state.store.add_event(&ev) {
            return store_error(e);
        }
        state.notify_changed();
        let when = match ev.time {
            Some(t) => format!("{} {}", ev.date.format("%a %b %-d"), t.format("%-I:%M %p")),
            None => ev.date.format("%a %b %-d").to_string(),
        };
        return ([CHANGED], render(&QuickToast { list_title: format!("Calendar ({when})"), text: ev.title })).into_response();
    }
    if let Some(rest) = note_prefix(&form.text) {
        return match crate::notes::append_inbox(state.store.root(), rest, state.clock.today()) {
            Ok(_) => {
                state.notify_changed();
                ([CHANGED], render(&QuickToast { list_title: "Inbox note".into(), text: rest.to_string() })).into_response()
            }
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:?}")).into_response(),
        };
    }
    let snap = state.store.load_all();
    let routed = route_quick(&form.text, &snap.lists);
    let list_id = match routed.list_id {
        Some(id) => id,
        None => match state.store.ensure_inbox() {
            Ok(id) => id,
            Err(e) => return store_error(e),
        },
    };
    if let Err(e) = state.store.add_to_list(&list_id, &routed.text) {
        return store_error(e);
    }
    state.notify_changed();
    let list_title = state
        .store
        .load_all()
        .lists
        .into_iter()
        .find(|l| l.id == list_id)
        .map(|l| l.title)
        .unwrap_or(list_id);
    ([CHANGED], render(&QuickToast { list_title, text: routed.text })).into_response()
}

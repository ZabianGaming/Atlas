//! Recurring page: list grouped by category, create / edit / delete.

use std::collections::BTreeMap;

use askama::Template;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Form;
use chrono::NaiveDate;
use serde::Deserialize;

use super::dashboard::{render, store_error};
use super::recurrence::RecurrenceForm;
use super::views::{card_for, sort_cards, CardVm, Shell};
use super::AppState;
use crate::index::evaluate_item;
use crate::model::{Kind, LoadError, NewRecurring, RecurringItem};
use crate::store::StoreError;

#[derive(Template)]
#[template(path = "recurring_list.html")]
struct ListPage {
    shell: Shell,
    groups: Vec<(String, Vec<CardVm>)>,
    errors: Vec<LoadError>,
}

/// Raw form values, kept as typed so they can be re-shown on errors.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct FormInput {
    title: String,
    category: String,
    kind: String,
    schedule: String,
    target: String,
    lead: String,
    amount: String,
    link: String,
    notes: String,
    #[serde(flatten)]
    recurrence: RecurrenceForm,
}

#[derive(Debug, Default)]
struct FieldErrors {
    title: Option<String>,
    schedule: Option<String>,
    target: Option<String>,
    lead: Option<String>,
    amount: Option<String>,
    general: Option<String>,
}

impl FieldErrors {
    fn any(&self) -> bool {
        self.title.is_some()
            || self.schedule.is_some()
            || self.target.is_some()
            || self.lead.is_some()
            || self.amount.is_some()
            || self.general.is_some()
    }
}

#[derive(Template)]
#[template(path = "recurring_form.html")]
struct FormPage {
    shell: Shell,
    is_new: bool,
    action: String,
    form: FormInput,
    errors: FieldErrors,
    categories: Vec<String>,
}

impl FormInput {
    fn from_item(item: &RecurringItem, today: NaiveDate) -> FormInput {
        FormInput {
            title: item.title.clone(),
            category: item.category.clone(),
            kind: item.kind.as_str().into(),
            schedule: item.schedule_raw.clone(),
            target: item.target.to_string(),
            lead: if item.lead == item.schedule.default_lead() { String::new() } else { item.lead.to_string() },
            amount: item.amount.map(|a| a.to_string()).unwrap_or_default(),
            link: item.link.clone().unwrap_or_default(),
            notes: item.body.clone(),
            recurrence: RecurrenceForm::from_schedule(&item.schedule, today),
        }
    }

    fn is_verify(&self) -> bool {
        self.kind == "verify"
    }

    /// Parse into store input, collecting per-field errors.
    fn parse(&self) -> Result<NewRecurring, Box<FieldErrors>> {
        let mut errors = FieldErrors::default();
        let schedule = match self.recurrence.repeat_mode.as_str() {
            "" | "legacy" if !self.schedule.trim().is_empty() => Ok(self.schedule.clone()),
            "once" => super::calendar::parse_date(&self.recurrence.repeat_start)
                .map(|date| format!("once {date}")).ok_or_else(|| "Enter a valid date.".into()),
            "rule" => self.recurrence.series(None)
                .map(|rule| rule.map(|rule| rule.to_string()).unwrap_or_default()),
            _ => Err("Choose a schedule.".into()),
        }.unwrap_or_else(|message| {
            errors.schedule = Some(message);
            String::new()
        });
        let target = match self.target.trim() {
            "" => 0,
            s => s.parse::<i32>().unwrap_or_else(|_| {
                errors.target = Some("must be a whole number of days".into());
                0
            }),
        };
        let lead = match self.lead.trim() {
            "" => None,
            s => match s.parse::<u32>() {
                Ok(v) => Some(v),
                Err(_) => {
                    errors.lead = Some("must be a whole number of days, or blank for the default".into());
                    None
                }
            },
        };
        let amount = match self.amount.trim().trim_start_matches('$').replace(',', "").as_str() {
            "" => None,
            s => match s.parse::<f64>() {
                Ok(v) if v.is_finite() => Some(v),
                _ => {
                    errors.amount = Some("must be a number like 1850.00".into());
                    None
                }
            },
        };
        if errors.any() {
            return Err(Box::new(errors));
        }
        Ok(NewRecurring {
            title: self.title.clone(),
            category: self.category.clone(),
            kind: if self.is_verify() { Kind::Verify } else { Kind::Task },
            schedule,
            target,
            lead,
            amount,
            link: Some(self.link.clone()).filter(|l| !l.trim().is_empty()),
            notes: self.notes.clone(),
        })
    }
}

fn field_error(msg: String) -> FieldErrors {
    let mut e = FieldErrors::default();
    let lower = msg.to_ascii_lowercase();
    if lower.starts_with("schedule") {
        e.schedule = Some(msg);
    } else if lower.starts_with("title") {
        e.title = Some(msg);
    } else if lower.starts_with("lead") {
        e.lead = Some(msg);
    } else if lower.starts_with("target") {
        e.target = Some(msg);
    } else {
        e.general = Some(msg);
    }
    e
}

fn categories(state: &AppState) -> Vec<String> {
    let mut cats: Vec<String> = state.store.load_all().recurring.into_iter().map(|i| i.category).collect();
    cats.sort();
    cats.dedup();
    cats
}

fn form_page(state: &AppState, is_new: bool, action: String, mut form: FormInput, errors: FieldErrors) -> FormPage {
    if form.recurrence.repeat_start.is_empty() && form.recurrence.repeat_mode.is_empty() {
        form.recurrence.repeat_start = state.clock.today().to_string();
    }
    FormPage {
        shell: Shell::new("recurring", &state.store.load_all(), state.clock.today()),
        is_new,
        action,
        form,
        errors,
        categories: categories(state),
    }
}

fn redirect_to_list() -> Response {
    (StatusCode::SEE_OTHER, [(header::LOCATION, "/recurring")]).into_response()
}

fn find(state: &AppState, id: &str) -> Option<RecurringItem> {
    if !crate::store::is_valid_id(id) {
        return None;
    }
    state.store.load_all().recurring.into_iter().find(|i| i.id == id)
}

pub async fn list(State(state): State<AppState>) -> Response {
    let today = state.clock.today();
    let snap = state.store.load_all();
    let mut groups: BTreeMap<String, Vec<CardVm>> = BTreeMap::new();
    for item in &snap.recurring {
        let e = evaluate_item(item, today);
        groups.entry(item.category.clone()).or_default().push(card_for(item, &e, today));
    }
    let groups = groups
        .into_iter()
        .map(|(cat, mut cards)| {
            sort_cards(&mut cards);
            cards.sort_by_cached_key(|card| card.title.to_lowercase());
            (cat, cards)
        })
        .collect();
    let errors = crate::index::all_problems(&snap, today);
    render(&ListPage { shell: Shell::new("recurring", &snap, today), groups, errors })
}

pub async fn new_form(State(state): State<AppState>) -> Response {
    let form = FormInput { kind: "task".into(), target: "0".into(), ..Default::default() };
    render(&form_page(&state, true, "/recurring".into(), form, FieldErrors::default()))
}

pub async fn create(State(state): State<AppState>, Form(form): Form<FormInput>) -> Response {
    let result = form.parse().and_then(|new| match state.store.create(&new) {
        Ok(_) => Ok(()),
        Err(StoreError::Invalid(msg)) => Err(Box::new(field_error(msg))),
        Err(e) => Err(Box::new(FieldErrors { general: Some(e.to_string()), ..Default::default() })),
    });
    match result {
        Ok(()) => {
            state.notify_changed();
            redirect_to_list()
        }
        Err(errors) => {
            let page = form_page(&state, true, "/recurring".into(), form, *errors);
            (StatusCode::UNPROCESSABLE_ENTITY, render(&page)).into_response()
        }
    }
}

pub async fn edit_form(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    match find(&state, &id) {
        Some(item) => {
            let form = FormInput::from_item(&item, state.clock.today());
            render(&form_page(&state, false, format!("/recurring/{id}"), form, FieldErrors::default()))
        }
        None => store_error(StoreError::NotFound),
    }
}

pub async fn update(State(state): State<AppState>, Path(id): Path<String>, Form(form): Form<FormInput>) -> Response {
    if find(&state, &id).is_none() {
        return store_error(StoreError::NotFound);
    }
    let result = form.parse().and_then(|new| match state.store.update(&id, &new) {
        Ok(()) => Ok(()),
        Err(StoreError::Invalid(msg)) => Err(Box::new(field_error(msg))),
        Err(e) => Err(Box::new(FieldErrors { general: Some(e.to_string()), ..Default::default() })),
    });
    match result {
        Ok(()) => {
            state.notify_changed();
            redirect_to_list()
        }
        Err(errors) => {
            let page = form_page(&state, false, format!("/recurring/{id}"), form, *errors);
            (StatusCode::UNPROCESSABLE_ENTITY, render(&page)).into_response()
        }
    }
}

pub async fn delete(State(state): State<AppState>, Path(id): Path<String>, headers: HeaderMap) -> Response {
    if let Err(e) = state.store.delete(&id) {
        return store_error(e);
    }
    state.notify_changed();
    if headers.contains_key("hx-request") {
        ([("HX-Redirect", "/recurring")], "").into_response()
    } else {
        redirect_to_list()
    }
}

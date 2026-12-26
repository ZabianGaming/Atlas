use anyhow::{bail, Result};
use chrono::NaiveDate;
use serde::Serialize;

use super::Cloud;
use crate::index::evaluate_item;
use crate::model::RecurringItem;
use crate::server::AppState;

#[derive(Serialize)]
struct Recurring<'a> {
    id: &'a str,
    title: &'a str,
    category: &'a str,
    kind: crate::model::Kind,
    schedule: &'a str,
    due: Option<NaiveDate>,
    status: &'static str,
    last_done: Option<NaiveDate>,
    snooze_until: Option<NaiveDate>,
    amount: Option<f64>,
    body: &'a str,
    link: Option<&'a str>,
}

impl<'a> Recurring<'a> {
    fn project(item: &'a RecurringItem, today: NaiveDate) -> Self {
        let due = evaluate_item(item, today);
        Self {
            id: &item.id,
            title: &item.title,
            category: &item.category,
            kind: item.kind,
            schedule: &item.schedule_raw,
            due: due.due,
            status: due.status.css_class(),
            last_done: item.last_done,
            snooze_until: item.snooze_until,
            amount: item.amount,
            body: &item.body,
            link: item.link.as_deref(),
        }
    }
}

pub(super) async fn publish(
    cloud: &Cloud,
    state: &AppState,
    workspace: &str,
    last: &mut Option<Vec<u8>>,
) -> Result<()> {
    let snapshot = state.store.load_all();
    if snapshot.errors.iter().any(|error| {
        error.rel_path.starts_with("lists/") || error.rel_path.starts_with("recurring/")
    }) {
        bail!("Open desktop Atlas to fix unreadable List or Recurring files before publishing.");
    }
    let mut lists = snapshot.lists;
    lists.sort_by_key(|list| {
        snapshot
            .dashboard_list_order
            .iter()
            .position(|id| id == &list.id)
            .unwrap_or(usize::MAX)
    });
    let recurring: Vec<_> = snapshot
        .recurring
        .iter()
        .map(|item| Recurring::project(item, state.clock.today()))
        .collect();
    let quick_notes = crate::notes::quick_notes(state.store.root()).1;
    let data = serde_json::to_vec(&serde_json::json!({
        "lists": lists, "recurring": recurring, "quick_notes": quick_notes,
    }))?;
    if data.len() > 512 * 1024 {
        bail!("The dashboard exceeds the 512 KiB snapshot limit.");
    }
    if last.as_ref() == Some(&data) {
        return Ok(());
    }
    let mut url = cloud.endpoint.clone();
    url.set_path("/api/dashboard");
    let result = cloud
        .client
        .put(url)
        .header("X-Atlas-Workspace", workspace)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(data.clone())
        .send()
        .await?;
    if result.status() != reqwest::StatusCode::NO_CONTENT {
        bail!("Dashboard publish returned {}", result.status());
    }
    *last = Some(data);
    Ok(())
}

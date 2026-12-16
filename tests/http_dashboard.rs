mod common;

use axum::http::StatusCode;
use common::*;

fn seed(dir: &std::path::Path) {
    put(dir, "recurring/statements.md", "---\ntitle: Download bank & credit card statements\ncategory: Finance\nschedule: every 6 months from 2026-06-01\nlead: 14\nlast_done: 2025-12-01\n---\n");
    put(dir, "recurring/mortgage.md", "---\ntitle: Mortgage\ncategory: Bills\nschedule: monthly 1\nlast_done: 2026-11-01\n---\n");
    put(dir, "recurring/electric.md", "---\ntitle: Electric\ncategory: Bills\nschedule: monthly 10\ntarget: 9\nlast_done: 2026-11-01\n---\nnotes\n");
}

#[tokio::test]
async fn dashboard_renders_cards() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let resp = get(&st, "/").await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_string(resp).await;
    for needle in ["Due Soon", "OVERDUE 177d", "st-overdue", "hx-trigger=\"atlas:changed from:body\"", "Electric", "Wed, Nov 25, 2026", "Monthly Bills", "Finance Overview", "Calendar &amp; Upcoming", "Seasonal / Yearly", "At a Glance", "icons.svg#house"] {
        assert!(body.contains(needle), "missing {needle}");
    }
}

#[tokio::test]
async fn fragment_renders_without_layout() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let body = body_string(get(&st, "/fragments/dashboard").await).await;
    assert!(body.contains("Due Soon"));
    assert!(!body.contains("<html"));
}

#[tokio::test]
async fn empty_state_says_all_clear() {
    let t = tempfile::tempdir().unwrap();
    let body = body_string(get(&state(t.path()), "/").await).await;
    assert!(body.contains("All clear."));
}

#[tokio::test]
async fn daily_summary_lists_only_overdue_items_and_caps_titles() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    let dashboard = body_string(get(&st, "/").await).await;
    assert!(dashboard.contains("id=\"daily-summary\""));
    assert!(dashboard.contains("src=\"/assets/daily-summary.js\""));
    let script = get(&st, "/assets/daily-summary.js").await;
    assert_eq!(script.status(), StatusCode::OK);
    assert!(body_string(script).await.contains("/daily-summary"));
    let empty = body_string(get(&st, "/daily-summary").await).await;
    let empty: serde_json::Value = serde_json::from_str(&empty).unwrap();
    assert_eq!(empty, serde_json::json!({"date": "2026-11-25", "total": 0, "titles": []}));

    put(t.path(), "recurring/overdue.md", "---\ntitle: Overdue reminder\nschedule: once 2026-11-22\n---\n");
    put(t.path(), "recurring/snoozed.md", "---\ntitle: Snoozed reminder\nschedule: once 2026-11-22\nsnooze_until: 2026-11-27\n---\n");
    put(
        t.path(),
        "lists/tasks.md",
        concat!(
            "- [x] Completed (due 2026-11-22)\n",
            "- [ ] Due today (due 2026-11-25)\n",
            "- [ ] First task (due 2026-11-23)\n",
            "- [ ] Second task (due 2026-11-24)\n",
            "## Done\n",
            "- [x] Archived (due 2026-11-23)\n",
            "- [ ] Reopened (due 2026-11-24)\n",
        ),
    );
    let response = get(&st, "/daily-summary").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let summary: serde_json::Value = serde_json::from_str(&body_string(response).await).unwrap();
    assert_eq!(
        summary,
        serde_json::json!({
            "date": "2026-11-25",
            "total": 4,
            "titles": ["Overdue reminder", "First task", "Second task"]
        })
    );
}

#[tokio::test]
async fn bad_file_shown_not_fatal() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    put(t.path(), "recurring/broken.md", "---\nschedule: fortnightly\n---\n");
    let resp = get(&st, "/").await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_string(resp).await;
    assert!(body.contains("recurring/broken.md"));
    assert!(body.contains("Electric"));
}

#[tokio::test]
async fn complete_then_undo_roundtrip() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let resp = post_form(&st, "/recurring/electric/complete", "").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["hx-trigger"], "atlas:changed");
    let body = body_string(resp).await;
    assert!(body.contains("value=\"2026-11-01\""), "{body}");
    assert!(body.contains("Electric"));
    assert!(read(t.path(), "recurring/electric.md").contains("last_done: 2026-11-25"));
    assert!(read(t.path(), "INDEX.md").contains("## Done this cycle (1)"));

    assert!(read(t.path(), "recurring/electric.md").contains("done_through: 2026-12-10"));
    assert!(body.contains("name=\"prev_through\" value=\"\""), "{body}");

    let resp = post_form(&st, "/recurring/electric/undo", "prev=2026-11-01&prev_through=").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["hx-trigger"], "atlas:changed");
    let txt = read(t.path(), "recurring/electric.md");
    assert!(txt.contains("last_done: 2026-11-01"));
    assert!(!txt.contains("done_through"));
}

#[tokio::test]
async fn undo_with_empty_prev_removes_last_done() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    put(t.path(), "recurring/fresh.md", "---\nschedule: monthly 1\n---\n");
    let body = body_string(post_form(&st, "/recurring/fresh/complete", "").await).await;
    assert!(body.contains("name=\"prev\" value=\"\""), "{body}");
    post_form(&st, "/recurring/fresh/undo", "prev=").await;
    assert!(!read(t.path(), "recurring/fresh.md").contains("last_done"));
}

#[tokio::test]
async fn snooze_validates() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    assert_eq!(post_form(&st, "/recurring/electric/snooze", "until=2026-11-25").await.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(post_form(&st, "/recurring/electric/snooze", "until=soon").await.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let resp = post_form(&st, "/recurring/electric/snooze", "until=2026-12-01").await;
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);
    assert_eq!(resp.headers()["hx-trigger"], "atlas:changed");
    assert!(read(t.path(), "recurring/electric.md").contains("snooze_until: 2026-12-01"));
}

#[tokio::test]
async fn unknown_and_traversal_ids_404() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    put(t.path(), "README.md", "x");
    assert_eq!(post_form(&st, "/recurring/nope/complete", "").await.status(), StatusCode::NOT_FOUND);
    assert_eq!(post_form(&st, "/recurring/..%2FREADME/complete", "").await.status(), StatusCode::NOT_FOUND);
    assert_eq!(post_form(&st, "/recurring/nope/snooze", "until=2026-12-01").await.status(), StatusCode::NOT_FOUND);
    assert_eq!(post_form(&st, "/recurring/nope/undo", "prev=").await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn check_button_ignores_double_clicks() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let body = body_string(get(&st, "/").await).await;
    assert!(body.contains("hx-sync=\"this:drop\""), "check button must drop repeat clicks while a request is in flight");
    assert!(body.contains("hx-disabled-elt=\"this\""));
}

#[tokio::test]
async fn due_soon_shows_calendar_reminders_and_can_check_off_and_reopen_one() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let original = concat!(
        "- 2026-11-25 | Today's appointment\r\n",
        "- 2026-12-02 14:30 | Dentist | location: Main St | source: phone\r\n",
        "- 2026-12-09 | Early reminder | remind: 14d\r\n",
        "- 2026-12-03 | Outside window\r\n",
        "- 2026-11-24 | Past appointment\r\n",
    );
    put(t.path(), "calendar/2026.md", original);

    fn due_soon(page: &str) -> &str {
        page.split_once("id=\"dashboard-title-attention\"").unwrap().1
            .split("</section>").next().unwrap()
    }

    fn action(page: &str, prefix: &str, line: usize) -> String {
        page.split('"')
            .find(|value| value.starts_with(prefix) && value.contains(&format!("line={line}&")))
            .unwrap_or_else(|| panic!("missing {prefix} link for line {line}"))
            .replace("&#38;", "&").replace("&amp;", "&")
    }

    let page = body_string(get(&st, "/fragments/dashboard").await).await;
    let tile = due_soon(&page);
    for title in ["Download bank", "Today&#39;s appointment", "Dentist", "Main St", "Early reminder"] {
        assert!(tile.contains(title), "missing {title}");
    }
    assert!(!tile.contains("Outside window") && !tile.contains("Past appointment"));

    let complete = action(tile, "/calendar/complete?", 2);
    let stale = action(tile, "/calendar/complete?", 3);
    let response = post_form(&st, &complete, "").await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(response.headers()["hx-trigger"], "atlas:changed");
    assert_eq!(post_form(&st, &stale, "").await.status(), StatusCode::CONFLICT);
    assert_eq!(read(t.path(), "calendar/2026.md"), original.replace("source: phone", "source: phone | done: 2026-11-25"));
    assert!(read(t.path(), "INDEX.md").contains("(done 2026-11-25)"));

    let page = body_string(get(&st, "/fragments/dashboard").await).await;
    assert!(!due_soon(&page).contains("Dentist"));
    assert!(due_soon(&page).contains("Early reminder"));
    let calendar = body_string(get(&st, "/calendar?date=2026-12-02").await).await;
    assert!(calendar.contains("Dentist"));
    let details = action(&calendar, "/calendar/event?", 2);
    let details = body_string(get(&st, &details).await).await;
    let edit = action(&details, "/calendar/edit?", 2);
    let editor = body_string(get(&st, &edit).await).await;
    assert!(editor.contains("Reopen reminder"));
    let reopen = action(&editor, "/calendar/reopen?", 2);
    assert_eq!(post_form(&st, &reopen, "").await.status(), StatusCode::SEE_OTHER);
    assert_eq!(read(t.path(), "calendar/2026.md"), original);
    let page = body_string(get(&st, "/fragments/dashboard").await).await;
    assert!(due_soon(&page).contains("Dentist"));
}

#[tokio::test]
async fn calendar_fragment_navigates_months() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let body = body_string(get(&st, "/fragments/calendar?month=2027-01").await).await;
    assert!(body.contains("January 2027"));
    assert!(body.contains("month=2026-12") && body.contains("month=2027-02"));
    let body = body_string(get(&st, "/fragments/calendar?month=garbage").await).await;
    assert!(body.contains("November 2026"), "bad month falls back to this month");
}

#[tokio::test]
async fn mini_calendar_shows_the_selected_days_events_and_recurring_targets() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    put(t.path(), "calendar/2026.md", "- 2026-12-01 14:30 | Dentist | location: Main St\n- 2026-12-02 | Other appointment\n");

    let uri = "?month=2026-11&date=2026-12-01";
    for route in ["/fragments/calendar", "/fragments/dashboard"] {
        let body = body_string(get(&st, &format!("{route}{uri}")).await).await;
        let agenda = body.split_once("id=\"cal-agenda-content\"").unwrap().1;
        assert!(agenda.contains("Tue, Dec 1, 2026") && agenda.contains("2:30 PM"));
        assert!(agenda.contains("Dentist") && agenda.contains("Main St"));
        assert!(agenda.contains("Electric") && agenda.contains("Mortgage"));
        assert!(!agenda.contains("Other appointment"));
        assert!(body.contains("data-month=\"2026-11\""));
        assert!(body.contains("data-selected=\"2026-12-01\""));
    }
    let empty = body_string(get(&st, "/fragments/calendar?date=2026-12-03").await).await;
    assert!(empty.contains("December 2026") && empty.contains("No items for this day."));
}

#[tokio::test]
async fn add_from_mini_calendar_returns_to_dashboard_day() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    let add = "/calendar/new?dashboard=true&date=2026-12-22";
    let form = body_string(get(&st, add).await).await;
    assert!(form.contains("value=\"2026-12-22\"") && form.contains("/?date=2026-12-22#cal"));
    let saved = post_form(&st, add, "title=Trip&date=2026-12-23").await;
    assert_eq!(saved.status(), StatusCode::SEE_OTHER);
    assert_eq!(saved.headers()["location"], "/?date=2026-12-23#cal");
    let dashboard = body_string(get(&st, "/?date=2026-12-23").await).await;
    assert!(dashboard.contains("data-selected=\"2026-12-23\"") && dashboard.contains("Trip"));
}

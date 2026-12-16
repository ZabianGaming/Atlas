mod common;

use axum::http::StatusCode;
use common::*;

fn seed(dir: &std::path::Path) {
    put(dir, "recurring/statements.md", "---\ntitle: Download bank & credit card statements\ncategory: Finance\nschedule: every 6 months from 2026-06-01\nlead: 14\n---\n");
    put(dir, "recurring/electric.md", "---\ntitle: Electric\ncategory: Bills\nschedule: monthly 10\ntarget: 9\nlast_done: 2026-11-01\naccount: 1234\n---\nnotes\n");
}

const WATER: &str = "title=Water+bill&category=Bills&kind=task&schedule=monthly+20&target=0&lead=&amount=45&link=&notes=";

#[tokio::test]
async fn list_groups_by_category() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let resp = get(&st, "/recurring").await;
    assert_eq!(resp.status(), StatusCode::OK);
    let full = body_string(resp).await;
    let body = &full[full.find("id=\"rec\"").unwrap()..]; // skip the sidebar ("Finances")
    let bills = body.find("Bills").unwrap();
    let finance = body.find("Finance").unwrap();
    assert!(bills < finance);
    assert!(body.contains("monthly 10"));
    assert!(body.contains("/recurring/electric/edit"));
    assert!(body.contains("hx-confirm"));
}

#[tokio::test]
async fn new_form_renders() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let body = body_string(get(&st, "/recurring/new").await).await;
    assert!(body.contains("name=\"title\""));
    assert!(body.contains("<option value=\"Bills\">"), "datalist of categories");
}

#[tokio::test]
async fn create_valid_redirects_and_writes() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    let resp = post_form(&st, "/recurring", WATER).await;
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    assert_eq!(resp.headers()["location"], "/recurring");
    let txt = read(t.path(), "recurring/water-bill.md");
    assert!(txt.contains("amount: 45"));
    assert!(!txt.contains("lead:"));
    assert!(read(t.path(), "INDEX.md").contains("Water bill"));
}

#[tokio::test]
async fn recurring_form_round_trips_ordinal_patterns_and_end_counts() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let form = "title=Send+report&repeat_mode=rule&repeat_start=2026-11-25&repeat_frequency=monthly&repeat_interval=2&repeat_month_style=weekday&repeat_ordinal=5&repeat_weekday=4&repeat_end=after&repeat_count=2";
    assert_eq!(post_form(&state, "/recurring", form).await.status(), StatusCode::SEE_OTHER);
    let item = state.store.load_all().recurring.remove(0);
    assert_eq!(item.schedule.next_on_or_after(d(2026, 11, 25)), Some(d(2026, 11, 27)));
    assert_eq!(item.schedule.next_on_or_after(d(2026, 11, 28)), Some(d(2027, 1, 29)));
    assert_eq!(item.schedule.next_on_or_after(d(2027, 1, 30)), None);
    let page = body_string(get(&state, "/recurring/send-report/edit").await).await;
    assert!(page.contains("Every 2 months on the last Fri for 2 occurrences"));
    assert!(page.contains("name=\"repeat_ordinal\" value=\"5\""));
    assert!(page.contains("name=\"repeat_count\" value=\"2\""));
}

#[tokio::test]
async fn create_invalid_schedule_rerenders() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    let resp = post_form(&st, "/recurring", &WATER.replace("monthly+20", "sometimes")).await;
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let body = body_string(resp).await;
    assert!(body.contains("value=\"sometimes\""));
    assert!(body.contains("t read schedule"), "{body}");
    assert!(body.contains("value=\"Water bill\""));
    assert!(!t.path().join("recurring/water-bill.md").exists());
}

#[tokio::test]
async fn create_bad_number_rerenders() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    let resp = post_form(&st, "/recurring", &WATER.replace("amount=45", "amount=lots")).await;
    assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body_string(resp).await.contains("value=\"lots\""));
}

#[tokio::test]
async fn edit_form_prefilled_and_update() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let body = body_string(get(&st, "/recurring/electric/edit").await).await;
    assert!(body.contains("value=\"Electric\""));
    assert!(body.contains("value=\"monthly 10\""));
    assert!(body.contains("value=\"9\""));
    assert!(body.contains(">notes\n</textarea>") || body.contains(">notes</textarea>"), "{body}");

    let form = "title=Electric+%28Ameren%29&category=Bills&kind=task&schedule=monthly+10&target=9&lead=&amount=&link=&notes=notes";
    let resp = post_form(&st, "/recurring/electric", form).await;
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    let txt = read(t.path(), "recurring/electric.md");
    assert!(txt.contains("title: \"Electric (Ameren)\""));
    assert!(txt.contains("account: 1234"));
    assert!(txt.contains("last_done: 2026-11-01"));
}

#[tokio::test]
async fn delete_moves_to_trash() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let resp = post_form(&st, "/recurring/electric/delete", "").await;
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    assert!(!t.path().join("recurring/electric.md").exists());
    assert_eq!(std::fs::read_dir(t.path().join(".trash")).unwrap().count(), 1);
}

#[tokio::test]
async fn edit_unknown_404() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    assert_eq!(get(&st, "/recurring/nope/edit").await.status(), StatusCode::NOT_FOUND);
    assert_eq!(post_form(&st, "/recurring/nope", WATER).await.status(), StatusCode::NOT_FOUND);
    assert_eq!(post_form(&st, "/recurring/nope/delete", "").await.status(), StatusCode::NOT_FOUND);
}

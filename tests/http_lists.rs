mod common;

use axum::http::StatusCode;
use common::*;

fn seed(dir: &std::path::Path) {
    put(dir, "lists/paternity-leave.md", "---\ntitle: Paternity Leave\npinned: true\n---\n- [ ] Crib\n- [x] Car seat (done 2026-11-20)\n");
    put(dir, "lists/ai-project-ideas.md", "---\ntitle: AI Project Ideas\npinned: true\n---\n- [ ] Local LLM setup (due 2026-11-20)\n");
}

#[tokio::test]
async fn quick_add_routes_to_list() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let resp = post_form(&st, "/quick", "text=paternity%3A+buy+diapers").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["hx-trigger"], "atlas:changed");
    assert!(body_string(resp).await.contains("Paternity Leave"));
    assert!(read(t.path(), "lists/paternity-leave.md").contains("- [x] Car seat (done 2026-11-20)\n- [ ] buy diapers\n"));
}

#[tokio::test]
async fn quick_add_without_list_goes_to_inbox() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    let resp = post_form(&st, "/quick", "text=call+dr%3A+3pm").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(read(t.path(), "lists/inbox.md").contains("- [ ] call dr: 3pm"));
}

#[tokio::test]
async fn quick_add_empty_is_rejected() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    assert_eq!(post_form(&st, "/quick", "text=+++").await.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(!t.path().join("lists/inbox.md").exists());
}

#[tokio::test]
async fn add_toggle_archive_routes() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let resp = post_form(&st, "/lists/paternity-leave/items", "text=Swaddles").await;
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);
    assert_eq!(resp.headers()["hx-trigger"], "atlas:changed");
    assert!(read(t.path(), "lists/paternity-leave.md").contains("- [ ] Swaddles"));

    let resp = post_form(&st, "/lists/paternity-leave/items/0/toggle", "text=Crib").await;
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);
    assert!(read(t.path(), "lists/paternity-leave.md").contains("- [x] Crib (done 2026-11-25)"));

    assert_eq!(post_form(&st, "/lists/paternity-leave/items/0/toggle", "text=Not+it").await.status(), StatusCode::CONFLICT);

    assert_eq!(post_form(&st, "/lists/paternity-leave/archive", "").await.status(), StatusCode::NO_CONTENT);
    assert!(read(t.path(), "lists/paternity-leave.md").contains("## Done\n"));
}

#[tokio::test]
async fn create_list_redirects() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    let resp = post_form(&st, "/lists", "title=Home+Maintenance").await;
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    assert_eq!(resp.headers()["location"], "/lists");
    assert!(t.path().join("lists/home-maintenance.md").exists());
    assert_eq!(post_form(&st, "/lists", "title=").await.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn unknown_list_404() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    assert_eq!(post_form(&st, "/lists/nope/items", "text=x").await.status(), StatusCode::NOT_FOUND);
    assert_eq!(post_form(&st, "/lists/nope/items/0/toggle", "text=x").await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn item_edit_preserves_markdown_and_rejects_stale_values() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    let original = "\u{feff}---\r\ntitle: Plans\r\npinned: true\r\n---\r\nA note.\r\n* [ ] Crib (due 2026-11-22)\r\n## Done\r\n  * [X] Car seat (done 2026-11-20)";
    put(t.path(), "lists/plans.md", original);

    let edit = "/lists/plans/items/0/edit";
    for uri in ["/", "/lists"] {
        let page = body_string(get(&st, uri).await).await;
        assert!(page.contains("id=\"list-item-dialog\"") && page.contains(edit));
    }
    let body = "expected_text=Crib&expected_due=2026-11-22&text=Assemble+crib&due=2026-11-27";
    let response = post_form(&st, edit, body).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(response.headers()["hx-trigger"], "atlas:changed");
    assert_eq!(post_form(&st, edit, body).await.status(), StatusCode::CONFLICT);
    assert_eq!(post_form(&st, edit, "expected_text=Assemble+crib&expected_due=2026-11-27&text=+&due=").await.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(post_form(&st, edit, "expected_text=Assemble+crib&expected_due=2026-11-27&text=Assemble+crib&due=").await.status(), StatusCode::NO_CONTENT);
    let page = body_string(get(&st, "/lists").await).await;
    assert!(page.contains("Archived items (1)") && page.contains("/lists/plans/items/1/edit"));
    let body = "expected_text=Car+seat&expected_due=&text=Install+car+seat&due=";
    assert_eq!(post_form(&st, "/lists/plans/items/1/edit", body).await.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        read(t.path(), "lists/plans.md"),
        original.replace("Crib (due 2026-11-22)", "Assemble crib").replace("Car seat", "Install car seat")
    );
}

#[tokio::test]
async fn removal_trashes_the_whole_list_and_updates_both_views() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let list = "lists/paternity-leave.md";
    let original = read(t.path(), list);
    let delete = "/lists/paternity-leave/delete";
    for uri in ["/", "/lists"] {
        let page = body_string(get(&st, uri).await).await;
        assert!(page.contains(delete) && page.contains("hx-confirm"));
    }
    assert_eq!(post_form(&st, delete, "").await.status(), StatusCode::NO_CONTENT);
    assert!(!t.path().join(list).exists());
    let trashed = std::fs::read_dir(t.path().join(".trash/lists")).unwrap().next().unwrap().unwrap().path();
    assert_eq!(std::fs::read_to_string(trashed).unwrap(), original);
    assert_eq!(post_form(&st, delete, "").await.status(), StatusCode::NOT_FOUND);
    for uri in ["/fragments/dashboard", "/lists"] {
        assert!(!body_string(get(&st, uri).await).await.contains(delete));
    }
    assert!(!read(t.path(), "INDEX.md").contains(list));
}

#[tokio::test]
async fn dashboard_reorder_survives_restart_and_preserves_lists_order() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    put(t.path(), "lists/alpha.md", "---\npinned: true\norder: 1\n---\n- [ ] First task\n");
    put(t.path(), "lists/hidden.md", "---\norder: 2\n---\n- [ ] Hidden task\n");
    put(t.path(), "lists/zeta.md", "---\npinned: true\norder: 3\n---\n- [ ] Last task\n");

    let initial = body_string(get(&st, "/").await).await;
    assert!(initial.contains("Reorder lists") && initial.contains("/lists/zeta/move"));
    let reorder = "/lists/zeta/move";
    assert_eq!(post_form(&st, reorder, "neighbor=hidden&earlier=true").await.status(), StatusCode::CONFLICT);
    assert_eq!(post_form(&st, reorder, "neighbor=alpha&earlier=true").await.status(), StatusCode::NO_CONTENT);
    assert_eq!(post_form(&st, reorder, "neighbor=alpha&earlier=true").await.status(), StatusCode::CONFLICT);

    let reopened = state(t.path());
    let dashboard = body_string(get(&reopened, "/fragments/dashboard").await).await;
    assert!(dashboard.find("Last task").unwrap() < dashboard.find("First task").unwrap());
    assert!(!dashboard.contains("Hidden task"));
    let lists = body_string(get(&reopened, "/lists").await).await;
    assert!(lists.find("First task").unwrap() < lists.find("Last task").unwrap());
    assert!(lists.contains("Hidden task"));
}

#[tokio::test]
async fn lists_show_on_dashboard_and_lists_page() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let dash = body_string(get(&st, "/").await).await;
    for needle in ["Quick Tasks by Area", "Paternity Leave", "Crib", "Local LLM setup", "name=\"text\"", "hx-post=\"/quick\""] {
        assert!(dash.contains(needle), "dashboard missing {needle}");
    }
    assert!(dash.contains("due-overdue"), "overdue list item is flagged");
    let page = body_string(get(&st, "/lists").await).await;
    assert!(page.contains("AI Project Ideas") && page.contains("Archive done"));
    st.notify_changed();
    assert!(read(t.path(), "INDEX.md").contains("- lists/paternity-leave.md — Paternity Leave: 1 open, 1 done"));
}

#[tokio::test]
async fn toggle_with_desired_state_is_idempotent() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    assert_eq!(post_form(&st, "/lists/paternity-leave/items/1/toggle", "text=Car+seat&done=false").await.status(), StatusCode::NO_CONTENT);
    assert!(read(t.path(), "lists/paternity-leave.md").contains("- [ ] Car seat\n"));
    assert_eq!(post_form(&st, "/lists/paternity-leave/items/1/toggle", "text=Car+seat&done=false").await.status(), StatusCode::NO_CONTENT);
    assert!(read(t.path(), "lists/paternity-leave.md").contains("- [ ] Car seat\n"), "second stale click must not re-check");
}

#[tokio::test]
async fn shell_fragment_refreshes_counts_out_of_band() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let body = body_string(get(&st, "/fragments/shell?nav=lists").await).await;
    assert!(body.contains("hx-swap-oob"));
    assert!(body.contains("Wed, Nov 25, 2026"));
    assert!(body.contains("href=\"/lists\" class=\"active\""), "{body}");
    let page = body_string(get(&st, "/lists").await).await;
    assert!(page.contains("/fragments/shell?nav=lists"));
}

#[tokio::test]
async fn quick_add_event_goes_to_calendar() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    let resp = post_form(&st, "/quick", "text=event%3A+fri+2%3A30pm+Peds+checkup").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(body_string(resp).await.contains("Fri Nov 27 2:30 PM"));
    assert!(read(t.path(), "calendar/2026.md").contains("- 2026-11-27 14:30 | Peds checkup\n"));
    let dash = body_string(get(&st, "/").await).await;
    assert!(dash.contains("Peds checkup") && dash.contains("class=\"ev\""));
    assert_eq!(post_form(&st, "/quick", "text=event%3A+someday+maybe").await.status(), StatusCode::UNPROCESSABLE_ENTITY);
    put(t.path(), "calendar/2026.md", "- 2026-13-01 | bad\n");
    assert!(body_string(get(&st, "/").await).await.contains("line 1: bad date"));
}

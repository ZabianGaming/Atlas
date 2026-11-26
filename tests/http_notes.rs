mod common;

use axum::http::StatusCode;
use common::*;

fn seed(dir: &std::path::Path) {
    put(dir, "notes/General.md", "# Household to-dos\nBuy filters\n");
    put(dir, "notes/Projects/AI ideas.md", "---\ntitle: AI Ideas\npinned: true\n---\nDashboard v2\n");
}

#[tokio::test]
async fn notes_page_lists_and_opens_a_note() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let page = body_string(get(&st, "/notes").await).await;
    assert!(page.contains("Household to-dos") && page.contains("AI Ideas") && page.contains("Projects"));
    let resp = get(&st, "/notes?path=Projects%2FAI%20ideas.md").await;
    assert_eq!(resp.status(), StatusCode::OK);
    let page = body_string(resp).await;
    assert!(page.contains("<textarea") && page.contains("Dashboard v2"));
    let hash = atlas::notes::text_hash(&read(t.path(), "notes/Projects/AI ideas.md"));
    assert!(page.contains(&hash), "editor carries the base hash");
}

#[tokio::test]
async fn bad_paths_are_404() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    put(t.path(), "README.md", "secret");
    for p in ["..%2FREADME.md", "%2Fetc.md", "missing.md", "a%5Cb.md"] {
        assert_eq!(get(&st, &format!("/notes?path={p}")).await.status(), StatusCode::NOT_FOUND, "{p}");
    }
}

#[tokio::test]
async fn save_roundtrip_and_conflict() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let base = atlas::notes::text_hash(&read(t.path(), "notes/General.md"));
    let form = format!("path=General.md&base={base}&text=%23+Household%0D%0ANew+line%0D%0A");
    let resp = post_form(&st, "/notes/save", &form).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_string(resp).await;
    assert_eq!(read(t.path(), "notes/General.md"), "# Household\nNew line\n");
    let new_base = atlas::notes::text_hash("# Household\nNew line\n");
    assert!(body.contains(&new_base) && body.contains("hx-swap-oob"), "{body}");
    // The old base is stale now.
    assert_eq!(post_form(&st, "/notes/save", &form).await.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn create_note_redirects_to_it() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    let resp = post_form(&st, "/notes", "folder=Projects&title=Server+improvements").await;
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    assert_eq!(resp.headers()["location"], "/notes?path=Projects%2FServer%20improvements.md");
    assert!(t.path().join("notes/Projects/Server improvements.md").exists());
    assert_eq!(post_form(&st, "/notes", "folder=..&title=x").await.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn preview_escapes_html() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    let body = body_string(post_form(&st, "/notes/preview", "text=**hi**+%3Cscript%3Ex%3C%2Fscript%3E").await).await;
    assert!(body.contains("<strong>hi</strong>") && !body.contains("<script>"), "{body}");
}

#[tokio::test]
async fn quick_add_note_prefix_goes_to_inbox_note() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    let resp = post_form(&st, "/quick", "text=note%3A+ask+about+vaccines").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(read(t.path(), "notes/Inbox.md").contains("— ask about vaccines"));
    assert!(!t.path().join("lists/inbox.md").exists());
}

#[tokio::test]
async fn dashboard_shows_notes_panel() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let page = body_string(get(&st, "/").await).await;
    assert!(page.contains(">Notes<") || page.contains("Notes</h2>") || page.contains("Notes <"), "panel heading");
    assert!(page.contains("AI Ideas") && page.contains("Dashboard v2"));
    st.notify_changed();
    assert!(read(t.path(), "INDEX.md").contains("- notes/Projects/AI ideas.md — AI Ideas"));
}

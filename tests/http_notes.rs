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
    assert!(page.contains("Household to-dos") && page.contains("Projects"));
    assert!(!page.contains("AI Ideas"));
    let search = body_string(get(&st, "/notes?q=Dashboard").await).await;
    assert!(search.contains("AI Ideas") && search.contains("Projects"));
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
    let id = atlas::notes::page_id(t.path(), "Projects/Server improvements.md").unwrap();
    assert_eq!(resp.headers()["location"], format!("/notes?id={id}"));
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
    assert!(page.contains("Quick Notes") && page.contains("Inbox is empty"));
    assert!(!page.contains("AI Ideas") && !page.contains("Dashboard v2"));
    st.notify_changed();
    assert!(read(t.path(), "INDEX.md").contains("- notes/Projects/AI ideas.md — AI Ideas"));
}

#[tokio::test]
async fn workspace_creates_empty_sections_and_preserves_page_links_and_metadata() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let response = post_form(&st, "/notes/sections", "parent=Projects&name=Ideas").await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let folder_url = response.headers()["location"].to_str().unwrap();
    assert!(body_string(get(&st, folder_url).await).await.contains("No pages in this section yet"));

    let original = "Projects/AI ideas.md";
    let initial = atlas::notes::text_hash(&read(t.path(), "notes/Projects/AI ideas.md"));
    let save = format!("path=Projects%2FAI+ideas.md&base={initial}&text=%2A%2ABold%2A%2A%0A&body_only=true");
    assert_eq!(post_form(&st, "/notes/save", &save).await.status(), StatusCode::OK);
    let updated = read(t.path(), "notes/Projects/AI ideas.md");
    assert!(updated.contains("pinned: true") && updated.ends_with("**Bold**\n"));
    let base = atlas::notes::text_hash(&updated);
    let form = format!("path=Projects%2FAI+ideas.md&base={base}&folder=Projects%2FIdeas&title=Lab+Notes");
    let moved = post_form(&st, "/notes/pages/move", &form).await;
    assert_eq!(moved.status(), StatusCode::SEE_OTHER);
    let stable = moved.headers()["location"].to_str().unwrap();
    assert_eq!(stable, format!("/notes?id={}", atlas::notes::text_hash(original)));
    assert!(!t.path().join("notes").join(original).exists());
    let renamed = post_form(&st, "/notes/sections/move", "path=Projects%2FIdeas&parent=Projects&name=Research").await;
    assert_eq!(renamed.status(), StatusCode::SEE_OTHER);
    let reopened = state(t.path());
    for url in [stable, "/notes?path=Projects%2FAI%20ideas.md"] {
        let response = get(&reopened, url).await;
        assert_eq!(response.status(), StatusCode::OK);
        let page = body_string(response).await;
        assert!(page.contains("Lab Notes") && page.contains("<strong>Bold</strong>") && page.contains("Research"));
    }
}

#[tokio::test]
async fn dashboard_inbox_files_one_capture_and_rejects_a_stale_filing_request() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let inbox = "\u{feff}---\r\ntitle: Inbox\r\n---\r\n# Inbox\r\nKeep this note.\r\n- 2026-11-24 — First capture\r\n- 2026-11-25 — Second capture\r\n";
    put(t.path(), "notes/Inbox.md", inbox);
    let dashboard = body_string(get(&st, "/").await).await;
    assert!(dashboard.find("Second capture").unwrap() < dashboard.find("First capture").unwrap());
    assert!(!dashboard.contains("Keep this note"));
    let page = body_string(get(&st, "/notes?inbox=true").await).await;
    assert!(page.contains("File as page") && page.contains("Second capture"));

    let base = atlas::notes::text_hash(inbox);
    let form = format!("line=6&base={base}&folder=Projects&title=Filed+capture");
    assert_eq!(post_form(&st, "/notes/inbox/file", &form).await.status(), StatusCode::SEE_OTHER);
    assert_eq!(post_form(&st, "/notes/inbox/file", &form).await.status(), StatusCode::CONFLICT);
    assert_eq!(read(t.path(), "notes/Inbox.md"), inbox.replace("- 2026-11-25 — Second capture\r\n", ""));
    let filed = read(t.path(), "notes/Projects/Filed capture.md");
    assert!(filed.contains("captured_on: 2026-11-25") && filed.ends_with("Second capture\n"));
    assert!(!body_string(get(&st, "/").await).await.contains("Second capture"));
}

#[tokio::test]
async fn workspace_persists_section_and_page_order() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    put(t.path(), "notes/Work/Alpha/First.md", "# First page\n");
    put(t.path(), "notes/Work/Alpha/Last.md", "# Last page\n");
    assert_eq!(post_form(&st, "/notes/sections", "parent=Work&name=Zeta").await.status(), StatusCode::SEE_OTHER);
    let section = "path=Work%2FZeta&neighbor=Work%2FAlpha&earlier=true&section=true&id=";
    assert_eq!(post_form(&st, "/notes/order", section).await.status(), StatusCode::SEE_OTHER);
    assert_eq!(post_form(&st, "/notes/order", section).await.status(), StatusCode::CONFLICT);
    let page = "path=Work%2FAlpha%2FLast.md&neighbor=Work%2FAlpha%2FFirst.md&earlier=true&section=false&id=page";
    assert_eq!(post_form(&st, "/notes/order", page).await.status(), StatusCode::SEE_OTHER);
    let reopened = state(t.path());
    let workspace = body_string(get(&reopened, "/notes?folder=Work%2FAlpha").await).await;
    let tabs = workspace.split_once("aria-label=\"Sections\"").unwrap().1.split("</nav>").next().unwrap();
    assert!(tabs.find(">Zeta</a>").unwrap() < tabs.find(">Alpha</a>").unwrap());
    assert!(workspace.find("Last page").unwrap() < workspace.find("First page").unwrap());
}

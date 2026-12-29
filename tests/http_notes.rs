mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::*;
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;

async fn post_json(st: &atlas::server::AppState, path: &str, value: serde_json::Value) -> axum::response::Response {
    atlas::server::router(st.clone()).oneshot(
        Request::post(path).header("content-type", "application/json").body(Body::from(value.to_string())).unwrap()
    ).await.unwrap()
}

fn seed(dir: &std::path::Path) {
    put(dir, "notes/General.md", "# Household to-dos\nBuy filters\n");
    put(dir, "notes/Projects/AI ideas.md", "---\ntitle: AI Ideas\npinned: true\n---\nDashboard v2\n");
}

async fn upload_attachment(st: &atlas::server::AppState, id: &str, name: &str, bytes: Vec<u8>) -> axum::response::Response {
    atlas::server::router(st.clone()).oneshot(
        Request::post(format!("/notes/attachments?path=General.md&id={id}&name={name}"))
            .body(Body::from(bytes)).unwrap()
    ).await.unwrap()
}

#[tokio::test]
async fn note_attachments_preserve_bytes_through_moves_and_trash() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let note = "General.md";
    let id = atlas::notes::page_id(t.path(), note).unwrap();
    let png = b"\x89PNG\r\n\x1a\nimage bytes";
    let image = upload_attachment(&st, &id, "photo.png", png.to_vec()).await;
    assert_eq!(image.status(), StatusCode::CREATED);
    let image: serde_json::Value = serde_json::from_str(&body_string(image).await).unwrap();
    assert_eq!(image["image"], true);
    let url = image["url"].as_str().unwrap();
    let attachment = get(&st, url).await;
    assert_eq!(attachment.headers()["content-type"], "image/png");
    assert_eq!(attachment.headers()["content-disposition"], "inline; filename*=UTF-8''photo.png");
    assert_eq!(attachment.into_body().collect().await.unwrap().to_bytes().as_ref(), png);

    let initial = read(t.path(), "notes/General.md");
    let base = atlas::notes::autosave_revision(note, &initial);
    let updated = format!("{initial}\n![Photo]({url})\n");
    let saved = post_json(&st, "/notes/autosave", json!({"path":note,"base":base,"text":updated})).await;
    assert_eq!(saved.status(), StatusCode::OK);
    let move_page = json!({"path":note,"id":id,"folder":"Projects","after":false});
    assert_eq!(post_json(&st, "/notes/pages/place", move_page).await.status(), StatusCode::OK);
    let path = format!("/notes?id={id}");
    let page = body_string(get(&st, &path).await).await;
    assert!(page.contains(&format!("src=\"{url}\"")));
    assert!(page.contains("data-path=\"Projects/General.md\""));

    let delete = format!("path=Projects%2FGeneral.md&id={id}&section=false");
    assert_eq!(post_form(&st, "/notes/trash", &delete).await.status(), StatusCode::SEE_OTHER);
    let entry = atlas::notes::trash_entries(t.path()).unwrap().pop().unwrap();
    assert_eq!(get(&st, url).await.status(), StatusCode::OK);
    assert_eq!(post_form(&st, "/notes/trash/restore", &format!("id={}", entry.id)).await.status(), StatusCode::SEE_OTHER);
    assert!(body_string(get(&st, &path).await).await.contains(&format!("src=\"{url}\"")));
}

#[tokio::test]
async fn attachments_download_unrecognized_formats_and_reject_invalid_uploads() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let id = atlas::notes::page_id(t.path(), "General.md").unwrap();
    let file = upload_attachment(&st, &id, "signed%20document.svg", b"<svg></svg>".to_vec()).await;
    assert_eq!(file.status(), StatusCode::CREATED);
    let file: serde_json::Value = serde_json::from_str(&body_string(file).await).unwrap();
    assert_eq!(file["image"], false);
    let response = get(&st, file["url"].as_str().unwrap()).await;
    assert_eq!(response.headers()["content-type"], "application/octet-stream");
    assert_eq!(response.headers()["content-disposition"], "attachment; filename*=UTF-8''signed%20document.svg");
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    assert_eq!(body_string(response).await, "<svg></svg>");
    let icon = format!("{}?icon", file["url"].as_str().unwrap());
    let response = get(&st, &icon).await;
    assert_eq!(response.headers()["content-type"], "image/svg+xml");
    assert_eq!(response.headers()["content-security-policy"], "default-src 'none'; sandbox");
    let drawing = body_string(response).await;
    assert!(drawing.contains("signed") && drawing.contains(">SVG<"));
    put(t.path(), "notes/General.md", &format!("---\natlas_id: {id}\n---\n![signed document.svg]({icon})\n"));
    assert!(body_string(get(&st, &format!("/notes?id={id}")).await).await.contains(&format!("src=\"{icon}\"")));
    assert_eq!(upload_attachment(&st, "stale", "doc.pdf", vec![1]).await.status(), StatusCode::CONFLICT);
    assert_eq!(upload_attachment(&st, &id, "folder%2Fdoc.pdf", vec![1]).await.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(upload_attachment(&st, &id, "large.pdf", vec![0; 25 * 1024 * 1024 + 1]).await.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn notes_resume_follows_page_id_then_falls_back_to_the_remembered_section() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let id = atlas::notes::page_id(t.path(), "Projects/AI ideas.md").unwrap();
    let resume = format!("/notes?resume=true&id={id}&folder=Projects");
    let page = body_string(get(&st, &resume).await).await;
    assert!(page.contains("data-path=\"Projects/AI ideas.md\""));
    assert!(page.contains("data-page-destination=\"Projects\" data-note-section aria-keyshortcuts=\"Shift+F10\" aria-current=\"page\""));

    assert_eq!(post_form(&st, "/notes/sections/move", "path=Projects&name=Research").await.status(), StatusCode::SEE_OTHER);
    let page = body_string(get(&st, &resume).await).await;
    assert!(page.contains("data-path=\"Research/AI ideas.md\""));

    let delete = format!("path=Research%2FAI+ideas.md&id={id}&section=false");
    assert_eq!(post_form(&st, "/notes/trash", &delete).await.status(), StatusCode::SEE_OTHER);
    let fallback = body_string(get(&st, &format!("/notes?resume=true&id={id}&folder=Research")).await).await;
    assert!(fallback.contains("aria-current=\"page\">Research</a>"));
    assert!(!fallback.contains("id=\"note-editor\""));
    let overview = body_string(get(&st, &resume).await).await;
    assert!(overview.contains("aria-current=\"page\">Overview</a>"));
    assert_eq!(get(&st, &format!("/notes?id={id}")).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn notes_trash_restores_pages_and_requires_confirmation_for_section_purge() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let page = "Projects/AI ideas.md";
    let id = atlas::notes::page_id(t.path(), page).unwrap();
    let original = read(t.path(), "notes/Projects/AI ideas.md");
    let delete = format!("path=Projects%2FAI+ideas.md&id={id}&section=false");
    assert_eq!(post_form(&st, "/notes/trash", &delete).await.status(), StatusCode::SEE_OTHER);
    assert!(!t.path().join("notes").join(page).exists());
    assert_eq!(get(&st, &format!("/notes?id={id}")).await.status(), StatusCode::NOT_FOUND);
    let trash = body_string(get(&st, "/notes?trash=true").await).await;
    assert!(trash.contains("AI Ideas") && trash.contains("Delete permanently"));
    let tossed = atlas::notes::trash_entries(t.path()).unwrap().pop().unwrap();
    assert_eq!(post_form(&st, "/notes/trash/restore", &format!("id={}", tossed.id)).await.status(), StatusCode::SEE_OTHER);
    assert_eq!(read(t.path(), "notes/Projects/AI ideas.md"), original);
    assert_eq!(get(&st, &format!("/notes?id={id}")).await.status(), StatusCode::OK);

    assert_eq!(post_form(&st, "/notes/trash", "path=Projects&section=true").await.status(), StatusCode::SEE_OTHER);
    let tossed = atlas::notes::trash_entries(t.path()).unwrap().pop().unwrap();
    assert!(tossed.section);
    let form = format!("id={}", tossed.id);
    assert_eq!(post_form(&st, "/notes/trash/purge", &form).await.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(atlas::notes::trash_entries(t.path()).unwrap().len(), 1);
    let confirmed = format!("{form}&confirmed=true");
    assert_eq!(post_form(&st, "/notes/trash/purge", &confirmed).await.status(), StatusCode::SEE_OTHER);
    assert!(atlas::notes::trash_entries(t.path()).unwrap().is_empty());
    assert!(!t.path().join("notes/Projects").exists());
    assert!(t.path().join("notes/General.md").exists());
}

#[tokio::test]
async fn notes_trash_skips_only_blank_default_named_pages() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    let id = atlas::notes::create_blank_page(t.path(), "").unwrap();
    let delete = format!("path=Untitled.md&id={id}&section=false");
    assert_eq!(post_form(&st, "/notes/trash", "path=Untitled.md&id=stale&section=false").await.status(), StatusCode::CONFLICT);
    assert_eq!(post_form(&st, "/notes/trash", &delete).await.status(), StatusCode::SEE_OTHER);

    for (file, text, kept) in [
        ("Untitled 3.md", "", false),
        ("Untitled 4.md", "---\ntitle: \"\"\n---\n \t\n", false),
        ("Untitled 5.md", "# Saved heading\n", true),
        ("Untitled 6.md", "---\ntitle: Plans\n---\n", true),
        ("Untitled 7.md", "---\ncaptured_on: 2026-12-13\n---\n", true),
        ("Untitled 8.md", "---\n# A saved comment\ntitle: \"\"\n---\n", true),
        ("Plans.md", "", true),
    ] {
        put(t.path(), &format!("notes/{file}"), text);
        let id = atlas::notes::page_id(t.path(), file).unwrap();
        let form = format!("path={}&id={id}&section=false", file.replace(' ', "+"));
        assert_eq!(post_form(&st, "/notes/trash", &form).await.status(), StatusCode::SEE_OTHER);
        assert!(!t.path().join("notes").join(file).exists());
        let entries = atlas::notes::trash_entries(t.path()).unwrap();
        assert_eq!(entries.iter().any(|entry| entry.path == file), kept, "{file}");
    }
    assert!(!t.path().join("notes/Untitled.md").exists());
    assert_eq!(atlas::notes::trash_entries(t.path()).unwrap().len(), 5);
}

#[tokio::test]
async fn notes_trash_skips_default_named_sections_with_only_placeholders() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    put(t.path(), "notes/Untitled/.order.json", r#"["Untitled 3.md"]"#);
    put(t.path(), "notes/Untitled/Untitled 3.md", "");
    put(t.path(), "notes/Untitled 2/Untitled.md", "# Saved note\n");
    put(t.path(), "notes/Untitled 3/attachment.bin", "legacy attachment");
    std::fs::create_dir_all(t.path().join("notes/Named section")).unwrap();

    for (section, kept) in [("Untitled", false), ("Untitled 2", true), ("Untitled 3", true), ("Named section", true)] {
        let form = format!("path={}&section=true", section.replace(' ', "+"));
        assert_eq!(post_form(&st, "/notes/trash", &form).await.status(), StatusCode::SEE_OTHER);
        assert!(!t.path().join("notes").join(section).exists());
        let entries = atlas::notes::trash_entries(t.path()).unwrap();
        assert_eq!(entries.iter().any(|entry| entry.path == section), kept, "{section}");
    }
}

#[tokio::test]
async fn subpages_keep_nested_order_and_can_be_promoted() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    for (file, title) in [("a", "Alpha page"), ("b", "Bravo page"), ("z", "Parent page")] {
        put(t.path(), &format!("notes/{file}.md"), &format!("# {title}\n"));
    }
    let id = |file| atlas::notes::page_id(t.path(), file).unwrap();
    let form = |file, parent: &str| format!("path={file}&id={}&parent_id={parent}", id(file));
    assert_eq!(post_form(&st, "/notes/pages/parent", &form("a.md", &id("z.md"))).await.status(), StatusCode::SEE_OTHER);
    assert_eq!(post_form(&st, "/notes/pages/parent", &form("b.md", &id("a.md"))).await.status(), StatusCode::SEE_OTHER);
    assert_eq!(post_form(&st, "/notes/pages/parent", &form("z.md", &id("b.md"))).await.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let page = body_string(get(&state(t.path()), "/notes").await).await;
    assert!(page.find("Parent page").unwrap() < page.find("Alpha page").unwrap());
    assert!(page.contains("data-note-depth=\"1\"") && page.contains("data-note-depth=\"2\""));
    assert!(page.contains("aria-expanded=\"true\" aria-label=\"Subpages of Parent page\""));
    assert!(page.contains("aria-expanded=\"true\" aria-label=\"Subpages of Alpha page\""));
    assert!(!page.contains("Subpages of Bravo page"));
    let search = body_string(get(&state(t.path()), "/notes?q=page").await).await;
    assert!(!search.contains("data-subpages-toggle"));
    assert_eq!(post_form(&st, "/notes/pages/parent", &form("b.md", "")).await.status(), StatusCode::SEE_OTHER);
    assert!(!read(t.path(), "notes/b.md").contains("atlas_parent"));
    assert_eq!(post_form(&st, "/notes/trash", &format!("path=z.md&id={}&section=false", id("z.md"))).await.status(), StatusCode::SEE_OTHER);
    let page = body_string(get(&st, "/notes").await).await;
    assert!(page.contains("Alpha page") && !page.contains("data-note-depth=\"1\""));
    let parent = atlas::notes::trash_entries(t.path()).unwrap().pop().unwrap();
    assert_eq!(post_form(&st, "/notes/trash/restore", &format!("id={}", parent.id)).await.status(), StatusCode::SEE_OTHER);
    let page = body_string(get(&st, "/notes").await).await;
    assert!(page.contains("data-note-depth=\"1\""));
}

#[tokio::test]
async fn notes_support_sections_without_moving_root_pages() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    put(t.path(), "notes/Loose.md", "# Loose page\n");
    let general = body_string(get(&st, "/notes").await).await;
    assert!(general.contains("id=\"new-section\"") && general.contains("Loose page"));
    assert!(general.contains("aria-current=\"page\">Overview</a>"));
    assert!(!general.contains("New notebook") && !general.contains("aria-label=\"Notebooks\""));

    let response = post_form(&st, "/notes/sections", "name=Ideas").await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let section = response.headers()["location"].to_str().unwrap();
    assert_eq!(section, "/notes?folder=.general%2FIdeas");
    let response = post_form(&st, "/notes", "folder=.general%2FIdeas&title=Section+page").await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let page = response.headers()["location"].to_str().unwrap();
    let view = body_string(get(&st, page).await).await;
    assert!(view.contains("aria-current=\"page\">Ideas</a>") && view.contains("Section page"));
    assert!(!view.contains("Loose page") && !view.contains(">.general</a>"));
    let general = body_string(get(&st, "/notes").await).await;
    assert!(general.contains("aria-current=\"page\">Overview</a>") && general.contains("Loose page"));
    assert_eq!(read(t.path(), "notes/Loose.md"), "# Loose page\n");
}

#[tokio::test]
async fn legacy_folders_appear_in_the_same_section_row() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    put(t.path(), "notes/Work/Root page.md", "# Root page\n");

    let root = body_string(get(&st, "/notes?folder=Work").await).await;
    assert!(root.contains("Root page") && root.contains("Organize section"));
    assert!(root.contains(">Overview</a>") && root.contains("aria-current=\"page\">Work</a>"));
    assert!(root.contains("name=\"folder\" value=\"Work\""));

    assert_eq!(post_form(&st, "/notes/sections", "parent=Work&name=Research").await.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(post_form(&st, "/notes/sections", "parent=&name=Notebook").await.status(), StatusCode::UNPROCESSABLE_ENTITY);
    put(t.path(), "notes/Work/Research/Old/Legacy.md", "# An older page\n");

    let section = body_string(get(&st, "/notes?folder=Work%2FResearch").await).await;
    let tabs = section.find("aria-label=\"Sections\"").unwrap();
    assert!(tabs < section.find("aria-label=\"Pages\"").unwrap());
    assert!(section.contains(">Overview</a>") && section.contains("aria-current=\"page\">Work / Research</a>"));
    assert!(section.contains("name=\"folder\" value=\"Work/Research\""));
    assert_eq!(post_form(&st, "/notes/sections", "parent=Work%2FResearch&name=Nested").await.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(post_form(&st, "/notes/sections/move", "path=Work%2FResearch&parent=&name=Nested").await.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(post_form(&st, "/notes", "folder=Work%2FResearch%2FNested&title=A+page").await.status(), StatusCode::UNPROCESSABLE_ENTITY);

    let legacy = body_string(get(&st, "/notes?folder=Work%2FResearch%2FOld").await).await;
    assert!(legacy.contains(">Work / Research / Old</a>") && legacy.contains("An older page"));
    assert!(!legacy.contains("aria-label=\"Subsections\""));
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
    assert!(page.contains("role=\"textbox\"") && page.contains("Dashboard v2"));
    assert!(!page.contains("id=\"note-preview\"") && !page.contains("Organize page"));
    let path = "Projects/AI ideas.md";
    let revision = atlas::notes::autosave_revision(path, &read(t.path(), "notes/Projects/AI ideas.md"));
    assert!(page.contains(&format!("data-base=\"{revision}\"")));
}

#[tokio::test]
async fn new_pages_open_blank_in_the_current_section_and_autosave_title_and_content() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    seed(t.path());
    let created = post_form(&st, "/notes", "folder=Projects").await;
    assert_eq!(created.status(), StatusCode::SEE_OTHER);
    let location = created.headers()["location"].to_str().unwrap();
    assert!(location.ends_with("&new=true"));
    let page = body_string(get(&st, location).await).await;
    assert!(page.contains("placeholder=\"Untitled\" value=\"\"") && page.contains("autofocus"));
    let rel = "Projects/Untitled.md";
    let initial = read(t.path(), "notes/Projects/Untitled.md");
    let base = atlas::notes::text_hash(&initial);
    let changes = json!({"path": rel, "base": base, "title": "Lab Notes", "text": "**Bold**\n"});
    let saved = post_json(&st, "/notes/autosave", changes.clone()).await;
    assert_eq!(saved.status(), StatusCode::OK);
    let revision: serde_json::Value = serde_json::from_str(&body_string(saved).await).unwrap();
    let updated = read(t.path(), "notes/Projects/Untitled.md");
    assert!(updated.contains("title: \"Lab Notes\"") && updated.ends_with("**Bold**\n"));
    assert_eq!(post_json(&st, "/notes/autosave", changes).await.status(), StatusCode::CONFLICT);
    assert_eq!(post_json(&st, "/notes/autosave", json!({"path": rel, "base": revision["base"], "title": "New title"})).await.status(), StatusCode::OK);
    let refreshed = body_string(get(&st, location).await).await;
    assert!(refreshed.contains("value=\"New title\"") && refreshed.contains("<strong>Bold</strong>"));
    let retitled = read(t.path(), "notes/Projects/Untitled.md");
    assert_eq!(retitled, updated.replace("Lab Notes", "New title"));
}

#[tokio::test]
async fn notes_autosave_preserves_new_parent_metadata_and_rejects_external_edits() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    let path = "Child.md";
    let original = "# Child\n";
    put(t.path(), "notes/Child.md", original);
    put(t.path(), "notes/Parent.md", "# Parent\n");
    let id = atlas::notes::page_id(t.path(), path).unwrap();
    let parent = atlas::notes::page_id(t.path(), "Parent.md").unwrap();
    let base = atlas::notes::autosave_revision(path, original);
    let page = body_string(get(&st, &format!("/notes?id={id}")).await).await;
    assert!(page.contains(&format!("data-base=\"{base}\"")));

    let change_parent = format!("path={path}&id={id}&parent_id={parent}");
    assert_eq!(post_form(&st, "/notes/pages/parent", &change_parent).await.status(), StatusCode::SEE_OTHER);
    let legacy = json!({"path": path, "base": atlas::notes::text_hash(original), "text": "Old editor draft\n"});
    assert_eq!(post_json(&st, "/notes/autosave", legacy).await.status(), StatusCode::CONFLICT);
    let save = post_json(&st, "/notes/autosave", json!({"path": path, "base": base, "text": "# Child\n\nDraft\n"})).await;
    assert_eq!(save.status(), StatusCode::OK);
    let revision: serde_json::Value = serde_json::from_str(&body_string(save).await).unwrap();
    let saved = read(t.path(), "notes/Child.md");
    assert!(saved.contains(&format!("atlas_parent: \"{parent}\"")));
    assert!(saved.ends_with("Draft\n"));

    let external = saved.replace("Draft", "External edit");
    put(t.path(), "notes/Child.md", &external);
    let stale = json!({"path": path, "base": revision["base"], "text": "Old editor draft\n"});
    assert_eq!(post_json(&st, "/notes/autosave", stale).await.status(), StatusCode::CONFLICT);
    assert_eq!(read(t.path(), "notes/Child.md"), external);
}

#[tokio::test]
async fn page_placement_reorders_multiple_positions_and_keeps_links_when_moved() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    put(t.path(), "notes/Work/Alpha.md", "# Alpha page\n");
    put(t.path(), "notes/Work/Bravo.md", "# Bravo page\n");
    put(t.path(), "notes/Work/Charlie.md", "# Charlie page\n");
    put(t.path(), "notes/Home/Charlie.md", "# Existing page\n");
    let id = atlas::notes::text_hash("Work/Charlie.md");
    let place = "/notes/pages/place";
    let reorder = json!({"path": "Work/Charlie.md", "id": id, "folder": "Work", "anchor": "Work/Alpha.md", "after": false});
    assert_eq!(post_json(&st, place, reorder).await.status(), StatusCode::OK);
    let workspace = body_string(get(&st, "/notes?folder=Work").await).await;
    assert!(workspace.find("Charlie page").unwrap() < workspace.find("Alpha page").unwrap());
    let moved = post_json(&st, place, json!({"path": "Work/Charlie.md", "id": id, "folder": "Home", "after": false})).await;
    assert_eq!(moved.status(), StatusCode::OK);
    let moved: serde_json::Value = serde_json::from_str(&body_string(moved).await).unwrap();
    assert_eq!(moved["moved"], true);
    assert!(read(t.path(), "notes/Home/Charlie 2.md").ends_with("# Charlie page\n"));
    assert_eq!(read(t.path(), "notes/Home/Charlie.md"), "# Existing page\n");
    assert!(!t.path().join("notes/Work/Charlie.md").exists());
    let reopened = state(t.path());
    let page = body_string(get(&reopened, moved["href"].as_str().unwrap()).await).await;
    assert!(page.contains("data-path=\"Home/Charlie 2.md\""));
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
    assert_eq!(post_form(&st, "/notes", "folder=Projects&title=Server+improvements").await.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(post_form(&st, "/notes/sections", "name=Projects").await.status(), StatusCode::SEE_OTHER);
    let resp = post_form(&st, "/notes", "folder=.general%2FProjects&title=Server+improvements").await;
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    let id = atlas::notes::page_id(t.path(), ".general/Projects/Server improvements.md").unwrap();
    assert_eq!(resp.headers()["location"], format!("/notes?id={id}"));
    assert!(t.path().join("notes/.general/Projects/Server improvements.md").exists());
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
    let response = post_form(&st, "/notes/sections", "name=Ideas").await;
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
    let form = format!("path=Projects%2FAI+ideas.md&base={base}&folder=.general%2FIdeas&title=Lab+Notes");
    let moved = post_form(&st, "/notes/pages/move", &form).await;
    assert_eq!(moved.status(), StatusCode::SEE_OTHER);
    let stable = moved.headers()["location"].to_str().unwrap();
    assert_eq!(stable, format!("/notes?id={}", atlas::notes::text_hash(original)));
    assert!(!t.path().join("notes").join(original).exists());
    let renamed = post_form(&st, "/notes/sections/move", "path=.general%2FIdeas&name=Research").await;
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
    put(t.path(), "notes/.general/Alpha/First.md", "# First page\n");
    put(t.path(), "notes/.general/Alpha/Last.md", "# Last page\n");
    assert_eq!(post_form(&st, "/notes/sections", "name=Zeta").await.status(), StatusCode::SEE_OTHER);
    let section = "path=.general%2FZeta&neighbor=.general%2FAlpha&earlier=true&section=true&id=";
    assert_eq!(post_form(&st, "/notes/order", section).await.status(), StatusCode::SEE_OTHER);
    assert_eq!(post_form(&st, "/notes/order", section).await.status(), StatusCode::CONFLICT);
    let page = "path=.general%2FAlpha%2FLast.md&neighbor=.general%2FAlpha%2FFirst.md&earlier=true&section=false&id=page";
    assert_eq!(post_form(&st, "/notes/order", page).await.status(), StatusCode::SEE_OTHER);
    let reopened = state(t.path());
    let workspace = body_string(get(&reopened, "/notes?folder=.general%2FAlpha").await).await;
    let tabs = workspace.split_once("aria-label=\"Sections\"").unwrap().1.split("</nav>").next().unwrap();
    assert!(tabs.find(">Zeta</a>").unwrap() < tabs.find(">Alpha</a>").unwrap());
    assert!(workspace.find("Last page").unwrap() < workspace.find("First page").unwrap());
}

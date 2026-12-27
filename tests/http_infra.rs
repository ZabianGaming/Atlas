mod common;

use std::time::Duration;

use axum::http::StatusCode;
use common::*;
use http_body_util::BodyExt;

#[tokio::test]
async fn health_ok() {
    let t = tempfile::tempdir().unwrap();
    let resp = get(&state(t.path()), "/health").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(body_string(resp).await, "atlas");
}

#[tokio::test]
async fn edge_launch_redirect_preserves_atlas_origin_and_port() {
    use axum::{body::Body, http::{header, Request}};
    use tower::ServiceExt;

    let t = tempfile::tempdir().unwrap();
    let resp = atlas::server::router(state(t.path()))
        .oneshot(Request::get("/launch").header(header::HOST, "localhost:9123").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(resp.headers()[header::LOCATION], "http://127.0.0.1:9123/");
}

#[tokio::test]
async fn serves_embedded_css() {
    let t = tempfile::tempdir().unwrap();
    let resp = get(&state(t.path()), "/assets/theme.css").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp.headers()["content-type"].to_str().unwrap().starts_with("text/css"));
    assert_eq!(resp.headers()["cache-control"], "no-cache");
}

#[tokio::test]
async fn missing_asset_404() {
    let t = tempfile::tempdir().unwrap();
    assert_eq!(get(&state(t.path()), "/assets/nope.css").await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn sse_emits_changed() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    let resp = get(&st, "/events").await;
    assert!(resp.headers()["content-type"].to_str().unwrap().starts_with("text/event-stream"));
    let mut body = resp.into_body();
    st.changes.send(()).unwrap();
    let frame = tokio::time::timeout(Duration::from_secs(2), body.frame()).await.unwrap().unwrap().unwrap();
    let text = String::from_utf8(frame.into_data().unwrap().to_vec()).unwrap();
    assert!(text.contains("event: changed"), "{text}");
}

#[tokio::test]
async fn notify_changed_writes_index_once() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    put(t.path(), "recurring/mortgage.md", "---\ntitle: Mortgage\nschedule: monthly 1\n---\n");
    st.notify_changed();
    let idx = read(t.path(), "INDEX.md");
    assert!(idx.contains("Mortgage"));
    let m1 = std::fs::metadata(t.path().join("INDEX.md")).unwrap().modified().unwrap();
    std::thread::sleep(Duration::from_millis(20));
    st.notify_changed();
    let m2 = std::fs::metadata(t.path().join("INDEX.md")).unwrap().modified().unwrap();
    assert_eq!(m1, m2);
}

#[tokio::test]
async fn watcher_reports_outside_edits_but_not_index() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    let _w = atlas::server::watch::spawn_watcher(st.clone()).unwrap();
    let mut rx = st.changes.subscribe();
    tokio::time::sleep(Duration::from_millis(200)).await;
    put(t.path(), "INDEX.md", "x");
    put(t.path(), "log/2026-11.jsonl", "{}");
    assert!(tokio::time::timeout(Duration::from_millis(1200), rx.recv()).await.is_err(), "generated files must not trigger");
    put(t.path(), "recurring/mortgage.md", "---\nschedule: monthly 1\n---\n");
    assert!(tokio::time::timeout(Duration::from_secs(3), rx.recv()).await.is_ok());
}

async fn request(st: &atlas::server::AppState, method: &str, uri: &str, headers: &[(&str, &str)]) -> StatusCode {
    use tower::ServiceExt;
    let mut b = axum::http::Request::builder().method(method).uri(uri);
    for (k, v) in headers {
        b = b.header(*k, *v);
    }
    atlas::server::router(st.clone()).oneshot(b.body(axum::body::Body::empty()).unwrap()).await.unwrap().status()
}

#[tokio::test]
async fn cross_site_post_is_rejected() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    put(t.path(), "recurring/mortgage.md", "---\nschedule: monthly 1\n---\n");
    let s = request(&st, "POST", "/recurring/mortgage/complete", &[("origin", "https://evil.example")]).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(!read(t.path(), "recurring/mortgage.md").contains("last_done"));
    let s = request(&st, "POST", "/recurring/mortgage/complete", &[("origin", "null")]).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let s = request(&st, "POST", "/recurring/mortgage/complete", &[("origin", "http://127.0.0.1:7878"), ("host", "127.0.0.1:7878")]).await;
    assert_eq!(s, StatusCode::OK);
    let s = request(&st, "POST", "/recurring/mortgage/undo", &[("origin", "http://localhost:7878"), ("content-type", "application/x-www-form-urlencoded")]).await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn foreign_host_is_rejected() {
    let t = tempfile::tempdir().unwrap();
    let st = state(t.path());
    assert_eq!(request(&st, "GET", "/", &[("host", "evil.example:7878")]).await, StatusCode::FORBIDDEN);
    assert_eq!(request(&st, "GET", "/health", &[("host", "localhost:7878")]).await, StatusCode::OK);
    assert_eq!(request(&st, "GET", "/health", &[("host", "127.0.0.1")]).await, StatusCode::OK);
}

#[tokio::test]
async fn version_is_stable_per_process_and_unique_per_start() {
    let t = tempfile::tempdir().unwrap();
    let a = state(t.path());
    let v1 = body_string(get(&a, "/version").await).await;
    let v2 = body_string(get(&a, "/version").await).await;
    assert!(!v1.is_empty());
    assert_eq!(v1, v2);
    let b = state(t.path());
    assert_ne!(v1, body_string(get(&b, "/version").await).await);
}

#[tokio::test]
async fn receipts_link_needs_phone_sync_and_survives_menu_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let plain = state(dir.path());
    let linked = plain.clone().with_receipts_url(Some("https://atlas.example.com/receipts/".into()));
    let link = r#"<a href="https://atlas.example.com/receipts/" target="_blank" rel="noopener">"#;
    for page in ["/", "/lists", "/notes", "/calendar", "/recurring", "/fragments/shell?nav=notes"] {
        assert!(body_string(get(&linked, page).await).await.contains(link), "{page}");
        assert!(!body_string(get(&plain, page).await).await.contains("/receipts/"), "{page}");
    }
}

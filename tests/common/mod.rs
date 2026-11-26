#![allow(dead_code)]

use std::path::Path;
use std::sync::Arc;

use atlas::server::{router, AppState, FixedClock};
use atlas::store::Store;
use axum::body::Body;
use axum::http::{Request, Response};
use chrono::NaiveDate;
use http_body_util::BodyExt;
use tower::ServiceExt;

pub fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

pub fn state(dir: &Path) -> AppState {
    std::fs::create_dir_all(dir.join("recurring")).unwrap();
    AppState::new(Store::new(dir.to_path_buf()), Arc::new(FixedClock(d(2026, 11, 25))))
}

pub fn put(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

pub fn read(dir: &Path, rel: &str) -> String {
    std::fs::read_to_string(dir.join(rel)).unwrap()
}

pub async fn get(state: &AppState, uri: &str) -> Response<Body> {
    router(state.clone()).oneshot(Request::get(uri).body(Body::empty()).unwrap()).await.unwrap()
}

pub async fn post_form(state: &AppState, uri: &str, form: &str) -> Response<Body> {
    router(state.clone())
        .oneshot(
            Request::post(uri)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from(form.to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
}

pub async fn body_string(resp: Response<Body>) -> String {
    String::from_utf8(resp.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap()
}

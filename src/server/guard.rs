//! Request guard: Atlas only answers its own pages.
//!
//! - Any request whose `Host` isn't localhost is refused (blocks DNS rebinding).
//! - Any state-changing request with an `Origin` from another site is refused
//!   (blocks other web pages from submitting forms to Atlas).
//!
//! Requests without these headers (scripts, curl, tests) are allowed: browsers
//! always send `Origin` on cross-site POSTs.

use axum::extract::Request;
use axum::http::{header, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

fn is_local_host(host_port: &str) -> bool {
    let host = host_port.rsplit_once(':').map(|(h, _)| h).unwrap_or(host_port);
    matches!(host.to_ascii_lowercase().as_str(), "127.0.0.1" | "localhost")
}

fn is_local_origin(origin: &str) -> bool {
    origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
        .is_some_and(|rest| is_local_host(rest.trim_end_matches('/')))
}

pub async fn guard(req: Request, next: Next) -> Response {
    let headers = req.headers();
    if let Some(host) = headers.get(header::HOST) {
        if !host.to_str().is_ok_and(is_local_host) {
            return (StatusCode::FORBIDDEN, "Atlas only answers on localhost").into_response();
        }
    }
    let changes_state = !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if changes_state {
        if let Some(origin) = headers.get(header::ORIGIN) {
            if !origin.to_str().is_ok_and(is_local_origin) {
                return (StatusCode::FORBIDDEN, "cross-site request refused").into_response();
            }
        }
    }
    next.run(req).await
}

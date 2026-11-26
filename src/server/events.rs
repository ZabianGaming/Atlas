//! Server-Sent Events: tells the page when data changed.

use std::convert::Infallible;
use std::time::Duration;

use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::stream::Stream;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;

use super::AppState;

pub async fn sse(State(state): State<AppState>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    // Lagged receivers still just mean "something changed".
    let stream = BroadcastStream::new(state.changes.subscribe())
        .map(|_| Ok(Event::default().event("changed").data("1")));
    Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(30)))
}

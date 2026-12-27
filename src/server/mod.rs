//! HTTP server: state, routes, and background tasks.

pub mod assets;
mod calendar;
pub mod checklists;
pub mod dashboard;
pub mod events;
pub mod guard;
pub mod listviews;
pub mod notes_page;
pub mod panels;
mod recurrence;
pub mod recurring;
pub mod views;
pub mod watch;

use std::sync::Arc;

use axum::http::{header, uri::Authority, HeaderMap};
use axum::response::Redirect;
use axum::routing::{get, post};
use axum::Router;
use chrono::NaiveDate;
use tokio::sync::broadcast;

use crate::index::{render_index, write_index_if_changed};
use crate::model::Snapshot;
use crate::store::Store;

pub trait Clock: Send + Sync {
    fn today(&self) -> NaiveDate;
}

/// The local calendar date.
pub struct SystemClock;

impl Clock for SystemClock {
    fn today(&self) -> NaiveDate {
        chrono::Local::now().date_naive()
    }
}

/// A fixed date, for tests.
pub struct FixedClock(pub NaiveDate);

impl Clock for FixedClock {
    fn today(&self) -> NaiveDate {
        self.0
    }
}

#[derive(Clone)]
pub struct AppState {
    pub store: Arc<Store>,
    pub clock: Arc<dyn Clock>,
    /// Fires whenever data changed; the page refreshes on each message.
    pub changes: broadcast::Sender<()>,
    /// Unique per server start. The page reloads itself when this changes,
    /// so a rebuilt atlas.exe shows up without touching the window.
    pub build_id: Arc<str>,
    /// Where the online Receipts app opens. Set when phone sync is configured.
    pub receipts_url: Option<Arc<str>>,
}

fn new_build_id() -> Arc<str> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    format!("{}-{nanos:x}-{}", env!("CARGO_PKG_VERSION"), COUNTER.fetch_add(1, Ordering::Relaxed)).into()
}

impl AppState {
    pub fn new(store: Store, clock: Arc<dyn Clock>) -> Self {
        let (changes, _) = broadcast::channel(16);
        AppState { store: Arc::new(store), clock, changes, build_id: new_build_id(), receipts_url: None }
    }

    pub fn with_receipts_url(mut self, url: Option<String>) -> Self {
        self.receipts_url = url.map(Into::into);
        self
    }

    /// The sidebar and top bar for a page.
    pub(crate) fn shell(&self, nav: &'static str, snap: &Snapshot) -> views::Shell {
        views::Shell::new(nav, snap, self.clock.today(), self.receipts_url.clone())
    }

    /// Regenerate INDEX.md (only written if it changed) and tell listeners.
    pub fn notify_changed(&self) {
        self.refresh_index();
        let _ = self.changes.send(());
    }

    pub fn refresh_index(&self) {
        let snap = self.store.load_all();
        let content = render_index(&snap, self.clock.today());
        if let Err(e) = write_index_if_changed(self.store.root(), &content) {
            tracing::warn!("couldn't write INDEX.md: {e}");
        }
    }
}

/// Keep browser settings tied to Atlas's existing origin after Edge opens its window.
async fn launch_redirect(headers: HeaderMap) -> Redirect {
    let authority = headers.get(header::HOST)
        .and_then(|host| host.to_str().ok())
        .and_then(|host| host.parse::<Authority>().ok());
    match authority {
        Some(host) => match host.port_u16() {
            Some(port) => Redirect::temporary(&format!("http://127.0.0.1:{port}/")),
            None => Redirect::temporary("http://127.0.0.1/"),
        },
        None => Redirect::temporary("/"),
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(dashboard::index))
        .route("/launch", get(launch_redirect))
        .route("/daily-summary", get(dashboard::daily_summary))
        .route("/calendar", get(calendar::page))
        .route("/calendar/period", get(calendar::period))
        .route("/calendar/new", get(calendar::new_event).post(calendar::create))
        .route("/calendar/event", get(calendar::details))
        .route("/calendar/edit", get(calendar::edit).post(calendar::update))
        .route("/calendar/complete", post(calendar::complete))
        .route("/calendar/reopen", post(calendar::reopen))
        .route("/calendar/delete", get(calendar::confirm_delete).post(calendar::delete))
        .route("/fragments/dashboard", get(dashboard::fragment))
        .route("/fragments/calendar", get(dashboard::calendar_fragment))
        .route("/fragments/shell", get(dashboard::shell_fragment))
        .route("/recurring/{id}/complete", post(dashboard::complete))
        .route("/recurring/{id}/undo", post(dashboard::undo))
        .route("/recurring/{id}/snooze", post(dashboard::snooze))
        .route("/recurring", get(recurring::list).post(recurring::create))
        .route("/recurring/new", get(recurring::new_form))
        .route("/recurring/{id}/edit", get(recurring::edit_form))
        .route("/recurring/{id}", post(recurring::update))
        .route("/recurring/{id}/delete", post(recurring::delete))
        .route("/lists", get(checklists::page).post(checklists::create))
        .route("/lists/{id}/items", post(checklists::add))
        .route("/lists/{id}/items/{index}/toggle", post(checklists::toggle))
        .route("/lists/{id}/items/{index}/edit", post(checklists::update))
        .route("/lists/{id}/archive", post(checklists::archive))
        .route("/lists/{id}/delete", post(checklists::delete))
        .route("/lists/{id}/move", post(checklists::move_card))
        .route("/quick", post(checklists::quick))
        .route("/notes", get(notes_page::page).post(notes_page::create))
        .route("/notes/save", post(notes_page::save))
        .route("/notes/autosave", post(notes_page::autosave))
        .route("/notes/attachments", post(notes_page::attach)
            .layer(axum::extract::DefaultBodyLimit::max(crate::notes::MAX_ATTACHMENT_SIZE)))
        .route("/notes/attachments/{id}/{name}", get(notes_page::attachment))
        .route("/notes/preview", post(notes_page::preview))
        .route("/notes/sections", post(notes_page::create_section))
        .route("/notes/sections/move", post(notes_page::organize_section))
        .route("/notes/pages/parent", post(notes_page::set_parent))
        .route("/notes/trash", post(notes_page::move_to_trash))
        .route("/notes/trash/restore", post(notes_page::restore))
        .route("/notes/trash/purge", post(notes_page::purge))
        .route("/notes/pages/move", post(notes_page::organize_page))
        .route("/notes/pages/place", post(notes_page::place_page))
        .route("/notes/order", post(notes_page::reorder))
        .route("/notes/inbox/file", post(notes_page::file_capture))
        .route("/health", get(|| async { "atlas" }))
        .route("/version", get(|axum::extract::State(s): axum::extract::State<AppState>| async move { s.build_id.to_string() }))
        .route("/assets/{*path}", get(assets::serve))
        .route("/events", get(events::sse))
        .layer(axum::middleware::from_fn(guard::guard))
        .with_state(state)
}

/// Run the server on `listener` with the file watcher and minute tick.
pub async fn serve(listener: tokio::net::TcpListener, state: AppState) -> anyhow::Result<()> {
    state.refresh_index();
    if crate::autosave::git_available() {
        let root = state.store.root().to_path_buf();
        if let Err(e) = tokio::task::spawn_blocking(move || crate::autosave::commit_all(&root, "atlas startup")).await? {
            tracing::warn!("startup commit failed: {e}");
        }
    }
    crate::autosave::spawn_autosave(
        state.store.root().to_path_buf(),
        state.changes.subscribe(),
        std::time::Duration::from_secs(120),
    );
    let _watcher = watch::spawn_watcher(state.clone())?;
    watch::spawn_tick(state.clone());
    axum::serve(listener, router(state)).await?;
    Ok(())
}

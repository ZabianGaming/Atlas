//! Notes page: notebook tree, editor with live preview, search, create, save.

use askama::Template;
use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::Form;
use serde::Deserialize;

use super::dashboard::render;
use super::views::Shell;
use super::AppState;
use crate::notes::{self, NoteError, NoteRef};

/// Percent-encode for a query-string value.
pub fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub struct NoteRow {
    pub href: String,
    pub path: String,
    pub title: String,
    pub snippet: String,
    pub date_label: String,
    pub pinned: bool,
    pub selected: bool,
}

pub struct Folder {
    pub name: String,
    pub notes: Vec<NoteRow>,
}

pub struct Editor {
    pub path: String,
    pub title: String,
    pub text: String,
    pub base: String,
    pub preview: String,
}

#[derive(Template)]
#[template(path = "notes.html")]
struct NotesPage {
    shell: Shell,
    query: String,
    folders: Vec<Folder>,
    folder_names: Vec<String>,
    editor: Option<Editor>,
    total: usize,
}

#[derive(Template)]
#[template(path = "partials/note_saved.html")]
struct Saved {
    base: String,
    title: String,
}

pub fn note_row(n: &NoteRef, selected: &str) -> NoteRow {
    NoteRow {
        href: format!("/notes?path={}", enc(&n.path)),
        path: n.path.clone(),
        title: n.title.clone(),
        snippet: n.snippet.clone(),
        date_label: n.modified.map(|m| m.format("%b %-d").to_string()).unwrap_or_default(),
        pinned: n.pinned,
        selected: n.path == selected,
    }
}

#[derive(Deserialize, Default)]
pub struct PageQuery {
    #[serde(default)]
    path: String,
    #[serde(default)]
    q: String,
}

fn note_error(e: NoteError) -> Response {
    match e {
        NoteError::NotFound => (StatusCode::NOT_FOUND, "note not found").into_response(),
        NoteError::Conflict => (
            StatusCode::CONFLICT,
            "this note changed on disk since you opened it; copy your text, reload, and merge",
        )
            .into_response(),
        NoteError::Invalid(m) => (StatusCode::UNPROCESSABLE_ENTITY, m).into_response(),
        NoteError::Io(m) => (StatusCode::INTERNAL_SERVER_ERROR, m).into_response(),
    }
}

pub async fn page(State(state): State<AppState>, Query(q): Query<PageQuery>) -> Response {
    let root = state.store.root().to_path_buf();
    let today = state.clock.today();
    let snap = state.store.load_all();
    let editor = if q.path.is_empty() {
        None
    } else {
        match notes::read_note(&root, &q.path) {
            Ok(text) => {
                let title = snap.notes.iter().find(|n| n.path == q.path).map(|n| n.title.clone()).unwrap_or_else(|| q.path.clone());
                Some(Editor {
                    path: q.path.clone(),
                    title,
                    base: notes::text_hash(&text),
                    preview: notes::render_markdown(&text),
                    text,
                })
            }
            Err(e) => return note_error(e),
        }
    };
    let matches = notes::search(&root, &snap.notes, &q.q);
    let mut folders: Vec<Folder> = Vec::new();
    for n in &matches {
        let name = if n.folder.is_empty() { "Notes".to_string() } else { n.folder.clone() };
        let row = note_row(n, &q.path);
        match folders.iter_mut().find(|f| f.name == name) {
            Some(f) => f.notes.push(row),
            None => folders.push(Folder { name, notes: vec![row] }),
        }
    }
    folders.sort_by(|a, b| (a.name != "Notes").cmp(&(b.name != "Notes")).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    let mut folder_names: Vec<String> = snap.notes.iter().map(|n| n.folder.clone()).filter(|f| !f.is_empty()).collect();
    folder_names.sort();
    folder_names.dedup();
    render(&NotesPage {
        shell: Shell::new("notes", &snap, today),
        query: q.q,
        total: snap.notes.len(),
        folders,
        folder_names,
        editor,
    })
}

#[derive(Deserialize)]
pub struct NewNote {
    #[serde(default)]
    folder: String,
    #[serde(default)]
    title: String,
}

pub async fn create(State(state): State<AppState>, Form(f): Form<NewNote>) -> Response {
    match notes::create_note(state.store.root(), &f.folder, &f.title) {
        Ok(rel) => {
            state.notify_changed();
            (StatusCode::SEE_OTHER, [(header::LOCATION, format!("/notes?path={}", enc(&rel)))]).into_response()
        }
        Err(e) => note_error(e),
    }
}

#[derive(Deserialize)]
pub struct SaveForm {
    #[serde(default)]
    path: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    base: String,
}

pub async fn save(State(state): State<AppState>, Form(f): Form<SaveForm>) -> Response {
    let root = state.store.root().to_path_buf();
    if let Err(e) = notes::save_note(&root, &f.path, &f.text, &f.base) {
        return note_error(e);
    }
    state.notify_changed();
    let saved = notes::read_note(&root, &f.path).unwrap_or_default();
    let title = notes::scan_notes(&root).0.into_iter().find(|n| n.path == f.path).map(|n| n.title).unwrap_or(f.path);
    render(&Saved { base: notes::text_hash(&saved), title })
}

#[derive(Deserialize)]
pub struct PreviewForm {
    #[serde(default)]
    text: String,
}

pub async fn preview(Form(f): Form<PreviewForm>) -> Response {
    Html(notes::render_markdown(&f.text)).into_response()
}

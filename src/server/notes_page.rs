use askama::Template;
use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::{Form, Json};
use serde::{Deserialize, Serialize};

use super::dashboard::render;
use super::views::Shell;
use super::AppState;
use crate::model::LoadError;
use crate::notes::{self, NoteError, NoteRef, QuickNote};
use std::path::Path;

fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn page_href(id: &str) -> String {
    format!("/notes?id={}", enc(id))
}

fn folder_href(folder: &str) -> String {
    format!("/notes?folder={}", enc(folder))
}

#[derive(Default)]
struct Neighbors {
    previous: Option<String>,
    next: Option<String>,
}

fn neighbors(paths: &[String], path: &str) -> Neighbors {
    let Some(index) = paths.iter().position(|entry| entry == path) else { return Neighbors::default() };
    Neighbors {
        previous: index.checked_sub(1).map(|i| paths[i].clone()),
        next: paths.get(index + 1).cloned(),
    }
}

struct NoteRow {
    href: String,
    id: String,
    path: String,
    title: String,
    folder: String,
    selected: bool,
}

impl NoteRow {
    fn new(note: &NoteRef, selected: &str) -> Self {
        Self {
            href: page_href(&note.id),
            id: note.id.clone(),
            path: note.path.clone(),
            title: note.title.clone(),
            folder: note.folder.clone(),
            selected: note.path == selected,
        }
    }
}

struct FolderLink {
    href: String,
    path: String,
    label: String,
    selected: bool,
}

impl FolderLink {
    fn new(path: &str, selected: &str, home: &str) -> Self {
        Self {
            href: folder_href(path),
            path: path.into(),
            label: if path.is_empty() { home.into() } else { notes::basename(path).into() },
            selected: path == selected,
        }
    }
}

struct Editor {
    path: String,
    id: String,
    title: String,
    base: String,
    blocks: Vec<notes::EditorBlock>,
    unrendered: String,
    inbox: bool,
    focus_title: bool,
}

#[derive(Template)]
#[template(path = "notes.html")]
struct NotesPage {
    shell: Shell,
    query: String,
    folders: Vec<String>,
    notebooks: Vec<FolderLink>,
    sections: Vec<FolderLink>,
    children: Vec<FolderLink>,
    breadcrumbs: Vec<FolderLink>,
    pages: Vec<NoteRow>,
    pages_url: String,
    folder: String,
    folder_name: String,
    folder_order: Neighbors,
    editor: Option<Editor>,
    inbox: bool,
    captures: Vec<QuickNote>,
    capture_base: String,
    errors: Vec<LoadError>,
}

#[derive(Template)]
#[template(path = "partials/note_saved.html")]
struct Saved {
    base: String,
    title: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PageQuery {
    path: String,
    id: String,
    folder: String,
    q: String,
    inbox: bool,
    new: bool,
}

fn note_error(e: NoteError) -> Response {
    match e {
        NoteError::NotFound => (StatusCode::NOT_FOUND, "Note or section not found.").into_response(),
        NoteError::Conflict => (
            StatusCode::CONFLICT,
            "This note or its location changed. Keep any unsaved text, then reload and try again.",
        )
            .into_response(),
        NoteError::Invalid(m) => (StatusCode::UNPROCESSABLE_ENTITY, m).into_response(),
        NoteError::Io(m) => (StatusCode::INTERNAL_SERVER_ERROR, m).into_response(),
    }
}

fn folders_under(root: &Path, folder: &str, folders: &mut Vec<String>) -> Result<(), NoteError> {
    for path in notes::directory(root, folder)?.sections {
        folders.push(path.clone());
        folders_under(root, &path, folders)?;
    }
    Ok(())
}

pub async fn page(State(state): State<AppState>, Query(q): Query<PageQuery>) -> Response {
    match workspace(&state, q) {
        Ok(page) => render(&page),
        Err(error) => note_error(error),
    }
}

fn workspace(state: &AppState, q: PageQuery) -> Result<NotesPage, NoteError> {
    if !q.path.is_empty() && !notes::valid_note_path(&q.path) {
        return Err(NoteError::NotFound);
    }
    let root = state.store.root();
    let today = state.clock.today();
    let snap = state.store.load_all();
    let note = if !q.id.is_empty() {
        Some(snap.notes.iter().find(|note| note.id == q.id).ok_or(NoteError::NotFound)?)
    } else if !q.path.is_empty() {
        snap.notes.iter().find(|note| note.path == q.path)
            .or_else(|| snap.notes.iter().find(|note| note.id == notes::text_hash(&q.path)))
    } else {
        None
    };
    let selected = note.map(|note| note.path.as_str()).unwrap_or(&q.path);
    let inbox = q.inbox || selected.eq_ignore_ascii_case(notes::INBOX);
    let folder = if inbox {
        String::new()
    } else if !selected.is_empty() {
        notes::parent(selected).to_string()
    } else {
        q.folder
    };
    let current = notes::directory(root, &folder)?;
    let folder_name = notes::basename(&folder).to_string();
    let editor = if selected.is_empty() {
        None
    } else {
        let text = notes::read_note(root, selected)?;
        let (blocks, unrendered) = notes::editor_blocks(crate::frontmatter::split(&text).1);
        let title = note.map_or_else(|| notes::basename(selected), |note| note.title.as_str());
        Some(Editor {
            path: selected.into(),
            id: note.map(|note| note.id.clone()).unwrap_or_else(|| notes::text_hash(selected)),
            title: notes::editor_title(&text, title),
            base: notes::text_hash(&text),
            blocks,
            unrendered,
            inbox,
            focus_title: q.new && !inbox,
        })
    };

    let mut folders = Vec::new();
    let mut errors: Vec<_> = snap.errors.iter().filter(|error| error.rel_path.starts_with("notes/")).cloned().collect();
    if let Err(error) = folders_under(root, "", &mut folders) {
        errors.push(LoadError { rel_path: "notes/".into(), message: format!("{error:?}") });
    }
    let notebook = folder.split('/').next().unwrap_or_default();
    let notebook_dir = notes::directory(root, "")?;
    let notebooks = std::iter::once("").chain(notebook_dir.sections.iter().map(String::as_str))
        .map(|path| FolderLink::new(path, notebook, "General")).collect();
    let section_parent = if folder == notebook { notebook } else { notes::parent(&folder) };
    let siblings = notes::directory(root, section_parent)?.sections;
    let sections = if notebook.is_empty() || siblings.is_empty() {
        Vec::new()
    } else {
        let mut overview = FolderLink::new(section_parent, &folder, "Overview");
        overview.label = "Overview".into();
        std::iter::once(overview).chain(siblings.iter().map(|path| FolderLink::new(path, &folder, ""))).collect()
    };
    let children = if folder == notebook { Vec::new() } else {
        current.sections.iter().map(|path| FolderLink::new(path, &folder, "")).collect()
    };
    let mut breadcrumbs = Vec::new();
    let mut crumb = folder.as_str();
    while !crumb.is_empty() {
        breadcrumbs.push(FolderLink::new(crumb, &folder, ""));
        crumb = notes::parent(crumb);
    }
    breadcrumbs.reverse();
    let folder_order = if folder.is_empty() {
        Neighbors::default()
    } else {
        neighbors(&notes::directory(root, notes::parent(&folder))?.sections, &folder)
    };
    let pages = if !q.q.trim().is_empty() {
        notes::search(root, &snap.notes, &q.q).iter().map(|note| NoteRow::new(note, selected)).collect()
    } else {
        current.pages.iter().filter_map(|path| snap.notes.iter().find(|note| note.path == *path))
            .map(|note| NoteRow::new(note, selected)).collect()
    };
    let context_url = note.map_or_else(|| folder_href(&folder), |note| page_href(&note.id));
    let pages_url = format!("{context_url}&q={}", enc(&q.q));
    let (capture_base, captures) = if inbox { notes::quick_notes(root) } else { Default::default() };
    Ok(NotesPage {
        shell: Shell::new("notes", &snap, today),
        query: q.q, folders, notebooks, sections, children, breadcrumbs, pages, pages_url, folder, folder_name,
        folder_order, editor, inbox, captures, capture_base, errors,
    })
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct NewNote {
    folder: String,
    title: Option<String>,
}

fn redirect(state: &AppState, result: Result<String, NoteError>) -> Response {
    match result {
        Ok(url) => {
            state.notify_changed();
            (StatusCode::SEE_OTHER, [(header::LOCATION, url)]).into_response()
        }
        Err(error) => note_error(error),
    }
}

pub async fn create(State(state): State<AppState>, Form(f): Form<NewNote>) -> Response {
    let root = state.store.root();
    let result = match f.title {
        Some(title) => notes::create_note(root, &f.folder, &title)
            .and_then(|path| notes::page_id(root, &path)).map(|id| page_href(&id)),
        None => notes::create_blank_page(root, &f.folder).map(|id| format!("{}&new=true", page_href(&id))),
    };
    redirect(&state, result)
}

#[derive(Deserialize)]
pub struct CreateSection {
    parent: String,
    name: String,
}

pub async fn create_section(State(state): State<AppState>, Form(form): Form<CreateSection>) -> Response {
    let result = notes::create_section(state.store.root(), &form.parent, form.name.trim()).map(|path| folder_href(&path));
    redirect(&state, result)
}

#[derive(Deserialize)]
pub struct OrganizePage {
    path: String,
    title: String,
    folder: String,
    base: String,
}

pub async fn organize_page(State(state): State<AppState>, Form(form): Form<OrganizePage>) -> Response {
    let result = notes::move_page(state.store.root(), &form.path, &form.folder, &form.title, &form.base).map(|id| page_href(&id));
    redirect(&state, result)
}

#[derive(Deserialize)]
pub struct PlacePage {
    path: String,
    id: String,
    folder: String,
    anchor: Option<String>,
    after: bool,
}

#[derive(Serialize)]
struct Placement {
    href: String,
    moved: bool,
}

pub async fn place_page(State(state): State<AppState>, Json(form): Json<PlacePage>) -> Response {
    let anchor = form.anchor.as_deref().map(|path| (path, form.after));
    match notes::place_page(state.store.root(), &form.path, &form.id, &form.folder, anchor) {
        Ok(moved) => {
            state.notify_changed();
            Json(Placement { href: page_href(&form.id), moved }).into_response()
        }
        Err(error) => note_error(error),
    }
}

#[derive(Deserialize)]
pub struct OrganizeSection {
    path: String,
    parent: String,
    name: String,
}

pub async fn organize_section(State(state): State<AppState>, Form(form): Form<OrganizeSection>) -> Response {
    let result = notes::move_section(state.store.root(), &form.path, &form.parent, form.name.trim()).map(|path| folder_href(&path));
    redirect(&state, result)
}

#[derive(Deserialize)]
pub struct OrderForm {
    path: String,
    neighbor: String,
    earlier: bool,
    section: bool,
    id: String,
}

pub async fn reorder(State(state): State<AppState>, Form(form): Form<OrderForm>) -> Response {
    let result = notes::reorder(state.store.root(), &form.path, &form.neighbor, form.earlier, form.section).map(|()| {
        if form.section { folder_href(&form.path) } else { page_href(&form.id) }
    });
    redirect(&state, result)
}

#[derive(Deserialize)]
pub struct CaptureForm {
    line: usize,
    base: String,
    folder: String,
    title: String,
}

pub async fn file_capture(State(state): State<AppState>, Form(form): Form<CaptureForm>) -> Response {
    let root = state.store.root();
    let result = notes::file_capture(root, form.line, &form.base, &form.folder, &form.title)
        .and_then(|path| notes::page_id(root, &path))
        .map(|id| page_href(&id));
    redirect(&state, result)
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct SaveForm {
    path: String,
    text: String,
    base: String,
    body_only: bool,
}

pub async fn save(State(state): State<AppState>, Form(f): Form<SaveForm>) -> Response {
    let root = state.store.root();
    let result = if f.body_only {
        notes::save_note_body(root, &f.path, &f.text, &f.base)
    } else {
        notes::save_note(root, &f.path, &f.text, &f.base)
    };
    let base = match result {
        Ok(base) => base,
        Err(error) => return note_error(error),
    };
    state.notify_changed();
    let title = notes::scan_notes(root).0.into_iter().find(|n| n.path == f.path).map(|n| n.title).unwrap_or(f.path);
    render(&Saved { base, title })
}

#[derive(Deserialize)]
pub struct AutomaticSave {
    path: String,
    base: String,
    title: Option<String>,
    text: Option<String>,
}

#[derive(Serialize)]
struct Revision {
    base: String,
}

pub async fn autosave(State(state): State<AppState>, Json(form): Json<AutomaticSave>) -> Response {
    match notes::autosave_page(state.store.root(), &form.path, form.title.as_deref(), form.text.as_deref(), &form.base) {
        Ok(base) => {
            if base != form.base {
                state.notify_changed();
            }
            Json(Revision { base }).into_response()
        }
        Err(error) => note_error(error),
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PreviewForm {
    text: String,
}

pub async fn preview(Form(form): Form<PreviewForm>) -> Response {
    Html(notes::render_markdown(&form.text)).into_response()
}

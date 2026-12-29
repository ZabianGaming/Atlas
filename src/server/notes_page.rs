use askama::Template;
use axum::body::Bytes;
use axum::extract::{Path as RoutePath, Query, RawQuery, State};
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
    depth: usize,
    parent_id: String,
    has_subpages: bool,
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
            depth: 0,
            parent_id: String::new(),
            has_subpages: false,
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
    fn new(path: &str, selected: &str) -> Self {
        Self {
            href: folder_href(path),
            path: path.into(),
            label: if path.is_empty() { "Overview".into() } else { notes::folder_label(path) },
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
    sections: Vec<FolderLink>,
    pages: Vec<NoteRow>,
    pages_url: String,
    folder: String,
    folder_name: String,
    folder_order: Neighbors,
    editor: Option<Editor>,
    inbox: bool,
    trash: bool,
    trash_entries: Vec<notes::TrashEntry>,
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
    trash: bool,
    new: bool,
    resume: bool,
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
    let snap = state.store.load_all();
    let note = if q.trash {
        None
    } else if !q.id.is_empty() {
        let note = snap.notes.iter().find(|note| note.id == q.id);
        if note.is_none() && !q.resume {
            return Err(NoteError::NotFound);
        }
        note
    } else if !q.path.is_empty() {
        snap.notes.iter().find(|note| note.path == q.path)
            .or_else(|| snap.notes.iter().find(|note| note.id == notes::text_hash(&q.path)))
    } else {
        None
    };
    let selected = note.map(|note| note.path.as_str()).unwrap_or(if q.trash { "" } else { &q.path });
    let inbox = !q.trash && (q.inbox || selected.eq_ignore_ascii_case(notes::INBOX));
    let folder = if q.trash || inbox || (selected.is_empty() && q.folder == notes::GENERAL_SECTIONS) {
        String::new()
    } else if !selected.is_empty() {
        notes::parent(selected).to_string()
    } else {
        q.folder
    };
    let (folder, current) = match notes::directory(root, &folder) {
        Err(NoteError::NotFound | NoteError::Invalid(_)) if q.resume && selected.is_empty() => {
            (String::new(), notes::directory(root, "")?)
        }
        result => (folder, result?),
    };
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
            base: notes::autosave_revision(selected, &text),
            blocks,
            unrendered,
            inbox,
            focus_title: q.new && !inbox,
        })
    };

    let mut folders = Vec::new();
    let mut errors: Vec<_> = snap.errors.iter().filter(|error| error.rel_path.starts_with("notes/")).cloned().collect();
    for parent in [notes::GENERAL_SECTIONS, ""] {
        if let Err(error) = folders_under(root, parent, &mut folders) {
            errors.push(LoadError { rel_path: format!("notes/{parent}"), message: format!("{error:?}") });
        }
    }
    // Older folders join the same tab row so their page paths remain stable.
    let sections = std::iter::once("").chain(folders.iter().map(String::as_str))
        .map(|path| FolderLink::new(path, &folder)).collect();
    let folder_order = if folder.is_empty() {
        Neighbors::default()
    } else {
        neighbors(&notes::directory(root, notes::parent(&folder))?.sections, &folder)
    };
    let pages = if !q.q.trim().is_empty() {
        notes::search(root, &snap.notes, &q.q).iter().map(|note| NoteRow::new(note, selected)).collect()
    } else {
        let section_pages: Vec<_> = current.pages.iter().filter_map(|path| snap.notes.iter().find(|note| note.path == *path)).collect();
        let mut outline = notes::page_outline(&section_pages).into_iter().peekable();
        std::iter::from_fn(|| {
            let (index, parent, depth) = outline.next()?;
            let mut row = NoteRow::new(section_pages[index], selected);
            row.depth = depth;
            row.parent_id = parent.unwrap_or_default();
            row.has_subpages = outline.peek().is_some_and(|(_, _, next_depth)| *next_depth > depth);
            Some(row)
        }).collect()
    };
    let context_url = note.map_or_else(|| folder_href(&folder), |note| page_href(&note.id));
    let pages_url = format!("{context_url}&q={}", enc(&q.q));
    let (capture_base, captures) = if inbox { notes::quick_notes(root) } else { Default::default() };
    let trash_entries = if q.trash { notes::trash_entries(root)? } else { Vec::new() };
    Ok(NotesPage {
        shell: state.shell("notes", &snap),
        query: q.q, folders, sections, pages, pages_url, folder, folder_name,
        folder_order, editor, inbox, trash: q.trash, trash_entries, captures, capture_base, errors,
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
    parent: Option<String>,
    name: String,
}

pub async fn create_section(State(state): State<AppState>, Form(form): Form<CreateSection>) -> Response {
    if form.parent.as_deref().is_some_and(|parent| parent != notes::GENERAL_SECTIONS) {
        return note_error(NoteError::Invalid("Sections are created directly in Notes.".into()));
    }
    let result = notes::create_section(state.store.root(), form.name.trim()).map(|path| folder_href(&path));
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
    parent: Option<String>,
    name: String,
}

pub async fn organize_section(State(state): State<AppState>, Form(form): Form<OrganizeSection>) -> Response {
    if form.parent.as_deref().is_some_and(|parent| parent != notes::parent(&form.path)) {
        return note_error(NoteError::Invalid("Sections can be renamed in place.".into()));
    }
    let result = notes::rename_section(state.store.root(), &form.path, form.name.trim()).map(|path| folder_href(&path));
    redirect(&state, result)
}

#[derive(Deserialize)]
pub struct PageParent {
    path: String,
    id: String,
    parent_id: String,
}

pub async fn set_parent(State(state): State<AppState>, Form(form): Form<PageParent>) -> Response {
    let parent = (!form.parent_id.is_empty()).then_some(form.parent_id.as_str());
    let result = notes::set_page_parent(state.store.root(), &form.path, &form.id, parent).map(|()| page_href(&form.id));
    redirect(&state, result)
}

#[derive(Deserialize)]
pub struct TrashForm {
    path: String,
    id: Option<String>,
    section: bool,
}

pub async fn move_to_trash(State(state): State<AppState>, Form(form): Form<TrashForm>) -> Response {
    let result = notes::trash_note(state.store.root(), &form.path, form.id.as_deref(), form.section)
        .map(|()| folder_href(if form.section { "" } else { notes::parent(&form.path) }));
    redirect(&state, result)
}

#[derive(Deserialize)]
pub struct TrashAction {
    id: String,
}

pub async fn restore(State(state): State<AppState>, Form(form): Form<TrashAction>) -> Response {
    let result = notes::restore_note(state.store.root(), &form.id).map(|()| "/notes?trash=true".into());
    redirect(&state, result)
}

#[derive(Deserialize)]
pub struct PurgeAction {
    id: String,
    #[serde(default)]
    confirmed: bool,
}

pub async fn purge(State(state): State<AppState>, Form(form): Form<PurgeAction>) -> Response {
    if !form.confirmed {
        return note_error(NoteError::Invalid("Confirm permanent deletion first.".into()));
    }
    let result = notes::purge_note(state.store.root(), &form.id).map(|()| "/notes?trash=true".into());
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

#[derive(Deserialize)]
pub struct AttachmentUpload {
    path: String,
    id: String,
    name: String,
}

#[derive(Serialize)]
struct UploadedAttachment {
    url: String,
    image: bool,
}

pub async fn attach(State(state): State<AppState>, Query(upload): Query<AttachmentUpload>, bytes: Bytes) -> Response {
    if !notes::valid_attachment_name(&upload.name) {
        return note_error(NoteError::Invalid("Choose a file with a valid name.".into()));
    }
    let image = notes::attachment_image_type(&bytes).is_some();
    let result = tokio::task::spawn_blocking(move || {
        notes::save_attachment(state.store.root(), &upload.path, &upload.id, &bytes)
            .map(|id| UploadedAttachment { url: format!("/notes/attachments/{id}/{}", enc(&upload.name)), image })
    }).await;
    match result {
        Ok(Ok(file)) => (StatusCode::CREATED, Json(file)).into_response(),
        Ok(Err(error)) => note_error(error),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Could not store the attachment.").into_response(),
    }
}

pub async fn attachment(State(state): State<AppState>, RoutePath((id, name)): RoutePath<(String, String)>, RawQuery(query): RawQuery) -> Response {
    if !notes::valid_attachment_name(&name) {
        return note_error(NoteError::NotFound);
    }
    // A file shown as an icon is an image in the note, so it can be placed like a photo.
    if query.as_deref() == Some("icon") {
        return ([
            ("content-type", "image/svg+xml"),
            ("x-content-type-options", "nosniff"),
            ("content-security-policy", "default-src 'none'; sandbox"),
            ("cross-origin-resource-policy", "same-origin"),
        ], notes::file_icon(&name)).into_response();
    }
    let bytes = match tokio::task::spawn_blocking(move || notes::load_attachment(state.store.root(), &id)).await {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(error)) => return note_error(error),
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, "Could not open the attachment.").into_response(),
    };
    let mime = notes::attachment_image_type(&bytes);
    let disposition = if mime.is_some() { "inline" } else { "attachment" };
    ([
        ("content-type", mime.unwrap_or("application/octet-stream").to_string()),
        ("content-disposition", format!("{disposition}; filename*=UTF-8''{}", enc(&name))),
        ("x-content-type-options", "nosniff".into()),
        ("content-security-policy", "default-src 'none'; sandbox".into()),
        ("cross-origin-resource-policy", "same-origin".into()),
    ], bytes).into_response()
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct PreviewForm {
    text: String,
}

pub async fn preview(Form(form): Form<PreviewForm>) -> Response {
    Html(notes::render_markdown(&form.text)).into_response()
}

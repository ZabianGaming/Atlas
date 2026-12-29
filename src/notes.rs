//! Notes: Markdown pages under `data/notes/`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, Local, NaiveDate};
use serde::Deserialize;

use crate::frontmatter;
use crate::model::LoadError;
use crate::store::write_atomic;

const MAX_FOLDERS: usize = 5;
pub const INBOX: &str = "Inbox.md";
const UNTITLED: &str = "Untitled";
/// Storage for new sections. Loose pages continue to live at the notes root.
pub const GENERAL_SECTIONS: &str = ".general";
static EDITS: Mutex<()> = Mutex::new(());

mod attachments;
mod file_icon;
mod formatting;
pub(crate) mod phone_sync;
mod trash;
mod workspace;
pub(crate) use file_icon::file_icon;
pub(crate) use attachments::{attachment_image_type, load_attachment, save_attachment, valid_attachment_name, MAX_ATTACHMENT_SIZE};
pub use trash::*;
pub use workspace::*;

#[derive(Debug, Clone, PartialEq)]
pub struct NoteRef {
    pub id: String,
    pub parent_id: Option<String>,
    /// Relative to `data/notes/`, `/`-separated, e.g. `Projects/AI ideas.md`.
    pub path: String,
    pub title: String,
    /// Folder part of `path` ("" for top level).
    pub folder: String,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub modified: Option<DateTime<Local>>,
    pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteError {
    NotFound,
    /// The file changed on disk since the editor loaded it.
    Conflict,
    Invalid(String),
    Io(String),
}

impl From<std::io::Error> for NoteError {
    fn from(e: std::io::Error) -> Self {
        NoteError::Io(e.to_string())
    }
}

#[derive(Debug, Default, Deserialize)]
struct RawNote {
    atlas_id: Option<String>,
    atlas_parent: Option<String>,
    title: Option<String>,
    tags: Option<Vec<String>>,
    pinned: Option<bool>,
}

fn valid_segment(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('.')
        && !s.ends_with('.')
        && s.trim() == s
        && s.chars().all(|c| c.is_alphanumeric() || " _.()&,'-".contains(c))
}

/// A safe note path: `.md`, `/`-separated, at most 5 folders, no traversal.
pub fn valid_note_path(p: &str) -> bool {
    let (folder, name) = p.rsplit_once('/').unwrap_or(("", p));
    !p.starts_with('/') && p.ends_with(".md") && valid_segment(name) && valid_folder(folder) && folder != GENERAL_SECTIONS
}

fn valid_folder(folder: &str) -> bool {
    folder.is_empty() || (folder.split('/').count() <= MAX_FOLDERS && folder.split('/').enumerate()
        .all(|(i, segment)| valid_segment(segment) || (i == 0 && segment == GENERAL_SECTIONS)))
}

fn notes_dir(root: &Path) -> PathBuf {
    root.join("notes")
}

fn abs(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(notes_dir(root), |p, s| p.join(s))
}

// Resolve existing components against the data root before following them.
// A junction in the notes directory should never redirect an Atlas write.
fn checked_path(root: &Path, rel: &str) -> Result<PathBuf, NoteError> {
    let path = abs(root, rel);
    let canonical_root = root.canonicalize()?;
    for candidate in path.ancestors().take_while(|candidate| *candidate != root) {
        match candidate.canonicalize() {
            Ok(actual) => {
                let expected = canonical_root.join(candidate.strip_prefix(root).map_err(|_| NoteError::NotFound)?);
                if actual != expected {
                    return Err(NoteError::Invalid("Linked notes and folders cannot be opened.".into()));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(path)
}

/// FNV-1a hash of the text, used to detect edits made behind the editor's back.
pub fn text_hash(text: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.replace("\r\n", "\n").bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn strip_inline(s: &str) -> String {
    let t = s.trim().trim_start_matches(['#', '-', '*', '>', ' ']).trim();
    let t = t.strip_prefix("[ ] ").or_else(|| t.strip_prefix("[x] ")).unwrap_or(t);
    t.replace("**", "").replace("__", "").replace('`', "")
}

fn parse_note(rel: &str, text: &str, modified: Option<DateTime<Local>>) -> Result<NoteRef, String> {
    let (yaml, body) = frontmatter::split(text);
    let raw: RawNote = match yaml {
        Some(y) if !y.trim().is_empty() => serde_yaml_ng::from_str(y).map_err(|e| format!("front matter: {e}"))?,
        _ => RawNote::default(),
    };
    let heading = body.lines().find_map(|l| l.trim().strip_prefix("# ").map(|h| h.trim().to_string()));
    let stem = rel.rsplit('/').next().unwrap_or(rel).trim_end_matches(".md").to_string();
    let title = match raw.title {
        Some(title) if title.trim().is_empty() => UNTITLED.into(),
        Some(title) => title,
        None => heading.unwrap_or(stem),
    };
    let mut snippet_parts = Vec::new();
    for line in body.lines() {
        let l = line.trim();
        // Headings, table rows, rules and code fences make noisy previews.
        if l.is_empty() || l.starts_with('#') || l.starts_with('|') || l.starts_with("---") || l.starts_with("```") {
            continue;
        }
        snippet_parts.push(strip_inline(l));
        if snippet_parts.len() == 3 {
            break;
        }
    }
    let mut snippet = snippet_parts.join(" · ");
    if snippet.chars().count() > 140 {
        snippet = snippet.chars().take(139).collect::<String>() + "…";
    }
    let folder = rel.rsplit_once('/').map(|(f, _)| f.to_string()).unwrap_or_default();
    Ok(NoteRef {
        id: raw.atlas_id.unwrap_or_else(|| text_hash(rel)),
        parent_id: raw.atlas_parent,
        path: rel.to_string(),
        title,
        folder,
        tags: raw.tags.unwrap_or_default(),
        pinned: raw.pinned.unwrap_or(false),
        modified,
        snippet,
    })
}

/// All notes (sorted by path) plus problems for files that can't be shown.
pub fn scan_notes(root: &Path) -> (Vec<NoteRef>, Vec<LoadError>) {
    let mut notes = Vec::new();
    let mut problems = Vec::new();
    match checked_path(root, "") {
        Ok(dir) => walk(&dir, "", &mut notes, &mut problems),
        Err(error) => problems.push(LoadError { rel_path: "notes/".into(), message: format!("{error:?}") }),
    }
    notes.sort_by_key(|n| n.path.to_lowercase());
    problems.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    (notes, problems)
}

fn walk(dir: &Path, prefix: &str, notes: &mut Vec<NoteRef>, problems: &mut Vec<LoadError>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.filter_map(|e| e.ok()) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if (name.starts_with('.') && !(prefix.is_empty() && name == GENERAL_SECTIONS)) || name.ends_with(".tmp") {
            continue;
        }
        let rel = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
        let problem = |msg: &str| LoadError { rel_path: format!("notes/{rel}"), message: msg.to_string() };
        let path = entry.path();
        if redirected(&entry) {
            problems.push(problem("linked notes and folders are skipped"));
            continue;
        }
        if path.is_dir() {
            if !valid_folder(&rel) {
                problems.push(problem("folder not read: too deep or unsupported characters in its name"));
            } else {
                walk(&path, &rel, notes, problems);
            }
            continue;
        }
        if !name.to_lowercase().ends_with(".md") {
            problems.push(problem("not loaded: only .md files are read"));
            continue;
        }
        if !valid_note_path(&rel) {
            problems.push(problem("not loaded: unsupported characters in the file name"));
            continue;
        }
        let modified = entry.metadata().and_then(|m| m.modified()).ok().map(DateTime::<Local>::from);
        match fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| parse_note(&rel, &t, modified)) {
            Ok(n) => notes.push(n),
            Err(msg) => problems.push(problem(&msg)),
        }
    }
}

fn redirected(entry: &fs::DirEntry) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        entry.metadata().is_ok_and(|metadata| metadata.file_attributes() & 0x400 != 0)
    }
    #[cfg(not(windows))]
    {
        entry.file_type().is_ok_and(|kind| kind.is_symlink())
    }
}

pub fn read_note(root: &Path, rel: &str) -> Result<String, NoteError> {
    if !valid_note_path(rel) {
        return Err(NoteError::NotFound);
    }
    fs::read_to_string(checked_path(root, rel)?).map_err(|_| NoteError::NotFound)
}

pub fn page_id(root: &Path, rel: &str) -> Result<String, NoteError> {
    let text = read_note(root, rel)?;
    parse_note(rel, &text, None).map(|note| note.id).map_err(NoteError::Invalid)
}

pub fn editor_title(text: &str, fallback: &str) -> String {
    let (yaml, _) = frontmatter::split(text);
    yaml.and_then(|yaml| serde_yaml_ng::from_str::<RawNote>(yaml).ok())
        .and_then(|note| note.title)
        .unwrap_or_else(|| fallback.into())
}

/// Protect the editable content and note identity while allowing outline and
/// other metadata changes to be preserved by autosave.
pub fn autosave_revision(rel: &str, text: &str) -> String {
    let (yaml, body) = frontmatter::split(text);
    let raw = yaml.filter(|yaml| !yaml.trim().is_empty()).map(serde_yaml_ng::from_str::<RawNote>).transpose();
    let Ok(raw) = raw else { return format!("edit-invalid-{}", text_hash(text)) };
    let raw = raw.unwrap_or_default();
    let id = raw.atlas_id.unwrap_or_else(|| text_hash(rel));
    format!("edit-{}", text_hash(&format!("{id:?}\n{:?}\n{body}", raw.title)))
}

pub fn autosave_page(root: &Path, rel: &str, title: Option<&str>, body: Option<&str>, base: &str) -> Result<String, NoteError> {
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    let current = read_note(root, rel)?;
    let revision = |text: &str| if base.starts_with("edit-") { autosave_revision(rel, text) } else { text_hash(text) };
    if revision(&current) != base {
        return Err(NoteError::Conflict);
    }
    let mut updated = match body {
        Some(body) => replace_note_body(&current, body),
        None => current.clone(),
    };
    if let Some(title) = title.filter(|_| !rel.eq_ignore_ascii_case(INBOX)) {
        if title.contains(['\r', '\n']) {
            return Err(NoteError::Invalid("Enter a page title on one line.".into()));
        }
        updated = frontmatter::set_field(&updated, "title", &frontmatter::yaml_str(title.trim()));
        parse_note(rel, &updated, None).map_err(NoteError::Invalid)?;
    }
    if updated != current {
        write_atomic(&checked_path(root, rel)?, &updated)?;
    }
    Ok(revision(&updated))
}

fn replace_note_body(current: &str, body: &str) -> String {
    let nl = if current.contains("\r\n") { "\r\n" } else { "\n" };
    let mut body = body.replace("\r\n", "\n").replace('\n', nl);
    let (yaml, previous) = frontmatter::split(current);
    if yaml.is_some() && previous.is_empty() && !current.ends_with('\n') && !body.is_empty() {
        body.insert_str(0, nl);
    }
    frontmatter::set_body(current, &body)
}

/// Save `text`, but only if the file still hashes to `base_hash`.
pub fn save_note(root: &Path, rel: &str, text: &str, base_hash: &str) -> Result<String, NoteError> {
    save(root, rel, text, base_hash, false)
}

pub fn save_note_body(root: &Path, rel: &str, text: &str, base_hash: &str) -> Result<String, NoteError> {
    save(root, rel, text, base_hash, true)
}

fn save(root: &Path, rel: &str, text: &str, base_hash: &str, body_only: bool) -> Result<String, NoteError> {
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    let current = read_note(root, rel)?;
    if text_hash(&current) != base_hash {
        return Err(NoteError::Conflict);
    }
    if body_only {
        let updated = replace_note_body(&current, text);
        write_atomic(&checked_path(root, rel)?, &updated)?;
        return Ok(text_hash(&updated));
    }
    // Browsers submit CRLF; keep the file's own line endings.
    let text = if current.contains("\r\n") { text.replace("\r\n", "\n").replace('\n', "\r\n") } else { text.replace("\r\n", "\n") };
    let id = parse_note(rel, &current, None).ok().map(|note| note.id);
    let text = match id {
        Some(id) if parse_note(rel, &text, None).is_ok_and(|note| note.id != id) => {
            frontmatter::set_field(&text, "atlas_id", &frontmatter::yaml_str(&id))
        }
        _ => text,
    };
    write_atomic(&checked_path(root, rel)?, &text)?;
    Ok(text_hash(&text))
}

fn clean_title(title: &str) -> String {
    let mapped: String = title.chars().map(|c| if c.is_alphanumeric() || " _()&,'-".contains(c) { c } else { ' ' }).collect();
    mapped.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Create `folder/<title>.md` with a heading. Returns its path.
pub fn create_note(root: &Path, folder: &str, title: &str) -> Result<String, NoteError> {
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    create_page(root, folder, title, "", None)
}

pub fn create_blank_page(root: &Path, folder: &str) -> Result<String, NoteError> {
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    fs::create_dir_all(notes_dir(root))?;
    if !workspace::folder_path(root, folder)?.is_dir() {
        return Err(NoteError::NotFound);
    }
    let rel = vacant_page_path(root, folder, UNTITLED)?;
    let id = new_page_id(&rel);
    write_atomic(&checked_path(root, &rel)?, &format!("---\natlas_id: \"{id}\"\ntitle: \"\"\n---\n"))?;
    Ok(id)
}

fn new_page_id(rel: &str) -> String {
    text_hash(&format!("{rel}:{}", chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()))
}

fn create_page(root: &Path, folder: &str, title: &str, body: &str, captured_on: Option<NaiveDate>) -> Result<String, NoteError> {
    let name = clean_title(title);
    if name.is_empty() {
        return Err(NoteError::Invalid("note title is required".into()));
    }
    let folder = folder.trim().trim_matches('/');
    if !valid_folder(folder) {
        return Err(NoteError::Invalid("folder name has unsupported characters".into()));
    }
    if !folder.is_empty() && !checked_path(root, folder)?.is_dir() {
        return Err(NoteError::Invalid("Choose an existing section.".into()));
    }
    let rel = vacant_page_path(root, folder, &name)?;
    let path = checked_path(root, &rel)?;
    fs::create_dir_all(path.parent().unwrap_or(&notes_dir(root)))?;
    let id = new_page_id(&rel);
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let date = captured_on.map(|date| format!("captured_on: {date}\n")).unwrap_or_default();
    write_atomic(&path, &format!("---\natlas_id: \"{id}\"\n{date}---\n# {title}\n\n{body}"))?;
    Ok(rel)
}

fn vacant_page_path(root: &Path, folder: &str, name: &str) -> Result<String, NoteError> {
    let join = |n: &str| if folder.is_empty() { format!("{n}.md") } else { format!("{folder}/{n}.md") };
    let mut rel = join(name);
    let mut n = 2;
    while rel.eq_ignore_ascii_case(INBOX) || abs(root, &rel).exists() {
        rel = join(&format!("{name} {n}"));
        n += 1;
    }
    if !valid_note_path(&rel) {
        return Err(NoteError::Invalid("folder name has unsupported characters".into()));
    }
    Ok(rel)
}

/// Append a dated line to `notes/Inbox.md` (created on first use).
pub fn append_inbox(root: &Path, text: &str, today: NaiveDate) -> Result<String, NoteError> {
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    let rel = INBOX;
    let path = checked_path(root, rel)?;
    fs::create_dir_all(notes_dir(root))?;
    let mut current = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "# Inbox\n\n".to_string(),
        Err(e) => return Err(NoteError::Invalid(format!("notes/Inbox.md can't be read ({e}); fix or re-save it as UTF-8 first"))),
    };
    if !current.ends_with('\n') {
        current.push('\n');
    }
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    current.push_str(&format!("- {today} — {flat}\n"));
    write_atomic(&path, &current)?;
    Ok(rel.to_string())
}

/// Notes whose title or text contains `query` (case-insensitive).
pub fn search(root: &Path, notes: &[NoteRef], query: &str) -> Vec<NoteRef> {
    let q = query.trim().to_lowercase();
    notes
        .iter()
        .filter(|n| {
            q.is_empty()
                || n.title.to_lowercase().contains(&q)
                || read_note(root, &n.path).is_ok_and(|t| t.to_lowercase().contains(&q))
        })
        .cloned()
        .collect()
}

/// Markdown → HTML, with only Atlas's supported inline formatting rendered.
pub fn render_markdown(text: &str) -> String {
    let (_, body) = frontmatter::split(text);
    formatting::render(markdown_parser(body).collect())
}

fn markdown_parser(body: &str) -> pulldown_cmark::Parser<'_> {
    use pulldown_cmark::{Options, Parser};
    let opts = Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH;
    Parser::new_ext(body, opts)
}

fn safe_markdown_event(event: pulldown_cmark::Event<'_>) -> pulldown_cmark::Event<'_> {
    use pulldown_cmark::{CowStr, Event, Tag};
    let safe = |url: CowStr<'_>| -> CowStr<'static> {
        let lower = url.trim().to_ascii_lowercase();
        if lower.starts_with("javascript:") || lower.starts_with("vbscript:") || lower.starts_with("data:") {
            CowStr::Borrowed("#")
        } else {
            CowStr::Boxed(url.to_string().into_boxed_str())
        }
    };
    match event {
        Event::Html(s) | Event::InlineHtml(s) => Event::Text(s),
        Event::Start(Tag::Link { link_type, dest_url, title, id }) => {
            Event::Start(Tag::Link { link_type, dest_url: safe(dest_url), title, id })
        }
        Event::Start(Tag::Image { link_type, dest_url, title, id }) => {
            Event::Start(Tag::Image { link_type, dest_url: safe(dest_url), title, id })
        }
        other => other,
    }
}

pub struct EditorBlock {
    pub prefix: String,
    pub source: String,
    pub html: String,
    end: usize,
}

/// Track the original Markdown for each editable block. Reference definitions
/// and other non-rendered text remain available when the browser saves edits.
pub fn editor_blocks(body: &str) -> (Vec<EditorBlock>, String) {
    use pulldown_cmark::Event;
    let mut blocks = Vec::new();
    let mut events = Vec::new();
    let (mut depth, mut start, mut end) = (0, 0, 0);
    for (event, range) in markdown_parser(body).into_offset_iter() {
        if events.is_empty() {
            start = range.start.max(end);
        }
        if depth == 0 && range.start >= end && !events.is_empty() {
            push_editor_block(body, &mut blocks, &mut events, start, end);
            start = range.start;
        }
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth -= 1,
            _ => (),
        }
        end = end.max(range.end);
        events.push(event);
    }
    if !events.is_empty() {
        push_editor_block(body, &mut blocks, &mut events, start, end);
    }
    fn push_editor_block<'a>(
        body: &'a str,
        blocks: &mut Vec<EditorBlock>,
        events: &mut Vec<Event<'a>>,
        start: usize,
        end: usize,
    ) {
        let last_end = blocks.last().map_or(0, |block| block.end);
        let rendered = formatting::render(std::mem::take(events));
        blocks.push(EditorBlock {
            prefix: body[last_end..start].into(), source: body[start..end].into(), html: rendered, end,
        });
    }
    (blocks, body[end..].into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn editor_preserves_allowlisted_photo_placement() {
        let body = "Text <span class=\"note-photo-margin\">![Photo](/photo.png)</span> more text\n\n<span class=\"note-photo-wrap\">![Photo](/photo.png)</span> wrapped\n";
        let (blocks, tail) = editor_blocks(body);
        assert!(blocks[0].html.contains("<span class=\"note-photo-margin\"><img src=\"/photo.png\" alt=\"Photo\" /></span>"));
        assert!(blocks[1].html.contains("<span class=\"note-photo-wrap\"><img src=\"/photo.png\" alt=\"Photo\" /></span>"));
        assert!(tail.trim().is_empty());
        let invalid = render_markdown("<span class=\"note-photo-wrap\" id=\"unexpected\">![Photo](/photo.png)</span>");
        assert!(!invalid.contains("<span class="));
        let sized = render_markdown("<span class=\"note-photo-inline\" style=\"--note-photo-width:412px\">![Photo](/photo.png)</span>");
        assert!(sized.contains("<span class=\"note-photo-inline\" style=\"--note-photo-width:412px\"><img"));
        let free = "<span class=\"note-photo-free\" style=\"--note-photo-width:412px;--note-photo-x:265px;--note-photo-y:-9px\">";
        let body = format!("Anchor {free}![Photo](/photo.png)</span> text");
        let (blocks, _) = editor_blocks(&body);
        assert!(blocks[0].html.contains(free));
        let invalid = render_markdown(&body.replace("--note-photo-x:265px", "--note-photo-x:100001px"));
        assert!(!invalid.contains("<span class="));
        let wrapped = free.replace("note-photo-free", "note-photo-free-wrap note-photo-wrap-left")
            .replace("-9px", "9px;--note-photo-ratio:440");
        let body = format!("{wrapped}![Photo](/photo.png)</span> text");
        let (blocks, _) = editor_blocks(&body);
        assert!(blocks[0].html.contains(&wrapped));
        let measured = body.replace(";--note-photo-ratio:440", "");
        let (blocks, _) = editor_blocks(&measured);
        assert!(blocks[0].html.contains("note-photo-free-wrap note-photo-wrap-left"));
        let invalid = render_markdown(&body.replace("ratio:440", "ratio:440;position:fixed"));
        assert!(!invalid.contains("<span class="));
        for width in ["1300px", "50%", "100px;position:fixed"] {
            let html = render_markdown(&format!("<span class=\"note-photo-margin\" style=\"--note-photo-width:{width}\">![Photo](/photo.png)</span>"));
            assert!(!html.contains("<span class="));
        }
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn put(root: &Path, rel: &str, text: &str) {
        let p = root.join("notes").join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    #[test]
    fn path_validation() {
        for ok in ["a.md", "Finance/Taxes 2026.md", "Work/Projects/AI (ideas).md", "Q&A, misc.md", "Dad's list.md"] {
            assert!(valid_note_path(ok), "{ok}");
        }
        for bad in ["", "a.txt", "../a.md", "a/../b.md", "/abs.md", "C:/x.md", "a\\b.md", ".git/x.md", "x/.hidden.md",
                    "a/b/c/d/e/f/g.md", "a//b.md", "x<y.md", "foo./x.md", "x.md:stream"] {
            assert!(!valid_note_path(bad), "{bad}");
        }
    }

    #[test]
    fn scan_titles_folders_snippets_and_problems() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "General.md", "# Household to-dos\r\nBuy filters\r\nCall plumber\r\n");
        put(t.path(), "Projects/AI ideas.md", "\u{feff}---\ntitle: AI Ideas\ntags: [ai, home]\npinned: true\n---\nDashboard v2 with **charts**.\n");
        put(t.path(), "Projects/plain.md", "no heading here");
        put(t.path(), "Projects/image.png", "x");
        put(t.path(), "Projects/bad.md", "---\ntitle: [oops\n---\n");
        let (notes, problems) = scan_notes(t.path());
        let got: Vec<_> = notes.iter().map(|n| (n.path.as_str(), n.title.as_str(), n.folder.as_str(), n.pinned)).collect();
        assert_eq!(got, [
            ("General.md", "Household to-dos", "", false),
            ("Projects/AI ideas.md", "AI Ideas", "Projects", true),
            ("Projects/plain.md", "plain", "Projects", false),
        ]);
        assert_eq!(notes[0].snippet, "Buy filters · Call plumber");
        assert_eq!(notes[1].tags, ["ai", "home"]);
        assert_eq!(notes[1].snippet, "Dashboard v2 with charts.");
        let probs: Vec<_> = problems.iter().map(|p| p.rel_path.as_str()).collect();
        assert_eq!(probs, ["notes/Projects/bad.md", "notes/Projects/image.png"]);
    }

    #[test]
    fn snippet_skips_tables_rules_and_fences() {
        let n = parse_note("x.md", "# T\n| a | b |\n|---|---|\n---\n```\ncode\n```\n- [x] Monitoring\n", None).unwrap();
        assert_eq!(n.snippet, "code · Monitoring");
    }

    #[test]
    fn save_refuses_when_file_changed_on_disk() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "a.md", "v1");
        let base = text_hash("v1");
        save_note(t.path(), "a.md", "v2", &base).unwrap();
        assert_eq!(fs::read_to_string(t.path().join("notes/a.md")).unwrap(), "v2");
        // Someone else edits the file; the editor still holds the v1 base.
        fs::write(t.path().join("notes/a.md"), "v3 from an LLM").unwrap();
        assert_eq!(save_note(t.path(), "a.md", "v4", &base), Err(NoteError::Conflict));
        assert_eq!(fs::read_to_string(t.path().join("notes/a.md")).unwrap(), "v3 from an LLM");
        assert_eq!(save_note(t.path(), "../x.md", "x", &base), Err(NoteError::NotFound));
        assert_eq!(save_note(t.path(), "missing.md", "x", &base), Err(NoteError::NotFound));
    }

    #[test]
    fn create_note_slugs_and_dedupes() {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir_all(t.path().join("notes/Projects")).unwrap();
        assert_eq!(create_note(t.path(), "Projects", "Server improvements").unwrap(), "Projects/Server improvements.md");
        assert_eq!(create_note(t.path(), "Projects", "Server improvements").unwrap(), "Projects/Server improvements 2.md");
        assert_eq!(create_note(t.path(), "", "a/b:c?").unwrap(), "a b c.md");
        let page = fs::read_to_string(t.path().join("notes/Projects/Server improvements.md")).unwrap();
        assert_eq!(frontmatter::split(&page).1, "# Server improvements\n\n");
        assert!(create_note(t.path(), "../up", "x").is_err());
        assert!(create_note(t.path(), "", "  ").is_err());
    }

    #[test]
    fn inbox_never_overwrites_an_unreadable_file() {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir_all(t.path().join("notes")).unwrap();
        fs::write(t.path().join("notes/Inbox.md"), b"caf\xe9").unwrap();
        assert!(append_inbox(t.path(), "x", d(2026, 1, 1)).is_err());
        assert_eq!(fs::read(t.path().join("notes/Inbox.md")).unwrap(), b"caf\xe9");
    }

    #[test]
    fn inbox_appends_dated_lines() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(append_inbox(t.path(), "idea one", d(2026, 11, 25)).unwrap(), "Inbox.md");
        append_inbox(t.path(), "idea\ntwo", d(2026, 11, 26)).unwrap();
        assert_eq!(
            fs::read_to_string(t.path().join("notes/Inbox.md")).unwrap(),
            "# Inbox\n\n- 2026-11-25 — idea one\n- 2026-11-26 — idea two\n"
        );
    }

    #[test]
    fn markdown_never_passes_raw_html() {
        let html = render_markdown("# Hi\n\n<script>alert(1)</script>\n\nText <img src=x onerror=alert(1)> **bold**\n\n- [x] done\n");
        assert!(!html.contains("<script") && !html.contains("<img"), "{html}");
        assert!(html.contains("&lt;script&gt;") && html.contains("<strong>bold</strong>") && html.contains("<h1>Hi</h1>"));
        assert!(html.contains("checkbox"));
    }

    #[test]
    fn markdown_neutralizes_script_urls() {
        let html = render_markdown("[x](javascript:alert(1)) [y](JavaScript:alert(2)) ![i](data:text/html,hi) [ok](https://example.com)");
        assert!(!html.to_lowercase().contains("javascript:") && !html.contains("data:text"), "{html}");
        assert!(html.contains("href=\"https://example.com\""));
    }

    #[test]
    fn rich_inline_formatting_renders_only_paired_allowlisted_tags() {
        let markdown = "<span style=\"font-size:24pt;color:#3dbbf1\">**Large**</span> <u>Line</u> H<sub>2</sub>O x<sup>2</sup>\n\n<span style=\"display:block;text-align:center\">Centered</span>\n\n<span style=\"position:fixed\">No</span> <u onclick=\"alert(1)\">Blocked</u> <u>Unclosed\n\nNext";
        let html = render_markdown(markdown);
        assert!(html.contains("<span style=\"font-size:24pt;color:#3dbbf1\"><strong>Large</strong></span>"));
        assert!(html.contains("<u>Line</u> H<sub>2</sub>O x<sup>2</sup>"));
        assert!(html.contains("<span style=\"display:block;text-align:center\">Centered</span>"));
        assert!(html.contains("&lt;span style=") && html.contains("&lt;u&gt;Unclosed"));
        assert!(!html.contains("<u onclick="));
        let (blocks, _) = editor_blocks(markdown);
        assert!(blocks[0].html.contains("font-size:24pt"));
    }

    #[test]
    fn editor_blocks_keep_markdown_and_reference_definitions() {
        let body = "# Title\n\n[docs][atlas]\n\n[atlas]: https://example.com\n\n- [x] Done\n";
        let (blocks, tail) = editor_blocks(body);
        assert_eq!(blocks.len(), 3);
        assert!(blocks[1].html.contains("href=\"https://example.com\""));
        assert!(blocks[2].html.contains("checkbox"));
        let recovered: String = blocks.iter().flat_map(|block| [&block.prefix, &block.source]).map(String::as_str).collect();
        assert_eq!(recovered + &tail, body);
    }

    #[test]
    fn search_matches_title_and_body() {
        let t = tempfile::tempdir().unwrap();
        put(t.path(), "a.md", "# Doctor questions\nVaccine schedule?\n");
        put(t.path(), "b.md", "# Server\nUpgrade storage\n");
        let (notes, _) = scan_notes(t.path());
        let hits: Vec<_> = search(t.path(), &notes, "VACCINE").into_iter().map(|n| n.path).collect();
        assert_eq!(hits, ["a.md"]);
        assert_eq!(search(t.path(), &notes, "server").len(), 1);
        assert_eq!(search(t.path(), &notes, "  ").len(), 2);
    }
}

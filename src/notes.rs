//! Notes: Markdown files under `data/notes/`, folders are notebooks.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, NaiveDate};
use serde::Deserialize;

use crate::frontmatter;
use crate::model::LoadError;
use crate::store::write_atomic;

const MAX_FOLDERS: usize = 5;

#[derive(Debug, Clone, PartialEq)]
pub struct NoteRef {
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
    let segs: Vec<&str> = p.split('/').collect();
    p.ends_with(".md") && segs.len() <= MAX_FOLDERS + 1 && segs.iter().all(|s| valid_segment(s) && *s != "..")
}

fn notes_dir(root: &Path) -> PathBuf {
    root.join("notes")
}

fn abs(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(notes_dir(root), |p, s| p.join(s))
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
    let title = raw
        .title
        .filter(|t| !t.trim().is_empty())
        .or_else(|| heading.clone())
        .unwrap_or(stem);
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
    walk(&notes_dir(root), "", 0, &mut notes, &mut problems);
    notes.sort_by_key(|n| n.path.to_lowercase());
    problems.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    (notes, problems)
}

fn walk(dir: &Path, prefix: &str, depth: usize, notes: &mut Vec<NoteRef>, problems: &mut Vec<LoadError>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.filter_map(|e| e.ok()) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.ends_with(".tmp") {
            continue;
        }
        let rel = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
        let problem = |msg: &str| LoadError { rel_path: format!("notes/{rel}"), message: msg.to_string() };
        let path = entry.path();
        if path.is_dir() {
            if depth >= MAX_FOLDERS || !valid_segment(&name) {
                problems.push(problem("folder not read: too deep or unsupported characters in its name"));
            } else {
                walk(&path, &rel, depth + 1, notes, problems);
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

pub fn read_note(root: &Path, rel: &str) -> Result<String, NoteError> {
    if !valid_note_path(rel) {
        return Err(NoteError::NotFound);
    }
    fs::read_to_string(abs(root, rel)).map_err(|_| NoteError::NotFound)
}

/// Save `text`, but only if the file still hashes to `base_hash`.
pub fn save_note(root: &Path, rel: &str, text: &str, base_hash: &str) -> Result<(), NoteError> {
    let current = read_note(root, rel)?;
    if text_hash(&current) != base_hash {
        return Err(NoteError::Conflict);
    }
    // Browsers submit CRLF; keep the file's own line endings.
    let text = if current.contains("\r\n") { text.replace("\r\n", "\n").replace('\n', "\r\n") } else { text.replace("\r\n", "\n") };
    write_atomic(&abs(root, rel), &text)?;
    Ok(())
}

fn clean_title(title: &str) -> String {
    let mapped: String = title.chars().map(|c| if c.is_alphanumeric() || " _()&,'-".contains(c) { c } else { ' ' }).collect();
    mapped.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Create `folder/<title>.md` with a heading. Returns its path.
pub fn create_note(root: &Path, folder: &str, title: &str) -> Result<String, NoteError> {
    let name = clean_title(title);
    if name.is_empty() {
        return Err(NoteError::Invalid("note title is required".into()));
    }
    let folder = folder.trim().trim_matches('/');
    let join = |n: &str| if folder.is_empty() { format!("{n}.md") } else { format!("{folder}/{n}.md") };
    let mut rel = join(&name);
    let mut n = 2;
    while abs(root, &rel).exists() {
        rel = join(&format!("{name} {n}"));
        n += 1;
    }
    if !valid_note_path(&rel) {
        return Err(NoteError::Invalid("folder name has unsupported characters".into()));
    }
    let path = abs(root, &rel);
    fs::create_dir_all(path.parent().unwrap_or(&notes_dir(root)))?;
    write_atomic(&path, &format!("# {}\n\n", title.trim()))?;
    Ok(rel)
}

/// Append a dated line to `notes/Inbox.md` (created on first use).
pub fn append_inbox(root: &Path, text: &str, today: NaiveDate) -> Result<String, NoteError> {
    let rel = "Inbox.md";
    let path = abs(root, rel);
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

/// Markdown → HTML. Raw HTML in the note is shown as text, never executed.
pub fn render_markdown(text: &str) -> String {
    use pulldown_cmark::{html, Event, Options, Parser};
    let (_, body) = frontmatter::split(text);
    let opts = Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH;
    use pulldown_cmark::{CowStr, Tag};
    let safe = |url: CowStr<'_>| -> CowStr<'static> {
        let lower = url.trim().to_ascii_lowercase();
        if lower.starts_with("javascript:") || lower.starts_with("vbscript:") || lower.starts_with("data:") {
            CowStr::Borrowed("#")
        } else {
            CowStr::Boxed(url.to_string().into_boxed_str())
        }
    };
    let events = Parser::new_ext(body, opts).map(|e| match e {
        Event::Html(s) | Event::InlineHtml(s) => Event::Text(s),
        Event::Start(Tag::Link { link_type, dest_url, title, id }) => {
            Event::Start(Tag::Link { link_type, dest_url: safe(dest_url), title, id })
        }
        Event::Start(Tag::Image { link_type, dest_url, title, id }) => {
            Event::Start(Tag::Image { link_type, dest_url: safe(dest_url), title, id })
        }
        other => other,
    });
    let mut out = String::new();
    html::push_html(&mut out, events);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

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
        assert_eq!(create_note(t.path(), "Projects", "Server improvements").unwrap(), "Projects/Server improvements.md");
        assert_eq!(create_note(t.path(), "Projects", "Server improvements").unwrap(), "Projects/Server improvements 2.md");
        assert_eq!(create_note(t.path(), "", "a/b:c?").unwrap(), "a b c.md");
        assert_eq!(fs::read_to_string(t.path().join("notes/Projects/Server improvements.md")).unwrap(), "# Server improvements\n\n");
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

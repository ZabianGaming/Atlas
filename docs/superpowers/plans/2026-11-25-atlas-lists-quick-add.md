# Atlas Lists + Quick Add Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Category checklists ("Paternity Leave", "AI Project Ideas", …) stored as Markdown files, shown on the dashboard as the "Quick Tasks by Area" panel (ref-1/ref-2 designs), with a Quick Add input that files `list: text` into the right list in one keystroke.

**Architecture:** New `src/lists.rs` (parse + line-preserving edits, no server types), store methods for lists, `/lists` routes, dashboard panel, quick-add endpoint. Same file-is-truth rules as recurring items.

**Tech Stack:** unchanged (axum, askama, htmx).

**Spec:** `docs/superpowers/specs/2026-11-25-atlas-design.md` §7.4 (lists), §9 (quick capture). UI references: `docs/design/ref-*.png`.

## Global Constraints

- List file = category: `data/lists/<id>.md`, id `^[a-z0-9-]{1,80}$`.
- Item lines: `- [ ] text`, `- [x] text (done YYYY-MM-DD)`, optional `(due YYYY-MM-DD)`. Lines after a `## Done` heading are archived.
- Edits touch only the affected line(s); everything else in the file (notes, headings, CRLF) is preserved.
- Toggling an item must name the item's text; if the file changed and the line no longer matches, refuse (409) rather than toggle the wrong item.
- Quick Add with an unknown or missing `list:` prefix goes to an auto-created `inbox` list, never dropped.

## Review Focus

1. A list file hand-edited between page load and click → toggle refuses (409) instead of checking the wrong item (Task 2 test).
2. CRLF list files → edits keep CRLF (Task 2 test).
3. Quick Add text containing a colon that isn't a list prefix (`call dr: 3pm`) → goes to inbox with the full text (Task 3 test).
4. Empty/whitespace Quick Add → 422, nothing written (Task 4 test).
5. Lists that fail to parse never hide other lists; they appear in the problems panel (Task 2 test).

## Tasks

### Task 1: `lists.rs` parsing
- `pub struct ListItem { pub index: usize, pub text: String, pub done: bool, pub due: Option<NaiveDate>, pub done_on: Option<NaiveDate>, pub archived: bool }`
- `pub struct List { pub id: String, pub title: String, pub color: Option<String>, pub icon: Option<String>, pub pinned: bool, pub order: Option<i32>, pub items: Vec<ListItem> }` with `open()`, `done_count()`, `overdue(today)`.
- `pub fn parse_list(id: &str, text: &str) -> Result<List, String>`; tests: open/done/archived/due/done_on extraction, CRLF, BOM, title default = id.

### Task 2: line-preserving list edits + store
- `pub fn add_item(text: &str, item: &str) -> String` (appends after the last non-archived checklist line, keeping the file chronological), `pub fn toggle_item(text: &str, index: usize, expected: &str, today: NaiveDate) -> Result<String, ListEditError>`, `pub fn archive_done(text: &str) -> String`, `pub fn new_list_file(title: &str) -> String`.
- Store: `load_lists() -> (Vec<List>, Vec<LoadError>)` (problems for non-.md/subfolders/invalid ids, like recurring), `create_list`, `add_to_list`, `toggle_list_item`, `archive_list`, `ensure_inbox`.
- `Snapshot` gains `lists: Vec<List>`; `load_all` loads both.

### Task 3: Quick Add parsing
- `pub fn route_quick(input: &str, lists: &[List]) -> QuickAdd { list_id: Option<String>, text: String }` — prefix match on id/slug/title (case-insensitive, prefix of a word); no match → `None` (inbox) with full text.

### Task 4: HTTP + UI
- Routes: `GET /lists`, `POST /lists` (create), `POST /lists/{id}/items` (add), `POST /lists/{id}/items/{index}/toggle` (form `text`), `POST /lists/{id}/archive`, `POST /quick`.
- Dashboard "Quick Tasks by Area" panel: pinned lists as colored columns with open items, recently checked items, inline add input, count; Quick Add bar input (Ctrl+K focuses it).
- Sidebar "Lists" with open count; INDEX.md "Lists" section; README schema for lists.

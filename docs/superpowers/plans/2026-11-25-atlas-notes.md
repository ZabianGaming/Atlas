# Atlas Notes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Replace OneNote/Discord prep notes: Markdown notes in `data/notes/**` (folders = notebooks), a Notes page with a notebook tree, editor + rendered preview, search, and a dashboard "Notes" panel (ref-1 design). Quick Add `note: text` appends to an Inbox note.

**Spec:** `docs/superpowers/specs/2026-11-25-atlas-design.md` §7.5, §9. UI refs `docs/design/ref-*.png`.

## Global Constraints

- Note paths are relative to `data/notes/`, `/`-separated, ≤5 folders deep; every segment matches `[A-Za-z0-9 _.()&,'-]+`, never starts with `.`, never `..`; files end in `.md`. Anything else → 404 (no traversal).
- Saving sends the hash of the text the editor loaded; if the file changed on disk since, refuse with 409 (an LLM/editor edit is never overwritten silently).
- Rendered Markdown never passes raw HTML through (notes may be LLM-written; scripts must not run in the app).
- Title = front matter `title`, else first `# ` heading, else file name.

## Review Focus

1. Note edited on disk while open in the editor → save refused with a visible message, nothing lost (Task 1/2 tests).
2. Traversal attempts (`../`, absolute, backslashes, `.git`) → 404 (Task 1 test).
3. `<script>` / `<img onerror>` in a note → rendered as text (Task 1 test).
4. Notes with CRLF / BOM / no front matter → titles and snippets correct (Task 1 test).
5. Dashboard live refresh must never wipe unsaved editor text (Notes page editor is outside refreshed regions).

## Tasks

1. `src/notes.rs`: `NoteRef { path, title, folder, tags, pinned, modified, snippet }`, `scan_notes(root) -> (Vec<NoteRef>, Vec<LoadError>)`, `valid_note_path`, `read_note`, `save_note(path, text, base_hash)`, `create_note(folder, title)`, `append_inbox(text, today)`, `search(notes, query)`, `render_markdown(text)`, `text_hash`.
2. Routes/UI: `GET /notes` (tree + selected note), `POST /notes` (new), `POST /notes/save`, `POST /notes/preview`, dashboard Notes panel (pinned then recent, 4 rows), Quick Add `note:` prefix, sidebar entry, INDEX.md + README sections.

# Atlas — notes for coding agents

Personal always-open dashboard: Rust (axum + askama + htmx) serving a local page; all data is plain
Markdown in `data/` (git-ignored, its own local git repo). Design: `docs/superpowers/specs/`.
Plans: `docs/superpowers/plans/`. UI must follow `docs/design/ref-*.png`.
Status, next steps and deferred issues: `docs/ROADMAP.md` (update it when a feature ships).

## After every change

1. `CARGO_TARGET_DIR=target/work cargo test` and `cargo clippy --all-targets -- -D warnings`
   (`target/work` avoids the exe lock of a running instance).
2. Rebuild the launchable exe: `powershell -ExecutionPolicy Bypass -File scripts\build-exe.ps1`.
   It writes `atlas.exe` in the repo root and hot-restarts a running Atlas; the open window
   reloads itself via `/version`. The owner launches Atlas from that root `atlas.exe`.

## Conventions

- Files in `data/` are the source of truth; edits are line-preserving (`frontmatter.rs`, `lists.rs`).
- Every write is atomic (`store::write_atomic`); never hold state that isn't on disk.
- Unreadable/misplaced files are shown as problems, never silently skipped.
- Panels render only real data (no placeholders). Continuous animation only while the window is focused.
- Keep `data_templates/README.md` (copied to `data/README.md`) and `INDEX.md` generation in sync with schema changes.

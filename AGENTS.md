# Atlas project instructions

Atlas is a local Rust dashboard built with axum, Askama, and htmx. The design
specs and plans live in `docs/superpowers/`. Follow the UI references in
`docs/design/` and update `docs/ROADMAP.md` when a feature ships.

## Build and validation

1. From the project root, run `cargo test` and
   `cargo clippy --all-targets -- -D warnings`.
2. Rebuild the launchable binary with
   `powershell -ExecutionPolicy Bypass -File scripts\build-exe.ps1`. The script
   refreshes the root `atlas.exe` and hot-restarts a running Atlas. An open Atlas
   window reloads through `/version`.

Use the shared root `target/` directory for tests, Clippy, and release builds.
Clear any inherited `CARGO_TARGET_DIR` override for this workflow. Launch the
root copy of `atlas.exe` so Windows does not lock Cargo's output. Use the
development profile's line-table debug info and keep incremental compilation
enabled for routine work. Windows MSVC builds use the Windows SDK resource
compiler to embed the executable icon.

## Cleanup after validation

- Put temporary QA logs, screenshots, browser profiles, and fixture data in a
  dedicated temporary directory. Remove it after verification when the
  artifacts are no longer needed. If a failure still needs investigation,
  retain only the artifacts needed to diagnose it and report their location.
- Keep the shared Cargo cache for routine rebuilds and review its size
  periodically. Use `cargo clean --dry-run --target-dir target` to inspect the
  cleanup. Run without `--dry-run` when reclaiming build cache space. Verify the
  root executable before removing its `atlas.exe.old` rollback copy.
- Preserve `atlas.toml`, the root `atlas.exe`, `data/` and its local Git history,
  including the app's `data/log/` completion records. Keep the live Atlas log
  in `%LOCALAPPDATA%\Atlas\atlas.log` separate from temporary QA logs.

## Data and UI conventions

- Files in `data/` are the source of truth. Preserve unrelated lines when
  editing, following the patterns in `frontmatter.rs` and `lists.rs`.
- Write data atomically with `store::write_atomic`. Keep persistent state on disk.
- Show unreadable and misplaced files as problems in the UI.
- Render panels from real data. Run continuous animation only while the window
  is focused.
- Keep `data_templates/README.md` and `INDEX.md` generation in sync with schema
  changes. Atlas copies the template to `data/README.md` when it initializes.

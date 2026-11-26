//! File watcher (outside edits → live refresh) and the once-a-minute tick.

use std::path::{Component, Path};
use std::time::Duration;

use notify_debouncer_mini::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_mini::{new_debouncer, DebounceEventResult, Debouncer};

use super::AppState;

/// Whether a change at `rel` (relative to the data root) should refresh the
/// app. Files Atlas generates itself are ignored to avoid feedback loops.
pub fn is_relevant(rel: &Path) -> bool {
    let first = rel.components().next();
    if let Some(Component::Normal(name)) = first {
        if matches!(name.to_str(), Some(".git" | "log" | ".trash")) {
            return false;
        }
    }
    if rel == Path::new("INDEX.md") {
        return false;
    }
    !rel.to_string_lossy().ends_with(".tmp")
}

/// Watch the data folder. Keep the returned debouncer alive.
pub fn spawn_watcher(state: AppState) -> anyhow::Result<Debouncer<RecommendedWatcher>> {
    let root = std::fs::canonicalize(state.store.root())?;
    let watch_root = root.clone();
    let mut debouncer = new_debouncer(Duration::from_millis(300), move |res: DebounceEventResult| match res {
        Ok(events) => {
            let relevant = events.iter().any(|e| e.path.strip_prefix(&watch_root).map(is_relevant).unwrap_or(false));
            if relevant {
                state.notify_changed();
            }
        }
        Err(e) => tracing::warn!("watch error: {e}"),
    })?;
    debouncer.watcher().watch(&root, RecursiveMode::Recursive)?;
    Ok(debouncer)
}

/// Every minute: refresh INDEX.md; at a date change, tell the page.
pub fn spawn_tick(state: AppState) {
    tokio::spawn(async move {
        let mut last_day = state.clock.today();
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        interval.tick().await;
        loop {
            interval.tick().await;
            let today = state.clock.today();
            if today != last_day {
                last_day = today;
                state.notify_changed();
            } else {
                state.refresh_index();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn relevance_filter() {
        assert!(is_relevant(Path::new("recurring/mortgage.md")));
        assert!(is_relevant(Path::new("README.md")));
        for p in ["INDEX.md", ".git/index", ".git", "log/2026-11.jsonl", ".trash/x.md", "recurring/x.md.tmp", "INDEX.md.tmp"] {
            assert!(!is_relevant(Path::new(p)), "{p}");
        }
    }
}

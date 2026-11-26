//! Auto-commit the data folder to its own local git repo (history + undo).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{bail, Context};
use tokio::sync::broadcast;

fn command() -> Command {
    let mut c = Command::new("git");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

fn git(root: &Path, args: &[&str]) -> anyhow::Result<String> {
    let out = command().arg("-C").arg(root).args(args).output().context("running git")?;
    if !out.status.success() {
        bail!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn git_available() -> bool {
    command().arg("--version").output().is_ok_and(|o| o.status.success())
}

/// Commit everything in `root` (initializing the repo if needed).
/// Returns whether a commit was made.
pub fn commit_all(root: &Path, message: &str) -> anyhow::Result<bool> {
    if !root.join(".git").exists() {
        git(root, &["init", "-q"])?;
        git(root, &["config", "user.name", "Atlas"])?;
        git(root, &["config", "user.email", "atlas@localhost"])?;
        git(root, &["config", "commit.gpgsign", "false"])?;
    }
    git(root, &["add", "-A"])?;
    if git(root, &["status", "--porcelain"])?.trim().is_empty() {
        return Ok(false);
    }
    git(root, &["commit", "-q", "-m", message])?;
    Ok(true)
}

/// After changes, wait for `debounce` of quiet, then commit.
pub fn spawn_autosave(root: PathBuf, mut rx: broadcast::Receiver<()>, debounce: Duration) {
    if !git_available() {
        tracing::warn!("git not found; data folder history is disabled");
        return;
    }
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Err(broadcast::error::RecvError::Closed) => return,
                _ => {}
            }
            // Keep extending the wait while changes keep arriving.
            loop {
                match tokio::time::timeout(debounce, rx.recv()).await {
                    Ok(Err(broadcast::error::RecvError::Closed)) => return,
                    Ok(_) => continue,
                    Err(_) => break,
                }
            }
            let root = root.clone();
            let res = tokio::task::spawn_blocking(move || commit_all(&root, "atlas autosave")).await;
            if let Ok(Err(e)) = res {
                tracing::warn!("autosave failed: {e}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commits_only_when_dirty() {
        if !git_available() {
            eprintln!("git not installed; skipping");
            return;
        }
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("a.md"), "hello").unwrap();
        assert!(commit_all(t.path(), "atlas autosave").unwrap());
        assert!(!commit_all(t.path(), "atlas autosave").unwrap());
        let out = git(t.path(), &["rev-list", "--count", "HEAD"]).unwrap();
        assert_eq!(out.trim(), "1");
        std::fs::write(t.path().join("a.md"), "changed").unwrap();
        assert!(commit_all(t.path(), "atlas autosave").unwrap());
    }
}

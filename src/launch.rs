//! Opening the app window and detecting an already-running Atlas.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub fn app_window_args(port: u16, profile_dir: &Path) -> Vec<String> {
    vec![
        // Edge needs an app name without dots to read its saved placement.
        format!("--app=http://localhost:{port}/launch"),
        // Fixed bounds override the Edge profile's saved maximized state.
        format!("--user-data-dir={}", profile_dir.display()),
        "--no-first-run".to_string(),
    ]
}

pub fn find_edge() -> Option<PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|base| PathBuf::from(base).join(r"Microsoft\Edge\Application\msedge.exe"))
        .find(|p| p.is_file())
}

fn profile_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(r"Atlas\edge-profile")
}

/// Open Atlas in a dedicated Edge app window (falls back to the default browser).
pub fn open_window(port: u16) {
    let spawned = find_edge().map(|edge| Command::new(edge).args(app_window_args(port, &profile_dir())).spawn());
    match spawned {
        Some(Ok(_)) => {}
        other => {
            if let Some(Err(e)) = other {
                tracing::warn!("couldn't start Edge: {e}; using default browser");
            }
            let url = format!("http://127.0.0.1:{port}/");
            let _ = Command::new("cmd").args(["/C", "start", "", &url]).spawn();
        }
    }
}

/// Whether an Atlas server answers `/health` on `port`.
pub fn probe_atlas(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_secs(1)) else { return false };
    let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
    if s.write_all(b"GET /health HTTP/1.0\r\nHost: 127.0.0.1\r\n\r\n").is_err() {
        return false;
    }
    let mut resp = String::new();
    let _ = s.read_to_string(&mut resp);
    resp.split_once("\r\n\r\n").is_some_and(|(_, body)| body == "atlas")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn app_window_args_leave_placement_to_edge() {
        assert_eq!(
            app_window_args(7878, Path::new("C:/p")),
            vec![
                "--app=http://localhost:7878/launch".to_string(),
                "--user-data-dir=C:/p".to_string(),
                "--no-first-run".to_string(),
            ]
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn probe_atlas_true_for_atlas() {
        let t = tempfile::tempdir().unwrap();
        let state = crate::server::AppState::new(
            crate::store::Store::new(t.path().to_path_buf()),
            std::sync::Arc::new(crate::server::SystemClock),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, crate::server::router(state)).await.unwrap() });
        assert!(tokio::task::spawn_blocking(move || probe_atlas(port)).await.unwrap());
    }

    #[test]
    fn probe_atlas_false_for_other() {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut buf = [0u8; 512];
            let _ = s.read(&mut buf);
            s.write_all(b"HTTP/1.0 200 OK\r\n\r\nnginx").unwrap();
        });
        assert!(!probe_atlas(port));
    }

    #[test]
    fn probe_atlas_false_when_closed() {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert!(!probe_atlas(port));
    }
}

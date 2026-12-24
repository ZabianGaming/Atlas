#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use atlas::config::Config;
use atlas::launch::{open_window, probe_atlas};
use atlas::server::{serve, AppState, SystemClock};
use atlas::store::Store;

struct Args {
    config: Option<PathBuf>,
    no_window: bool,
}

fn parse_args() -> Args {
    let mut args = Args { config: None, no_window: false };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--config" => {
                if let Some(p) = it.next() {
                    args.config = Some(PathBuf::from(p));
                }
            }
            "--no-window" => args.no_window = true,
            other => eprintln!("ignoring unknown argument {other}"),
        }
    }
    args
}

fn init_logging() {
    let dir = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Atlas");
    let _ = std::fs::create_dir_all(&dir);
    let builder = tracing_subscriber::fmt().with_max_level(tracing::Level::INFO);
    if cfg!(debug_assertions) {
        builder.init();
    } else if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("atlas.log")) {
        builder.with_ansi(false).with_writer(Mutex::new(f)).init();
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_logging();
    let args = parse_args();
    let config_path = args.config.unwrap_or_else(|| {
        let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from));
        let cwd = std::env::current_dir().unwrap_or_default();
        atlas::config::find_config(exe_dir.as_deref(), &cwd)
    });
    let config = Config::load(&config_path)?;
    tracing::info!("config: {}", config_path.display());
    let url = format!("http://127.0.0.1:{}/", config.port);

    let listener = match tokio::net::TcpListener::bind(("127.0.0.1", config.port)).await {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            let port = config.port;
            if tokio::task::spawn_blocking(move || probe_atlas(port)).await? {
                tracing::info!("Atlas is already running; opening its window");
                open_window(port);
                return Ok(());
            }
            let msg = format!("port {port} is in use by another program");
            tracing::error!("{msg}");
            eprintln!("{msg}");
            std::process::exit(1);
        }
        Err(e) => return Err(e.into()),
    };

    let store = Store::new(config.data_dir.clone());
    store.ensure_layout()?;
    tracing::info!("Atlas serving {} from {}", url, config.data_dir.display());
    let state = AppState::new(store, Arc::new(SystemClock));
    if let Some(sync) = config.phone_sync {
        if let Err(error) = atlas::phone_sync::start(state.clone(), sync) {
            tracing::error!("could not start phone Notes sync: {error}");
        }
    }
    if config.open_window && !args.no_window {
        open_window(config.port);
    }
    serve(listener, state).await
}

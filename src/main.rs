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
    upload_phone_photos: bool,
    preview_phone_calendar: bool,
    publish_phone_calendar: Option<String>,
}

fn parse_args() -> Args {
    let mut args = Args {
        config: None, no_window: false, upload_phone_photos: false,
        preview_phone_calendar: false, publish_phone_calendar: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--config" => {
                if let Some(p) = it.next() {
                    args.config = Some(PathBuf::from(p));
                }
            }
            "--no-window" => args.no_window = true,
            "--upload-phone-photos" => args.upload_phone_photos = true,
            "--preview-phone-calendar" => args.preview_phone_calendar = true,
            "--publish-phone-calendar" => args.publish_phone_calendar = Some(it.next().unwrap_or_default()),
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
    if args.preview_phone_calendar {
        let (events, problems) = atlas::phone_sync::preview_calendar(&config.data_dir);
        tracing::info!("{events} readable calendar records and {problems} calendar problems");
        return Ok(());
    }
    if let Some(timezone) = args.publish_phone_calendar {
        if timezone.trim().is_empty() {
            anyhow::bail!("Provide your desktop calendar time zone after --publish-phone-calendar");
        }
        let sync = config.phone_sync.ok_or_else(|| anyhow::anyhow!("Configure the cloud endpoint and credentials before publishing Calendar"))?;
        let (records, problems) = atlas::phone_sync::publish_calendar(&config.data_dir, sync, &timezone).await?;
        tracing::info!("Published {records} Calendar records and found {problems} local problems");
        return Ok(());
    }
    if args.upload_phone_photos {
        let sync = config.phone_sync.ok_or_else(|| anyhow::anyhow!("Configure phone sync before uploading photos"))?;
        let count = atlas::phone_sync::upload_existing_photos(&config.data_dir, sync).await?;
        tracing::info!("Cloud photos available for {count} attachments");
        return Ok(());
    }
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
    let state = AppState::new(store, Arc::new(SystemClock))
        .with_receipts_url(config.phone_sync.as_ref().map(|sync| sync.receipts_url()));
    if let Some(calendar) = config.phone_calendar {
        if let Err(error) = atlas::phone_sync::start_calendar(state.clone(), calendar) {
            tracing::error!("could not start phone Calendar sync: {error}");
        }
    }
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

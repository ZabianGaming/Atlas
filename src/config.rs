//! Application configuration loaded from `atlas.toml`.

use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub data_dir: PathBuf,
    pub port: u16,
    pub open_window: bool,
    pub phone_sync: Option<PhoneSyncConfig>,
    pub phone_calendar: Option<PhoneCalendarConfig>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhoneSyncConfig {
    pub url: String,
    pub access_credentials_file: Option<PathBuf>,
    pub key_file: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhoneCalendarConfig {
    pub timezone: String,
    #[serde(default)]
    pub include_dashboard: bool,
    pub connection: PhoneSyncConfig,
}

impl PhoneSyncConfig {
    /// The Receipts app is served under the same address as phone sync.
    pub fn receipts_url(&self) -> String {
        format!("{}/receipts/", self.url.trim_end_matches('/'))
    }

    fn resolve_files(mut self, base: &Path) -> Self {
        self.access_credentials_file = self.access_credentials_file.map(|p| base.join(p));
        self.key_file = self.key_file.map(|p| base.join(p));
        self
    }
}
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    data_dir: Option<PathBuf>,
    port: Option<u16>,
    open_window: Option<bool>,
    phone_sync: Option<PhoneSyncConfig>,
    phone_calendar: Option<PhoneCalendarConfig>,
}

/// Where to read `atlas.toml` from when `--config` isn't given: the nearest
/// one in the executable's folder or its parents (so a Startup shortcut works
/// regardless of its "Start in" folder), else the current directory.
pub fn find_config(exe_dir: Option<&Path>, cwd: &Path) -> PathBuf {
    exe_dir
        .into_iter()
        .flat_map(Path::ancestors)
        .map(|dir| dir.join("atlas.toml"))
        .find(|p| p.is_file())
        .unwrap_or_else(|| cwd.join("atlas.toml"))
}

impl Config {
    /// Load config from `path`. A missing file yields defaults. A relative
    /// `data_dir` is resolved against the config file's directory.
    pub fn load(path: &Path) -> anyhow::Result<Config> {
        let base = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let raw = match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str::<RawConfig>(&text)
                .with_context(|| format!("invalid config file {}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => RawConfig::default(),
            Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
        };
        let data_dir = match raw.data_dir {
            Some(p) if p.is_absolute() || p.has_root() => p,
            Some(p) => base.join(p),
            None => base.join("data"),
        };
        Ok(Config {
            data_dir,
            port: raw.port.unwrap_or(7878),
            open_window: raw.open_window.unwrap_or(true),
            phone_sync: raw.phone_sync.map(|config| config.resolve_files(&base)),
            phone_calendar: raw.phone_calendar.map(|config| PhoneCalendarConfig {
                timezone: config.timezone,
                include_dashboard: config.include_dashboard,
                connection: config.connection.resolve_files(&base),
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let c = Config::load(&dir.path().join("atlas.toml")).unwrap();
        assert_eq!(c.data_dir, dir.path().join("data"));
        assert_eq!(c.port, 7878);
        assert!(c.open_window);
    }

    #[test]
    fn relative_data_dir_resolves_against_config_dir() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("atlas.toml"),
            "data_dir = \"mydata\"\nport = 9000\nopen_window = false\n",
        )
        .unwrap();
        let c = Config::load(&dir.path().join("atlas.toml")).unwrap();
        assert_eq!(c.data_dir, dir.path().join("mydata"));
        assert_eq!(c.port, 9000);
        assert!(!c.open_window);
    }

    #[test]
    fn absolute_data_dir_kept() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("atlas.toml"),
            "data_dir = \"C:/elsewhere/data\"\n",
        )
        .unwrap();
        let c = Config::load(&dir.path().join("atlas.toml")).unwrap();
        assert_eq!(c.data_dir, std::path::PathBuf::from("C:/elsewhere/data"));
    }

    #[test]
    fn find_config_prefers_exe_ancestors() {
        let root = tempfile::tempdir().unwrap();
        let exe_dir = root.path().join("target").join("release");
        std::fs::create_dir_all(&exe_dir).unwrap();
        std::fs::write(root.path().join("atlas.toml"), "").unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        assert_eq!(
            find_config(Some(&exe_dir), elsewhere.path()),
            root.path().join("atlas.toml")
        );
    }

    #[test]
    fn find_config_falls_back_to_cwd() {
        let exe = tempfile::tempdir().unwrap();
        let cwd = tempfile::tempdir().unwrap();
        assert_eq!(
            find_config(Some(exe.path()), cwd.path()),
            cwd.path().join("atlas.toml")
        );
        assert_eq!(find_config(None, cwd.path()), cwd.path().join("atlas.toml"));
    }

    #[test]
    fn invalid_toml_is_error() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("atlas.toml"), "port = \"abc\"\n").unwrap();
        assert!(Config::load(&dir.path().join("atlas.toml")).is_err());
    }

    #[test]
    fn receipts_url_handles_a_trailing_slash() {
        for url in ["https://atlas.example.com", "https://atlas.example.com/"] {
            let config = PhoneSyncConfig { url: url.into(), access_credentials_file: None, key_file: None };
            assert_eq!(config.receipts_url(), "https://atlas.example.com/receipts/");
        }
    }
}

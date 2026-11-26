//! Reads and writes the data folder. Files are the single source of truth.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use serde::Deserialize;

use crate::frontmatter;
use crate::model::{Kind, LoadError, RecurringItem, Snapshot};
use crate::recurrence::Schedule;

const README: &str = include_str!("../data_templates/README.md");
const SEED: &[(&str, &str)] = &[
    ("mortgage.md", include_str!("../data_templates/seed/mortgage.md")),
    ("electric.md", include_str!("../data_templates/seed/electric.md")),
    ("car-payment-verify.md", include_str!("../data_templates/seed/car-payment-verify.md")),
    ("statements.md", include_str!("../data_templates/seed/statements.md")),
];
const SEED_MARKER: &str = ".atlas-seeded";
const DIRS: &[&str] = &["recurring", "lists", "notes", "calendar", "log"];

/// Item ids are file stems: `^[a-z0-9-]{1,80}$`.
pub fn is_valid_id(id: &str) -> bool {
    (1..=80).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[derive(Debug, Default, Deserialize)]
struct RawRecurring {
    title: Option<String>,
    category: Option<String>,
    kind: Option<Kind>,
    schedule: Option<String>,
    target: Option<i32>,
    lead: Option<u32>,
    last_done: Option<NaiveDate>,
    snooze_until: Option<NaiveDate>,
    amount: Option<f64>,
    link: Option<String>,
}

pub struct Store {
    root: PathBuf,
}

impl Store {
    pub fn new(root: PathBuf) -> Store {
        Store { root }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn recurring_dir(&self) -> PathBuf {
        self.root.join("recurring")
    }

    /// Create the folder layout, README, and (once ever) the seed items.
    pub fn ensure_layout(&self) -> io::Result<()> {
        for dir in DIRS {
            fs::create_dir_all(self.root.join(dir))?;
        }
        let readme = self.root.join("README.md");
        if !readme.exists() {
            write_atomic(&readme, README)?;
        }
        let marker = self.root.join(SEED_MARKER);
        if !marker.exists() {
            for (name, text) in SEED {
                let p = self.recurring_dir().join(name);
                if !p.exists() {
                    write_atomic(&p, text)?;
                }
            }
            fs::write(marker, "Seed items were created once; delete them freely.\n")?;
        }
        Ok(())
    }

    /// Load every recurring item. Unreadable files become `LoadError`s.
    pub fn load_all(&self) -> Snapshot {
        let mut snap = Snapshot::default();
        let mut paths: Vec<PathBuf> = match fs::read_dir(self.recurring_dir()) {
            Ok(rd) => rd
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "md"))
                .collect(),
            Err(_) => Vec::new(),
        };
        paths.sort();
        for path in paths {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let rel_path = format!("recurring/{name}");
            match load_recurring(&path) {
                Ok(item) => snap.recurring.push(item),
                Err(message) => snap.errors.push(LoadError { rel_path, message }),
            }
        }
        snap
    }
}

fn load_recurring(path: &Path) -> Result<RecurringItem, String> {
    let id = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    if !is_valid_id(&id) {
        return Err("file name must use only lowercase letters, digits and '-'".into());
    }
    let text = fs::read_to_string(path).map_err(|e| format!("can't read file: {e}"))?;
    let (yaml, body) = frontmatter::split(&text);
    let raw: RawRecurring = match yaml {
        Some(y) if !y.trim().is_empty() => {
            serde_yaml_ng::from_str(y).map_err(|e| format!("front matter: {e}"))?
        }
        _ => RawRecurring::default(),
    };
    let schedule_raw = raw.schedule.ok_or("schedule: missing (e.g. `schedule: monthly 1`)")?;
    let schedule: Schedule = schedule_raw.parse().map_err(|e| format!("schedule: {e}"))?;
    Ok(RecurringItem {
        path: path.to_path_buf(),
        title: raw.title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| id.clone()),
        category: raw.category.filter(|c| !c.trim().is_empty()).unwrap_or_else(|| "General".into()),
        kind: raw.kind.unwrap_or_default(),
        target: raw.target.unwrap_or(0),
        lead: raw.lead.unwrap_or_else(|| schedule.default_lead()),
        schedule,
        schedule_raw: schedule_raw.trim().to_string(),
        last_done: raw.last_done,
        snooze_until: raw.snooze_until,
        amount: raw.amount,
        link: raw.link.filter(|l| !l.trim().is_empty()),
        body: body.to_string(),
        id,
    })
}

/// Write via a temp file in the same directory, then rename over the target.
pub fn write_atomic(path: &Path, contents: &str) -> io::Result<()> {
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default()
    ));
    fs::write(&tmp, contents)?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Kind;
    use chrono::NaiveDate;
    use std::fs;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn setup() -> (tempfile::TempDir, Store) {
        let t = tempfile::tempdir().unwrap();
        fs::create_dir_all(t.path().join("recurring")).unwrap();
        let s = Store::new(t.path().to_path_buf());
        (t, s)
    }

    fn put(t: &tempfile::TempDir, rel: &str, text: &str) {
        let p = t.path().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    #[test]
    fn ensure_layout_creates_dirs_readme_and_seed_once() {
        let t = tempfile::tempdir().unwrap();
        let s = Store::new(t.path().to_path_buf());
        s.ensure_layout().unwrap();
        for dir in ["recurring", "lists", "notes", "calendar", "log"] {
            assert!(t.path().join(dir).is_dir(), "{dir}");
        }
        assert!(t.path().join("README.md").is_file());
        let snap = s.load_all();
        assert_eq!(snap.recurring.len(), 4, "{:?}", snap.errors);
        assert!(snap.errors.is_empty());
        fs::remove_file(t.path().join("recurring/mortgage.md")).unwrap();
        s.ensure_layout().unwrap();
        assert_eq!(s.load_all().recurring.len(), 3);
    }

    #[test]
    fn loads_fields_and_defaults() {
        let (t, s) = setup();
        put(
            &t,
            "recurring/electric.md",
            "---\ntitle: Electric\ncategory: Bills\nschedule: monthly 10\ntarget: 9\nlast_done: 2026-11-01\namount: 120.5\n---\nnotes\n",
        );
        put(&t, "recurring/bare.md", "---\nschedule: weekly mon\n---\n");
        let snap = s.load_all();
        assert!(snap.errors.is_empty(), "{:?}", snap.errors);
        let bare = &snap.recurring[0];
        assert_eq!((bare.id.as_str(), bare.title.as_str(), bare.category.as_str(), bare.lead), ("bare", "bare", "General", 2));
        let e = &snap.recurring[1];
        assert_eq!(e.id, "electric");
        assert_eq!((e.target, e.lead, e.kind), (9, 7, Kind::Task));
        assert_eq!(e.last_done, Some(d(2026, 11, 1)));
        assert_eq!(e.amount, Some(120.5));
        assert_eq!(e.schedule_raw, "monthly 10");
        assert_eq!(e.body, "notes\n");
    }

    #[test]
    fn bad_files_become_errors_not_failures() {
        let (t, s) = setup();
        put(&t, "recurring/good.md", "---\nschedule: monthly 1\n---\n");
        put(&t, "recurring/bad-yaml.md", "---\ntitle: [unclosed\n---\n");
        put(&t, "recurring/bad-sched.md", "---\nschedule: fortnightly\n---\n");
        put(&t, "recurring/no-sched.md", "---\ntitle: X\n---\n");
        let snap = s.load_all();
        assert_eq!(snap.recurring.len(), 1);
        assert_eq!(snap.errors.len(), 3, "{:?}", snap.errors);
        assert!(snap.errors.iter().any(|e| e.rel_path == "recurring/bad-sched.md" && e.message.starts_with("schedule:")));
        assert!(snap.errors.iter().any(|e| e.rel_path == "recurring/no-sched.md" && e.message.starts_with("schedule:")));
    }

    #[test]
    fn ignores_non_md_and_subfolders() {
        let (t, s) = setup();
        put(&t, "recurring/notes.txt", "x");
        put(&t, "recurring/sub/x.md", "---\nschedule: monthly 1\n---\n");
        put(&t, "recurring/ok.md", "---\nschedule: monthly 1\n---\n");
        let snap = s.load_all();
        assert_eq!(snap.recurring.len(), 1);
        assert!(snap.errors.is_empty());
    }

    #[test]
    fn crlf_bom_file_loads() {
        let (t, s) = setup();
        put(&t, "recurring/x.md", "\u{feff}---\r\ntitle: X\r\nschedule: monthly 1\r\n---\r\n");
        let snap = s.load_all();
        assert!(snap.errors.is_empty(), "{:?}", snap.errors);
        assert_eq!(snap.recurring[0].title, "X");
    }

    #[test]
    fn invalid_id_filename_is_error() {
        let (t, s) = setup();
        put(&t, "recurring/Bad Name.md", "---\nschedule: monthly 1\n---\n");
        let snap = s.load_all();
        assert_eq!(snap.recurring.len(), 0);
        assert_eq!(snap.errors.len(), 1);
    }

    #[test]
    fn id_validation() {
        assert!(is_valid_id("car-payment-verify"));
        let long = "a".repeat(81);
        for bad in ["", "../x", "A", "a b", "a.md", long.as_str()] {
            assert!(!is_valid_id(bad), "{bad}");
        }
    }
}

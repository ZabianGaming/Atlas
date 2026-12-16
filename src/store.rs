//! Reads and writes the data folder. Files are the single source of truth.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError, RwLock};

use chrono::NaiveDate;
use serde::Deserialize;

use crate::frontmatter;
use crate::model::{Kind, LoadError, NewRecurring, RecurringItem, Snapshot};
use crate::recurrence::Schedule;

mod calendar;
pub use calendar::{calendar_between, CalendarEntry, EventRef, Occurrence};

const README: &str = include_str!("../data_templates/README.md");
const SEED: &[(&str, &str)] = &[
    ("mortgage.md", include_str!("../data_templates/seed/mortgage.md")),
    ("electric.md", include_str!("../data_templates/seed/electric.md")),
    ("car-payment-verify.md", include_str!("../data_templates/seed/car-payment-verify.md")),
    ("statements.md", include_str!("../data_templates/seed/statements.md")),
];
const SEED_MARKER: &str = ".atlas-seeded";
const DIRS: &[&str] = &["recurring", "lists", "notes", "calendar", "log"];
const DASHBOARD_LIST_ORDER: &str = ".dashboard-list-order.json";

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
    done_through: Option<NaiveDate>,
    snooze_until: Option<NaiveDate>,
    amount: Option<f64>,
    link: Option<String>,
    icon: Option<String>,
}

pub struct Store {
    root: PathBuf,
    calendar_lock: RwLock<()>,
    lists_lock: Mutex<()>,
}

impl Store {
    pub fn new(root: PathBuf) -> Store {
        Store { root, calendar_lock: RwLock::new(()), lists_lock: Mutex::new(()) }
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
        for (rel_path, path) in scan_md(&self.root, "recurring", &mut snap.errors) {
            match load_recurring(&path) {
                Ok(item) => snap.recurring.push(item),
                Err(message) => snap.errors.push(LoadError { rel_path, message }),
            }
        }
        {
            let _guard = self.lists_lock.lock().unwrap_or_else(PoisonError::into_inner);
            snap.lists = self.load_lists(&mut snap.errors);
            match self.read_dashboard_list_order() {
                Ok(order) => snap.dashboard_list_order = order,
                Err(error) => snap.errors.push(LoadError {
                    rel_path: DASHBOARD_LIST_ORDER.into(),
                    message: error.to_string(),
                }),
            }
        }
        let (calendar, calendar_errors) = self.load_calendar();
        snap.events = calendar;
        snap.errors.extend(calendar_errors);
        let (notes, note_problems) = crate::notes::scan_notes(&self.root);
        snap.notes = notes;
        snap.quick_notes = crate::notes::quick_notes(&self.root).1.into_iter().take(4).collect();
        snap.errors.extend(note_problems);
        snap.errors.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        snap
    }

    fn load_lists(&self, errors: &mut Vec<LoadError>) -> Vec<crate::lists::List> {
        let mut lists = Vec::new();
        for (rel_path, path) in scan_md(&self.root, "lists", errors) {
            match load_list(&path) {
                Ok(list) => lists.push(list),
                Err(message) => errors.push(LoadError { rel_path, message }),
            }
        }
        lists.sort_by(|a, b| {
            a.order
                .unwrap_or(i32::MAX)
                .cmp(&b.order.unwrap_or(i32::MAX))
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
        lists
    }

    fn read_dashboard_list_order(&self) -> io::Result<Vec<String>> {
        match fs::read_to_string(self.root.join(DASHBOARD_LIST_ORDER)) {
            Ok(text) => Ok(serde_json::from_str(&text)?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(error),
        }
    }

    pub fn move_dashboard_list(&self, id: &str, neighbor: &str, earlier: bool, today: NaiveDate) -> Result<(), StoreError> {
        let _guard = self.lists_lock.lock().unwrap_or_else(PoisonError::into_inner);
        self.list_path(id)?;
        let lists = self.load_lists(&mut Vec::new());
        let order = self.read_dashboard_list_order()?;
        let sorted = crate::lists::dashboard_order(&lists, &order);
        let visible: Vec<_> = crate::lists::dashboard_visible(&sorted, today).map(|list| list.id.as_str()).collect();
        let pair = if earlier { [neighbor, id] } else { [id, neighbor] };
        if !visible.windows(2).any(|window| window == pair) {
            return Err(StoreError::Conflict);
        }
        let ids: Vec<_> = sorted
            .iter()
            .map(|list| match list.id.as_str() {
                key if key == id => neighbor,
                key if key == neighbor => id,
                key => key,
            })
            .collect();
        write_atomic(&self.root.join(DASHBOARD_LIST_ORDER), &serde_json::to_string_pretty(&ids).map_err(io::Error::from)?)?;
        Ok(())
    }

    fn lists_dir(&self) -> PathBuf {
        self.root.join("lists")
    }

    fn list_path(&self, id: &str) -> Result<PathBuf, StoreError> {
        if !is_valid_id(id) {
            return Err(StoreError::NotFound);
        }
        let p = self.lists_dir().join(format!("{id}.md"));
        if p.is_file() { Ok(p) } else { Err(StoreError::NotFound) }
    }

    fn edit_list(&self, id: &str, f: impl FnOnce(&str) -> Result<String, StoreError>) -> Result<(), StoreError> {
        let _guard = self.lists_lock.lock().unwrap_or_else(PoisonError::into_inner);
        let p = self.list_path(id)?;
        let text = fs::read_to_string(&p)?;
        let new = f(&text)?;
        if new != text {
            write_atomic(&p, &new)?;
        }
        Ok(())
    }

    /// Create a new pinned list. Returns its id.
    pub fn create_list(&self, title: &str) -> Result<String, StoreError> {
        if title.trim().is_empty() {
            return Err(StoreError::Invalid("list name is required".into()));
        }
        let _guard = self.lists_lock.lock().unwrap_or_else(PoisonError::into_inner);
        fs::create_dir_all(self.lists_dir())?;
        let base = slugify(title);
        let mut id = base.clone();
        let mut n = 2;
        while self.lists_dir().join(format!("{id}.md")).exists() {
            id = format!("{base}-{n}");
            n += 1;
        }
        write_atomic(&self.lists_dir().join(format!("{id}.md")), &crate::lists::new_list_file(title))?;
        Ok(id)
    }

    /// Add an event to `calendar/<year>.md` (created on first use).
    pub fn add_event(&self, e: &crate::events::NewEvent) -> Result<(), StoreError> {
        self.create_event(&crate::events::Event::from(e))
    }

    /// The `inbox` list, created on first use.
    pub fn ensure_inbox(&self) -> Result<String, StoreError> {
        let _guard = self.lists_lock.lock().unwrap_or_else(PoisonError::into_inner);
        let p = self.lists_dir().join("inbox.md");
        if !p.exists() {
            fs::create_dir_all(self.lists_dir())?;
            write_atomic(&p, &crate::lists::new_list_file("Inbox"))?;
        }
        Ok("inbox".into())
    }

    pub fn add_to_list(&self, id: &str, item: &str) -> Result<(), StoreError> {
        if item.trim().is_empty() {
            return Err(StoreError::Invalid("item text is required".into()));
        }
        self.edit_list(id, |t| Ok(crate::lists::add_item(t, item)))
    }

    /// Toggle (`want` = None) or set (`want` = Some(done)) a list item.
    pub fn toggle_list_item(&self, id: &str, index: usize, expected: &str, want: Option<bool>, today: NaiveDate) -> Result<(), StoreError> {
        self.edit_list(id, |t| {
            let r = match want {
                Some(done) => crate::lists::set_item(t, index, expected, done, today),
                None => crate::lists::toggle_item(t, index, expected, today),
            };
            r.map_err(|_| StoreError::Conflict)
        })
    }

    pub fn archive_list(&self, id: &str) -> Result<(), StoreError> {
        self.edit_list(id, |t| Ok(crate::lists::archive_done(t)))
    }

    pub fn update_list_item(
        &self,
        id: &str,
        index: usize,
        expected: (&str, Option<NaiveDate>),
        replacement: (&str, Option<NaiveDate>),
    ) -> Result<(), StoreError> {
        let text = replacement.0.trim();
        if text.is_empty() || text.contains(['\r', '\n']) {
            return Err(StoreError::Invalid("Enter item text on one line.".into()));
        }
        let (_, due, done) = crate::lists::split_annotations(text);
        if text != expected.0 && (due.is_some() || done.is_some()) {
            return Err(StoreError::Invalid("Use the Due date field for dates.".into()));
        }
        self.edit_list(id, |source| {
            crate::lists::update_item(source, index, expected, (text, replacement.1)).map_err(|_| StoreError::Conflict)
        })
    }

    /// Move the entire list to the trash without changing its contents.
    pub fn delete_list(&self, id: &str) -> Result<(), StoreError> {
        let _guard = self.lists_lock.lock().unwrap_or_else(PoisonError::into_inner);
        let path = self.list_path(id)?;
        let trash = self.root.join(".trash").join("lists");
        fs::create_dir_all(&trash)?;
        let stamp = chrono::Local::now().format("%Y%m%d%H%M%S%9f");
        let mut name = trash.join(format!("{id}-{stamp}.md"));
        let mut suffix = 2;
        while name.exists() {
            name = trash.join(format!("{id}-{stamp}-{suffix}.md"));
            suffix += 1;
        }
        fs::rename(path, name)?;
        Ok(())
    }

    /// Path of an existing item, or `NotFound` for unknown/invalid ids.
    fn item_path(&self, id: &str) -> Result<PathBuf, StoreError> {
        if !is_valid_id(id) {
            return Err(StoreError::NotFound);
        }
        let p = self.recurring_dir().join(format!("{id}.md"));
        if p.is_file() { Ok(p) } else { Err(StoreError::NotFound) }
    }

    fn edit(&self, id: &str, f: impl FnOnce(String) -> String) -> Result<(), StoreError> {
        let p = self.item_path(id)?;
        let text = fs::read_to_string(&p)?;
        write_atomic(&p, &f(text))?;
        Ok(())
    }

    /// Mark done on `on`, for the occurrence currently due. Returns what
    /// undo needs to restore.
    pub fn complete(&self, id: &str, on: NaiveDate) -> Result<Undo, StoreError> {
        let p = self.item_path(id)?;
        let item = load_recurring(&p).map_err(StoreError::Invalid)?;
        let current_due = crate::index::evaluate_item(&item, on).due;
        let text = fs::read_to_string(&p)?;
        let mut text = frontmatter::set_field(&text, "last_done", &on.to_string());
        if let Some(due) = current_due {
            text = frontmatter::set_field(&text, "done_through", &due.to_string());
        }
        let text = frontmatter::remove_field(&text, "snooze_until");
        write_atomic(&p, &text)?;
        self.append_log(&serde_json::json!({
            "date": on.to_string(),
            "id": item.id,
            "title": item.title,
            "kind": item.kind.as_str(),
            "for_due": current_due.map(|d| d.to_string()),
            "prev_last_done": item.last_done.map(|d| d.to_string()),
        }), on)?;
        Ok(Undo { last_done: item.last_done, done_through: item.done_through })
    }

    fn append_log(&self, entry: &serde_json::Value, on: NaiveDate) -> io::Result<()> {
        use std::io::Write;
        let dir = self.root.join("log");
        fs::create_dir_all(&dir)?;
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(format!("{}.jsonl", on.format("%Y-%m"))))?;
        writeln!(f, "{entry}")
    }

    /// Restore the completion fields saved by [`Store::complete`].
    pub fn undo_complete(&self, id: &str, prev: &Undo) -> Result<(), StoreError> {
        self.edit(id, |t| {
            let t = match prev.last_done {
                Some(d) => frontmatter::set_field(&t, "last_done", &d.to_string()),
                None => frontmatter::remove_field(&t, "last_done"),
            };
            match prev.done_through {
                Some(d) => frontmatter::set_field(&t, "done_through", &d.to_string()),
                None => frontmatter::remove_field(&t, "done_through"),
            }
        })
    }

    pub fn snooze(&self, id: &str, until: NaiveDate) -> Result<(), StoreError> {
        self.edit(id, |t| frontmatter::set_field(&t, "snooze_until", &until.to_string()))
    }

    /// Create a new item file. Returns its id.
    pub fn create(&self, new: &NewRecurring) -> Result<String, StoreError> {
        validate(new)?;
        fs::create_dir_all(self.recurring_dir())?;
        let base = slugify(&new.title);
        let mut id = base.clone();
        let mut n = 2;
        while self.recurring_dir().join(format!("{id}.md")).exists() {
            id = format!("{base}-{n}");
            n += 1;
        }
        let mut text = String::from("---\n");
        text += &format!("title: {}\n", frontmatter::yaml_str(new.title.trim()));
        text += &format!("category: {}\n", frontmatter::yaml_str(category_or_default(&new.category)));
        text += &format!("kind: {}\n", new.kind.as_str());
        text += &format!("schedule: {}\n", new.schedule.trim());
        text += &format!("target: {}\n", new.target);
        if let Some(lead) = new.lead {
            text += &format!("lead: {lead}\n");
        }
        if let Some(amount) = new.amount {
            text += &format!("amount: {amount}\n");
        }
        if let Some(link) = new.link.as_deref().filter(|l| !l.trim().is_empty()) {
            text += &format!("link: {}\n", frontmatter::yaml_str(link.trim()));
        }
        text += "---\n";
        text += &normalize_notes(&new.notes, "\n");
        write_atomic(&self.recurring_dir().join(format!("{id}.md")), &text)?;
        Ok(id)
    }

    /// Update an item's editable fields; unknown keys and history survive.
    pub fn update(&self, id: &str, new: &NewRecurring) -> Result<(), StoreError> {
        validate(new)?;
        self.edit(id, |t| {
            use frontmatter::{remove_field, set_field, yaml_str};
            let mut t = set_field(&t, "title", &yaml_str(new.title.trim()));
            t = set_field(&t, "category", &yaml_str(category_or_default(&new.category)));
            t = set_field(&t, "kind", new.kind.as_str());
            t = set_field(&t, "schedule", new.schedule.trim());
            t = set_field(&t, "target", &new.target.to_string());
            t = match new.lead {
                Some(l) => set_field(&t, "lead", &l.to_string()),
                None => remove_field(&t, "lead"),
            };
            t = match new.amount {
                Some(a) => set_field(&t, "amount", &a.to_string()),
                None => remove_field(&t, "amount"),
            };
            t = match new.link.as_deref().filter(|l| !l.trim().is_empty()) {
                Some(l) => set_field(&t, "link", &yaml_str(l.trim())),
                None => remove_field(&t, "link"),
            };
            let nl = if t.contains("\r\n") { "\r\n" } else { "\n" };
            frontmatter::set_body(&t, &normalize_notes(&new.notes, nl))
        })
    }

    /// Move the item's file into `.trash/`.
    pub fn delete(&self, id: &str) -> Result<(), StoreError> {
        let p = self.item_path(id)?;
        let trash = self.root.join(".trash");
        fs::create_dir_all(&trash)?;
        let stamp = chrono::Local::now().format("%Y%m%d%H%M%S");
        fs::rename(&p, trash.join(format!("{id}-{stamp}.md")))?;
        Ok(())
    }
}

/// Completion fields before a check-off, for undo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Undo {
    pub last_done: Option<NaiveDate>,
    pub done_through: Option<NaiveDate>,
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("not found")]
    NotFound,
    #[error("the file changed since the page loaded; refresh and try again")]
    Conflict,
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

fn category_or_default(c: &str) -> &str {
    if c.trim().is_empty() { "General" } else { c.trim() }
}

fn validate(new: &NewRecurring) -> Result<(), StoreError> {
    if new.title.trim().is_empty() {
        return Err(StoreError::Invalid("title is required".into()));
    }
    new.schedule.parse::<Schedule>().map_err(|e| StoreError::Invalid(format!("schedule: {e}")))?;
    if new.lead.is_some_and(|l| l > 365) {
        return Err(StoreError::Invalid("lead must be 0-365 days".into()));
    }
    if new.target.abs() > 60 {
        return Err(StoreError::Invalid("target must be between -60 and 60 days".into()));
    }
    Ok(())
}

/// Normalize line endings to `nl` and end non-empty notes with a newline.
fn normalize_notes(notes: &str, nl: &str) -> String {
    let unified = notes.replace("\r\n", "\n");
    let trimmed = unified.trim_end_matches('\n');
    if trimmed.trim().is_empty() {
        return String::new();
    }
    format!("{trimmed}\n").replace('\n', nl)
}

/// File-name slug for a title: lowercase, `-` separated, ≤60 chars.
pub fn slugify(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars().flat_map(|c| c.to_lowercase()) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let mut s: String = out.trim_end_matches('-').chars().take(60).collect();
    while s.ends_with('-') {
        s.pop();
    }
    if s.is_empty() { "item".into() } else { s }
}

/// `.md` files directly in `root/dir`, sorted. Anything else there (other
/// extensions, subfolders) is reported as a problem rather than ignored.
fn scan_md(root: &Path, dir: &str, errors: &mut Vec<LoadError>) -> Vec<(String, PathBuf)> {
    let mut paths: Vec<PathBuf> = match fs::read_dir(root.join(dir)) {
        Ok(rd) => rd.filter_map(|e| e.ok()).map(|e| e.path()).collect(),
        Err(_) => Vec::new(),
    };
    paths.sort();
    let mut out = Vec::new();
    for path in paths {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // Atlas temp files and hidden files are not the owner's data.
        if name.starts_with('.') || name.ends_with(".tmp") {
            continue;
        }
        let rel_path = format!("{dir}/{name}");
        if path.is_dir() {
            let message = format!("subfolders are not read; move the .md files directly into {dir}/");
            errors.push(LoadError { rel_path, message });
        } else if !path.extension().is_some_and(|x| x.eq_ignore_ascii_case("md")) {
            errors.push(LoadError { rel_path, message: "not loaded: only .md files are read".into() });
        } else {
            out.push((rel_path, path));
        }
    }
    out
}

fn load_list(path: &Path) -> Result<crate::lists::List, String> {
    let id = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    if !is_valid_id(&id) {
        return Err("file name must use only lowercase letters, digits and '-'".into());
    }
    let text = fs::read_to_string(path).map_err(|e| format!("can't read file: {e}"))?;
    crate::lists::parse_list(&id, &text)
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
        done_through: raw.done_through,
        snooze_until: raw.snooze_until,
        amount: raw.amount,
        link: raw.link.filter(|l| !l.trim().is_empty()),
        icon: raw.icon.filter(|i| !i.trim().is_empty()),
        body: body.to_string(),
        id,
    })
}

/// Write via a temp file in the same directory, then rename over the target.
pub fn write_atomic(path: &Path, contents: &str) -> io::Result<()> {
    write_atomic_bytes(path, contents.as_bytes())
}

pub(crate) fn write_atomic_bytes(path: &Path, contents: &[u8]) -> io::Result<()> {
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
    fn skipped_files_are_reported_not_hidden() {
        let (t, s) = setup();
        put(&t, "recurring/notes.txt", "x");
        put(&t, "recurring/water.md.txt", "x");
        put(&t, "recurring/sub/x.md", "---
schedule: monthly 1
---
");
        put(&t, "recurring/ok.md", "---
schedule: monthly 1
---
");
        put(&t, "recurring/Upper.MD", "---
schedule: monthly 1
---
");
        put(&t, "recurring/leftover.md.tmp", "x");
        let snap = s.load_all();
        assert_eq!(snap.recurring.len(), 1);
        let mut paths: Vec<_> = snap.errors.iter().map(|e| e.rel_path.as_str()).collect();
        paths.sort();
        assert_eq!(paths, ["recurring/Upper.MD", "recurring/notes.txt", "recurring/sub", "recurring/water.md.txt"]);
        assert!(snap.errors.iter().any(|e| e.rel_path == "recurring/sub" && e.message.contains("subfolder")));
        assert!(snap.errors.iter().any(|e| e.rel_path == "recurring/notes.txt" && e.message.contains(".md")));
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

    fn electric(t: &tempfile::TempDir) {
        put(
            t,
            "recurring/electric.md",
            "---\ntitle: Electric\ncategory: Bills\nschedule: monthly 10\ntarget: 9\nlast_done: 2026-11-01\nsnooze_until: 2026-12-20\naccount: 1234\n---\nacct ends 42\n",
        );
    }

    fn read(t: &tempfile::TempDir, rel: &str) -> String {
        fs::read_to_string(t.path().join(rel)).unwrap()
    }

    fn water() -> NewRecurring {
        NewRecurring {
            title: "Water bill".into(),
            category: "Bills".into(),
            kind: Kind::Task,
            schedule: "monthly 20".into(),
            target: 0,
            lead: None,
            amount: Some(45.0),
            link: None,
            notes: String::new(),
        }
    }

    #[test]
    fn complete_sets_date_clears_snooze_and_logs() {
        let (t, s) = setup();
        electric(&t);
        let prev = s.complete("electric", d(2026, 12, 1)).unwrap();
        assert_eq!(prev, Undo { last_done: Some(d(2026, 11, 1)), done_through: None });
        let txt = read(&t, "recurring/electric.md");
        assert!(txt.contains("last_done: 2026-12-01"), "{txt}");
        assert!(txt.contains("done_through: 2026-12-10"), "{txt}");
        assert!(!txt.contains("snooze_until"));
        assert!(txt.ends_with("acct ends 42\n"));
        let log = read(&t, "log/2026-12.jsonl");
        let v: serde_json::Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
        assert_eq!(v["date"], "2026-12-01");
        assert_eq!(v["id"], "electric");
        assert_eq!(v["title"], "Electric");
        assert_eq!(v["kind"], "task");
        assert_eq!(v["prev_last_done"], "2026-11-01");
    }

    #[test]
    fn undo_restores_previous_or_removes() {
        let (t, s) = setup();
        electric(&t);
        let prev = s.complete("electric", d(2026, 12, 1)).unwrap();
        s.undo_complete("electric", &prev).unwrap();
        let it = &s.load_all().recurring[0];
        assert_eq!((it.last_done, it.done_through), (Some(d(2026, 11, 1)), None));

        put(&t, "recurring/fresh.md", "---\nschedule: monthly 1\ndone_through: 2026-11-01\n---\n");
        let prev = s.complete("fresh", d(2026, 12, 1)).unwrap();
        assert_eq!(prev, Undo { last_done: None, done_through: Some(d(2026, 11, 1)) });
        let log = read(&t, "log/2026-12.jsonl");
        let v: serde_json::Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
        assert!(v["prev_last_done"].is_null());
        s.undo_complete("fresh", &prev).unwrap();
        let txt = read(&t, "recurring/fresh.md");
        assert!(!txt.contains("last_done"));
        assert!(txt.contains("done_through: 2026-11-01"));
    }

    #[test]
    fn completing_early_counts_for_the_current_occurrence() {
        let (t, s) = setup();
        electric(&t);
        // Nov 20: electric is Upcoming (Dec 10 bill, window opens Nov 24).
        s.complete("electric", d(2026, 11, 20)).unwrap();
        assert!(read(&t, "recurring/electric.md").contains("done_through: 2026-12-10"));
        let item = &s.load_all().recurring[0];
        let ev = crate::index::evaluate_item(item, d(2026, 11, 21));
        assert_eq!((ev.status, ev.due), (crate::urgency::Status::Done, Some(d(2027, 1, 10))));
    }

    #[test]
    fn snooze_sets_field() {
        let (t, s) = setup();
        electric(&t);
        s.snooze("electric", d(2027, 1, 5)).unwrap();
        assert!(read(&t, "recurring/electric.md").contains("snooze_until: 2027-01-05"));
    }

    #[test]
    fn create_slugs_and_dedupes() {
        let (t, s) = setup();
        assert_eq!(s.create(&water()).unwrap(), "water-bill");
        assert_eq!(s.create(&water()).unwrap(), "water-bill-2");
        let it = s.load_all().recurring.into_iter().find(|i| i.id == "water-bill").unwrap();
        assert_eq!((it.title.as_str(), it.amount, it.category.as_str()), ("Water bill", Some(45.0), "Bills"));
        assert!(read(&t, "recurring/water-bill.md").starts_with("---\ntitle: \"Water bill\"\ncategory: \"Bills\"\nkind: task\nschedule: monthly 20\ntarget: 0\namount: 45\n---\n"));
    }

    #[test]
    fn create_title_with_special_chars_roundtrips() {
        let (_t, s) = setup();
        let mut n = water();
        n.title = "Pay: \"HOA\" dues".into();
        let id = s.create(&n).unwrap();
        assert_eq!(id, "pay-hoa-dues");
        assert_eq!(s.load_all().recurring[0].title, "Pay: \"HOA\" dues");
    }

    #[test]
    fn create_rejects_invalid_input() {
        let (t, s) = setup();
        let mut n = water();
        n.schedule = "sometimes".into();
        assert!(matches!(s.create(&n), Err(StoreError::Invalid(_))));
        let mut n = water();
        n.title = "  ".into();
        assert!(matches!(s.create(&n), Err(StoreError::Invalid(_))));
        let mut n = water();
        n.lead = Some(400);
        assert!(matches!(s.create(&n), Err(StoreError::Invalid(_))));
        let mut n = water();
        n.target = 61;
        assert!(matches!(s.create(&n), Err(StoreError::Invalid(_))));
        assert_eq!(fs::read_dir(t.path().join("recurring")).unwrap().count(), 0);
    }

    #[test]
    fn update_preserves_unknown_keys_and_replaces_body() {
        let (t, s) = setup();
        electric(&t);
        let mut n = water();
        n.title = "Electric (Ameren)".into();
        n.schedule = "monthly 10".into();
        n.target = 9;
        n.amount = None;
        n.notes = "new notes\n".into();
        s.update("electric", &n).unwrap();
        let txt = read(&t, "recurring/electric.md");
        assert!(txt.contains("account: 1234"));
        assert!(txt.contains("last_done: 2026-11-01"));
        assert!(!txt.contains("amount"));
        assert!(txt.ends_with("---\nnew notes\n"));
        assert_eq!(s.load_all().recurring[0].title, "Electric (Ameren)");
    }

    #[test]
    fn delete_moves_to_trash() {
        let (t, s) = setup();
        electric(&t);
        s.delete("electric").unwrap();
        assert!(!t.path().join("recurring/electric.md").exists());
        let trashed: Vec<_> = fs::read_dir(t.path().join(".trash")).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(trashed.len(), 1);
        assert!(trashed[0].to_string_lossy().starts_with("electric-"));
    }

    #[test]
    fn unknown_or_invalid_id_is_not_found() {
        let (t, s) = setup();
        put(&t, "README.md", "x");
        assert!(matches!(s.complete("nope", d(2026, 1, 1)), Err(StoreError::NotFound)));
        assert!(matches!(s.complete("../README", d(2026, 1, 1)), Err(StoreError::NotFound)));
        assert!(matches!(s.delete("../README"), Err(StoreError::NotFound)));
    }

    #[test]
    fn slugify_cases() {
        assert_eq!(slugify("Pay: Mortgage!!"), "pay-mortgage");
        assert_eq!(slugify("???"), "item");
        assert_eq!(slugify(&"x".repeat(100)).len(), 60);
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

#[cfg(test)]
mod list_tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn setup() -> (tempfile::TempDir, Store) {
        let t = tempfile::tempdir().unwrap();
        let s = Store::new(t.path().to_path_buf());
        s.ensure_layout().unwrap();
        (t, s)
    }

    #[test]
    fn lists_load_sorted_with_problems() {
        let (t, s) = setup();
        fs::write(t.path().join("lists/zeta.md"), "---\ntitle: Zeta\n---\n- [ ] z\n").unwrap();
        fs::write(t.path().join("lists/alpha.md"), "---\ntitle: Alpha\norder: 5\n---\n").unwrap();
        fs::write(t.path().join("lists/first.md"), "---\ntitle: First\norder: 1\n---\n").unwrap();
        fs::write(t.path().join("lists/bad.md"), "---\ntitle: [oops\n---\n").unwrap();
        fs::write(t.path().join("lists/x.txt"), "x").unwrap();
        let snap = s.load_all();
        let titles: Vec<_> = snap.lists.iter().map(|l| l.title.as_str()).collect();
        assert_eq!(titles, ["First", "Alpha", "Zeta"]);
        let probs: Vec<_> = snap.errors.iter().map(|e| e.rel_path.as_str()).collect();
        assert_eq!(probs, ["lists/bad.md", "lists/x.txt"]);
    }

    #[test]
    fn create_add_toggle_archive_roundtrip() {
        let (t, s) = setup();
        let id = s.create_list("Paternity Leave").unwrap();
        assert_eq!(id, "paternity-leave");
        assert_eq!(s.create_list("Paternity Leave").unwrap(), "paternity-leave-2");
        s.add_to_list(&id, "Assemble crib").unwrap();
        s.add_to_list(&id, "Freezer meals (due 2026-12-15)").unwrap();
        s.toggle_list_item(&id, 0, "Assemble crib", None, d(2026, 12, 1)).unwrap();
        let l = s.load_all().lists.into_iter().find(|l| l.id == id).unwrap();
        assert_eq!((l.items[0].done, l.items[1].due), (true, Some(d(2026, 12, 15))));
        s.archive_list(&id).unwrap();
        let txt = fs::read_to_string(t.path().join("lists/paternity-leave.md")).unwrap();
        assert!(txt.ends_with("## Done\n- [x] Assemble crib (done 2026-12-01)\n"), "{txt}");
    }

    #[test]
    fn list_errors() {
        let (_t, s) = setup();
        assert!(matches!(s.add_to_list("nope", "x"), Err(StoreError::NotFound)));
        assert!(matches!(s.add_to_list("../README", "x"), Err(StoreError::NotFound)));
        let id = s.create_list("A").unwrap();
        assert!(matches!(s.add_to_list(&id, "  "), Err(StoreError::Invalid(_))));
        s.add_to_list(&id, "one").unwrap();
        assert!(matches!(s.toggle_list_item(&id, 0, "two", None, d(2026, 1, 1)), Err(StoreError::Conflict)));
        assert!(matches!(s.create_list(" "), Err(StoreError::Invalid(_))));
    }

    #[test]
    fn add_event_never_overwrites_an_unreadable_calendar() {
        let (t, s) = setup();
        let p = t.path().join("calendar/2026.md");
        fs::write(&p, b"- 2026-12-03 | Caf\xe9 night\n").unwrap();
        let e = crate::events::NewEvent { date: d(2026, 12, 5), time: None, title: "New".into() };
        assert!(s.add_event(&e).is_err());
        assert_eq!(fs::read(&p).unwrap(), b"- 2026-12-03 | Caf\xe9 night\n");
    }

    #[test]
    fn inbox_created_once() {
        let (t, s) = setup();
        assert_eq!(s.ensure_inbox().unwrap(), "inbox");
        s.add_to_list("inbox", "thing").unwrap();
        s.ensure_inbox().unwrap();
        assert!(fs::read_to_string(t.path().join("lists/inbox.md")).unwrap().contains("- [ ] thing"));
    }
}

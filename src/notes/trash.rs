use super::*;
use serde::Serialize;
use std::io::ErrorKind;

const INFO: &str = "entry.json";
const ITEM: &str = "item";

#[derive(Serialize, Deserialize)]
pub struct TrashEntry {
    pub id: String,
    pub title: String,
    pub path: String,
    pub section: bool,
}

fn unlinked(path: &Path, expected: &Path) -> Result<(), NoteError> {
    match path.canonicalize() {
        Ok(actual) if actual == expected => Ok(()),
        Ok(_) => Err(NoteError::Invalid("Linked trash entries are unsupported.".into())),
        Err(error) if error.kind() == ErrorKind::NotFound => Err(NoteError::NotFound),
        Err(error) => Err(error.into()),
    }
}

fn trash_root(root: &Path, create: bool) -> Result<PathBuf, NoteError> {
    let canonical = root.canonicalize()?;
    let mut path = root.to_path_buf();
    let mut expected = canonical;
    for part in [".trash", "notes"] {
        path.push(part);
        expected.push(part);
        match unlinked(&path, &expected) {
            Err(NoteError::NotFound) if create => fs::create_dir(&path)?,
            result => result?,
        }
    }
    Ok(path)
}

fn valid_entry_id(id: &str) -> bool {
    id.strip_prefix("note-").is_some_and(|digits| !digits.is_empty() && digits.len() <= 24 && digits.bytes().all(|b| b.is_ascii_digit()))
}

fn entry(trash: &Path, id: &str) -> Result<(PathBuf, TrashEntry), NoteError> {
    if !valid_entry_id(id) {
        return Err(NoteError::NotFound);
    }
    let dir = trash.join(id);
    let expected = trash.canonicalize()?.join(id);
    unlinked(&dir, &expected)?;
    unlinked(&dir.join(ITEM), &expected.join(ITEM))?;
    unlinked(&dir.join(INFO), &expected.join(INFO))?;
    let metadata: TrashEntry = serde_json::from_str(&fs::read_to_string(dir.join(INFO))?)
        .map_err(|error| NoteError::Invalid(error.to_string()))?;
    if metadata.id != id {
        return Err(NoteError::Invalid("Invalid trash entry.".into()));
    }
    Ok((dir, metadata))
}

pub fn trash_entries(root: &Path) -> Result<Vec<TrashEntry>, NoteError> {
    let trash = match trash_root(root, false) {
        Ok(path) => path,
        Err(NoteError::NotFound) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut entries = Vec::new();
    for dir in fs::read_dir(&trash)? {
        let id = dir?.file_name().to_string_lossy().into_owned();
        if valid_entry_id(&id) {
            match entry(&trash, &id) {
                Ok((_, metadata)) => entries.push(metadata),
                // A metadata-only directory may be left if initially moving
                // the item failed, or if it was already restored.
                Err(NoteError::NotFound) => {}
                Err(error) => return Err(error),
            }
        }
    }
    entries.sort_by(|a, b| b.id.cmp(&a.id));
    Ok(entries)
}

fn original_path(root: &Path, path: &str, section: bool) -> Result<PathBuf, NoteError> {
    if section {
        if path.is_empty() || path == GENERAL_SECTIONS {
            return Err(NoteError::Invalid("This section cannot be moved to Trash.".into()));
        }
        workspace::folder_path(root, path)
    } else if valid_note_path(path) && !path.eq_ignore_ascii_case(INBOX) {
        checked_path(root, path)
    } else {
        Err(NoteError::NotFound)
    }
}

pub fn trash_note(root: &Path, path: &str, expected_id: Option<&str>, section: bool) -> Result<(), NoteError> {
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    let source = original_path(root, path, section)?;
    let title = if section {
        if !source.is_dir() {
            return Err(NoteError::NotFound);
        }
        folder_label(path)
    } else {
        let text = read_note(root, path)?;
        let page = parse_note(path, &text, None).map_err(NoteError::Invalid)?;
        if expected_id != Some(page.id.as_str()) {
            return Err(NoteError::Conflict);
        }
        page.title
    };
    let trash = trash_root(root, true)?;
    let stamp = chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default();
    let id = format!("note-{stamp}");
    let dir = trash.join(&id);
    fs::create_dir(&dir)?;
    let metadata = TrashEntry { id, title, path: path.into(), section };
    let text = serde_json::to_string(&metadata).map_err(|error| NoteError::Invalid(error.to_string()))?;
    write_atomic(&dir.join(INFO), &text)?;
    fs::rename(source, dir.join(ITEM))?;
    Ok(())
}

pub fn restore_note(root: &Path, id: &str) -> Result<(), NoteError> {
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    let (dir, metadata) = entry(&trash_root(root, false)?, id)?;
    let target = original_path(root, &metadata.path, metadata.section)?;
    if target.exists() {
        return Err(NoteError::Invalid("An item already uses that name in the original location.".into()));
    }
    if !target.parent().is_some_and(Path::is_dir) {
        return Err(NoteError::Invalid("Restore the original section first.".into()));
    }
    fs::rename(dir.join(ITEM), target)?;
    clean_entry(&dir)
}

pub fn purge_note(root: &Path, id: &str) -> Result<(), NoteError> {
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    let (dir, metadata) = entry(&trash_root(root, false)?, id)?;
    if metadata.section {
        fs::remove_dir_all(dir.join(ITEM))?;
    } else {
        fs::remove_file(dir.join(ITEM))?;
    }
    clean_entry(&dir)
}

fn clean_entry(dir: &Path) -> Result<(), NoteError> {
    fs::remove_file(dir.join(INFO))?;
    fs::remove_dir(dir)?;
    Ok(())
}

//! File-side operations for the optional phone Notes sync.

use super::*;
use serde::Serialize;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(crate) struct Content {
    pub title: String,
    pub body: String,
    pub folder: String,
}

impl Content {
    pub fn fingerprint(&self) -> String {
        text_hash(&format!(
            "{:?}\n{:?}\n{}",
            self.folder, self.title, self.body
        ))
    }
}

#[derive(Debug)]
pub(crate) struct LocalNote {
    pub id: String,
    path: String,
    base: String,
    pub content: Content,
}

fn project(path: &str, text: &str) -> Result<LocalNote, NoteError> {
    let note = parse_note(path, text, None).map_err(NoteError::Invalid)?;
    let title = editor_title(text, &note.title).trim().to_owned();
    let body = frontmatter::split(text).1.replace("\r\n", "\n");
    Ok(LocalNote {
        id: note.id,
        path: path.into(),
        base: autosave_revision(path, text),
        content: Content {
            title,
            body,
            folder: note.folder,
        },
    })
}

pub(crate) fn snapshot(root: &Path) -> Result<Vec<LocalNote>, NoteError> {
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    scan_notes(root)
        .0
        .into_iter()
        .filter(|note| !note.path.eq_ignore_ascii_case(INBOX))
        .map(|note| project(&note.path, &read_note(root, &note.path)?))
        .collect()
}

/// Apply a remote edit only if the desktop editor hasn't changed this snapshot.
pub(crate) fn apply(
    root: &Path,
    local: &LocalNote,
    content: &Content,
) -> Result<Content, NoteError> {
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    let current = read_note(root, &local.path)?;
    if autosave_revision(&local.path, &current) != local.base {
        return Err(NoteError::Conflict);
    }
    let mut updated = current.clone();
    if local.content.body != content.body {
        updated = replace_note_body(&updated, &content.body);
    }
    if local.content.title != content.title {
        updated = frontmatter::set_field(&updated, "title", &frontmatter::yaml_str(&content.title));
    }
    let applied = project(&local.path, &updated)?.content;
    if updated != current {
        write_atomic(&checked_path(root, &local.path)?, &updated)?;
    }
    Ok(applied)
}

/// Materialize a new phone note or conflict copy without replacing an existing file.
pub(crate) fn import(root: &Path, id: &str, content: &Content) -> Result<Content, NoteError> {
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(existing) = scan_notes(root).0.into_iter().find(|note| note.id == id) {
        return Ok(project(&existing.path, &read_note(root, &existing.path)?)?.content);
    }
    let folder = if workspace::folder_path(root, &content.folder).is_ok_and(|path| path.is_dir()) {
        content.folder.as_str()
    } else {
        ""
    };
    let name = clean_title(&content.title)
        .chars()
        .take(80)
        .collect::<String>();
    let path = vacant_page_path(root, folder, if name.is_empty() { UNTITLED } else { &name })?;
    let text = format!(
        "---\natlas_id: {}\ntitle: {}\n---\n{}",
        frontmatter::yaml_str(id),
        frontmatter::yaml_str(&content.title),
        content.body
    );
    let note = project(&path, &text)?;
    write_atomic(&checked_path(root, &path)?, &text)?;
    Ok(note.content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_edits_preserve_metadata_and_refuse_newer_desktop_edits() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join("notes")).unwrap();
        let note = root.join("notes/Meeting.md");
        fs::write(
            &note,
            "---\natlas_id: abcdef0123456789\ntitle: Meeting\ntags: [work]\n---\nOriginal",
        )
        .unwrap();
        let local = snapshot(root).unwrap().remove(0);
        let remote = Content {
            body: "Phone edit".into(),
            ..local.content.clone()
        };
        assert_eq!(apply(root, &local, &remote).unwrap(), remote);
        let text = fs::read_to_string(&note).unwrap();
        assert!(text.contains("tags: [work]") && text.ends_with("Phone edit"));
        let stale = Content {
            body: "Stale".into(),
            ..remote
        };
        assert_eq!(apply(root, &local, &stale), Err(NoteError::Conflict));
        assert_eq!(fs::read_to_string(&note).unwrap(), text);
    }

    #[test]
    fn imports_are_idempotent_and_leave_existing_notes_alone() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join("notes")).unwrap();
        let existing = root.join("notes/Meeting.md");
        fs::write(&existing, "# Meeting\nDesktop").unwrap();
        let note = Content {
            title: "Meeting".into(),
            body: "Phone".into(),
            folder: "../elsewhere".into(),
        };
        let id = "0123456789abcdef0123456789abcdef";
        assert!(import(root, id, &note).unwrap().folder.is_empty());
        assert_eq!(snapshot(root).unwrap().len(), 2);
        import(root, id, &note).unwrap();
        assert_eq!(snapshot(root).unwrap().len(), 2);
        assert_eq!(fs::read_to_string(existing).unwrap(), "# Meeting\nDesktop");
    }
}

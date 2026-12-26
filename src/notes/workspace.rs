use super::*;

pub(super) const ORDER: &str = ".order.json";

pub fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(parent, _)| parent)
}

pub fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub fn folder_label(path: &str) -> String {
    path.strip_prefix(GENERAL_SECTIONS).and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(path).replace('/', " / ")
}

fn child(parent: &str, name: &str) -> String {
    if parent.is_empty() { name.into() } else { format!("{parent}/{name}") }
}

pub(super) fn folder_path(root: &Path, folder: &str) -> Result<PathBuf, NoteError> {
    if !valid_folder(folder) {
        return Err(NoteError::Invalid("Enter a valid folder, up to five levels deep.".into()));
    }
    checked_path(root, folder)
}

pub struct Directory {
    pub sections: Vec<String>,
    pub pages: Vec<String>,
}

pub fn directory(root: &Path, folder: &str) -> Result<Directory, NoteError> {
    let dir = folder_path(root, folder)?;
    let mut sections = Vec::new();
    let mut pages = Vec::new();
    match fs::read_dir(&dir) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().into_owned();
                let rel = child(folder, &name);
                if redirected(&entry) {
                    continue;
                }
                let kind = entry.file_type()?;
                if kind.is_dir() && rel != GENERAL_SECTIONS && valid_folder(&rel) {
                    sections.push(rel);
                } else if kind.is_file() && valid_note_path(&rel) && !rel.eq_ignore_ascii_case(INBOX) {
                    pages.push(rel);
                }
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && (folder.is_empty() || folder == GENERAL_SECTIONS) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err(NoteError::NotFound),
        Err(error) => return Err(error.into()),
    }
    let order: Vec<String> = match fs::read_to_string(checked_path(root, &child(folder, ORDER))?) {
        Ok(text) => serde_json::from_str(&text).map_err(|error| NoteError::Invalid(format!("Invalid order for {folder}: {error}")))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error.into()),
    };
    for paths in [&mut sections, &mut pages] {
        paths.sort_by_cached_key(|path| {
            let name = basename(path);
            (order.iter().position(|entry| entry == name).unwrap_or(usize::MAX), name.to_lowercase(), name.to_string())
        });
    }
    Ok(Directory { sections, pages })
}

pub fn create_section(root: &Path, name: &str) -> Result<String, NoteError> {
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    if !valid_segment(name) {
        return Err(NoteError::Invalid("Enter a folder name without slashes or leading dots.".into()));
    }
    let folder = child(GENERAL_SECTIONS, name);
    let path = folder_path(root, &folder)?;
    fs::create_dir_all(folder_path(root, GENERAL_SECTIONS)?)?;
    if let Err(error) = fs::create_dir(path) {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            return Err(NoteError::Invalid("That name is already in use here.".into()));
        }
        return Err(error.into());
    }
    Ok(folder)
}

pub fn reorder(root: &Path, path: &str, neighbor: &str, earlier: bool, section: bool) -> Result<(), NoteError> {
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    let folder = parent(path);
    let mut entries = directory(root, folder)?;
    let chosen = if section { &mut entries.sections } else { &mut entries.pages };
    let pair = if earlier { [neighbor, path] } else { [path, neighbor] };
    let i = chosen.windows(2).position(|items| items == pair).ok_or(NoteError::Conflict)?;
    chosen.swap(i, i + 1);
    save_order(root, folder, &entries)
}

fn save_order(root: &Path, folder: &str, entries: &Directory) -> Result<(), NoteError> {
    let order: Vec<_> = entries.sections.iter().chain(&entries.pages).map(|path| basename(path)).collect();
    let text = serde_json::to_string_pretty(&order).map_err(|error| NoteError::Invalid(error.to_string()))?;
    write_atomic(&checked_path(root, &child(folder, ORDER))?, &text)?;
    Ok(())
}

/// Place a page beside an existing page or at the end of a notebook or section.
pub fn place_page(root: &Path, path: &str, id: &str, folder: &str, anchor: Option<(&str, bool)>) -> Result<bool, NoteError> {
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    if path.eq_ignore_ascii_case(INBOX) || page_id(root, path)? != id {
        return Err(NoteError::Conflict);
    }
    let mut entries = directory(root, folder)?;
    let moved = parent(path) != folder;
    let target = if moved {
        let name = basename(path).trim_end_matches(".md");
        vacant_page_path(root, folder, name)?
    } else {
        entries.pages.retain(|page| page != path);
        path.into()
    };
    let index = match anchor {
        Some((neighbor, after)) => entries.pages.iter().position(|page| page == neighbor)
            .map(|index| index + usize::from(after)).ok_or(NoteError::Conflict)?,
        None => entries.pages.len(),
    };
    entries.pages.insert(index, target.clone());
    let from = checked_path(root, path)?;
    let to = checked_path(root, &target)?;
    if moved {
        stamp_page(root, path)?;
        fs::rename(&from, &to)?;
    }
    if let Err(error) = save_order(root, folder, &entries) {
        if moved {
            fs::rename(to, from)?;
        }
        return Err(error);
    }
    Ok(moved)
}

fn stamp_page(root: &Path, rel: &str) -> Result<(), NoteError> {
    let text = read_note(root, rel)?;
    let Ok(note) = parse_note(rel, &text, None) else { return Ok(()) };
    if note.id != text_hash(rel) {
        return Ok(());
    }
    let stamped = frontmatter::set_field(&text, "atlas_id", &frontmatter::yaml_str(&note.id));
    parse_note(rel, &stamped, None).map_err(NoteError::Invalid)?;
    if stamped != text {
        write_atomic(&checked_path(root, rel)?, &stamped)?;
    }
    Ok(())
}

pub fn move_page(root: &Path, rel: &str, folder: &str, title: &str, base: &str) -> Result<String, NoteError> {
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    if rel.eq_ignore_ascii_case(INBOX) {
        return Err(NoteError::Invalid("The Quick Notes inbox has a fixed location.".into()));
    }
    let text = read_note(root, rel)?;
    if text_hash(&text) != base {
        return Err(NoteError::Conflict);
    }
    let note = parse_note(rel, &text, None).map_err(NoteError::Invalid)?;
    let title = title.trim();
    let name = clean_title(title);
    if name.is_empty() || title.contains(['\r', '\n']) {
        return Err(NoteError::Invalid("Enter a page title on one line.".into()));
    }
    if !folder_path(root, folder)?.is_dir() {
        return Err(NoteError::NotFound);
    }
    let target = if title == note.title {
        child(folder, basename(rel))
    } else {
        child(folder, &format!("{name}.md"))
    };
    if !valid_note_path(&target) || target.eq_ignore_ascii_case(INBOX) {
        return Err(NoteError::Invalid("That page name is reserved or unsupported.".into()));
    }
    let from = checked_path(root, rel)?;
    let to = checked_path(root, &target)?;
    if from != to && to.exists() {
        return Err(NoteError::Invalid("A page with that name already exists there.".into()));
    }
    if title != note.title {
        let updated = frontmatter::set_field(&text, "title", &frontmatter::yaml_str(title));
        parse_note(rel, &updated, None).map_err(NoteError::Invalid)?;
    }
    if from != to {
        stamp_page(root, rel)?;
        fs::rename(&from, &to)?;
    }
    if title != note.title {
        // Use the display title without rewriting headings in the page body.
        let current = read_note(root, &target)?;
        if let Err(error) = write_atomic(&to, &frontmatter::set_field(&current, "title", &frontmatter::yaml_str(title))) {
            if from != to {
                fs::rename(&to, &from)?;
            }
            return Err(error.into());
        }
    }
    Ok(note.id)
}

pub fn rename_section(root: &Path, folder: &str, name: &str) -> Result<String, NoteError> {
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    if folder.is_empty() || folder == GENERAL_SECTIONS || !valid_segment(name) {
        return Err(NoteError::Invalid("Enter a valid section name.".into()));
    }
    let from = folder_path(root, folder)?;
    if !from.is_dir() {
        return Err(NoteError::NotFound);
    }
    let next = child(parent(folder), name);
    let to = folder_path(root, &next)?;
    if from == to {
        return Ok(next);
    }
    if to.exists() {
        return Err(NoteError::Invalid("That section name is already in use here.".into()));
    }
    let prefix = format!("{folder}/");
    let (notes, problems) = scan_notes(root);
    if problems.iter().any(|problem| problem.rel_path.starts_with(&format!("notes/{prefix}"))) {
        return Err(NoteError::Invalid("This section contains unreadable entries.".into()));
    }
    for note in notes.iter().filter(|note| note.path.starts_with(&prefix)) {
        stamp_page(root, &note.path)?;
    }
    fs::rename(from, to)?;
    Ok(next)
}

pub const SUBPAGE_DEPTH: usize = 2;

/// Pages retain their place in the section's order within each sibling group.
pub fn page_outline(pages: &[&NoteRef]) -> Vec<(usize, Option<String>, usize)> {
    use std::collections::HashMap;
    let by_id: HashMap<_, _> = pages.iter().enumerate().map(|(index, page)| (page.id.as_str(), index)).collect();
    let mut children = vec![Vec::new(); pages.len()];
    let mut roots = Vec::new();
    for (index, page) in pages.iter().enumerate() {
        match page.parent_id.as_deref().and_then(|parent| by_id.get(parent)).copied() {
            Some(parent) if parent != index => children[parent].push(index),
            _ => roots.push(index),
        }
    }
    fn walk(index: usize, parent: Option<String>, depth: usize, pages: &[&NoteRef],
        children: &[Vec<usize>], visited: &mut [bool], outline: &mut Vec<(usize, Option<String>, usize)>) {
        if std::mem::replace(&mut visited[index], true) {
            return;
        }
        outline.push((index, parent, depth));
        if depth < SUBPAGE_DEPTH {
            for &child in &children[index] {
                walk(child, Some(pages[index].id.clone()), depth + 1, pages, children, visited, outline);
            }
        }
    }
    let mut visited = vec![false; pages.len()];
    let mut outline = Vec::with_capacity(pages.len());
    for index in roots.into_iter().chain(0..pages.len()) {
        walk(index, None, 0, pages, &children, &mut visited, &mut outline);
    }
    outline
}

pub fn set_page_parent(root: &Path, path: &str, id: &str, new_parent: Option<&str>) -> Result<(), NoteError> {
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    let text = read_note(root, path)?;
    let note = parse_note(path, &text, None).map_err(NoteError::Invalid)?;
    if note.id != id || path.eq_ignore_ascii_case(INBOX) {
        return Err(NoteError::Conflict);
    }
    let updated = if let Some(new_parent) = new_parent {
        let (notes, _) = scan_notes(root);
        let mut parents: std::collections::HashMap<_, _> = notes.iter()
            .filter(|page| page.folder == note.folder && !page.path.eq_ignore_ascii_case(INBOX))
            .map(|page| (page.id.as_str(), page.parent_id.as_deref())).collect();
        if !parents.contains_key(new_parent) {
            return Err(NoteError::Invalid("Choose a parent page in the same section.".into()));
        }
        parents.insert(id, Some(new_parent));
        for key in parents.keys() {
            let mut next = parents[key];
            for _ in 0..SUBPAGE_DEPTH {
                next = next.and_then(|id| parents.get(id).copied().flatten());
            }
            if next.is_some_and(|id| parents.contains_key(id)) {
                return Err(NoteError::Invalid("Subpages can be nested up to two levels, and a page cannot be its own ancestor.".into()));
            }
        }
        frontmatter::set_field(&text, "atlas_parent", &frontmatter::yaml_str(new_parent))
    } else {
        frontmatter::remove_field(&text, "atlas_parent")
    };
    let parsed = parse_note(path, &updated, None).map_err(NoteError::Invalid)?;
    if parsed.parent_id.as_deref() != new_parent {
        return Err(NoteError::Invalid("The parent could not be saved in this page's metadata.".into()));
    }
    if text != updated {
        write_atomic(&checked_path(root, path)?, &updated)?;
    }
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct QuickNote {
    pub line: usize,
    pub text: String,
    pub date: NaiveDate,
}

fn capture_entries(text: &str) -> impl Iterator<Item = QuickNote> + '_ {
    let (_, body) = frontmatter::split(text);
    let prefix_lines = text[..text.len() - body.len()].bytes().filter(|byte| *byte == b'\n').count();
    body.lines().enumerate().filter_map(move |(i, line)| {
        let (date, content) = line.strip_prefix("- ")?.split_once(" — ")?;
        Some(QuickNote { line: prefix_lines + i, text: content.into(), date: date.parse().ok()? })
    })
}

pub fn quick_notes(root: &Path) -> (String, Vec<QuickNote>) {
    let Ok(text) = read_note(root, INBOX) else { return (String::new(), Vec::new()) };
    let mut entries: Vec<_> = capture_entries(&text).collect();
    entries.reverse();
    (text_hash(&text), entries)
}

pub fn file_capture(root: &Path, line: usize, base: &str, folder: &str, title: &str) -> Result<String, NoteError> {
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    let current = read_note(root, INBOX)?;
    if text_hash(&current) != base {
        return Err(NoteError::Conflict);
    }
    let entry = capture_entries(&current).find(|entry| entry.line == line).ok_or(NoteError::NotFound)?;
    if !folder_path(root, folder)?.is_dir() {
        return Err(NoteError::NotFound);
    }
    let inbox = checked_path(root, INBOX)?;
    let page = create_page(root, folder, title, &format!("{}\n", entry.text), Some(entry.date))?;
    let remaining: String = current.split_inclusive('\n').enumerate().filter(|(i, _)| *i != line).map(|(_, line)| line).collect();
    let remaining = if current.starts_with('\u{feff}') && !remaining.starts_with('\u{feff}') {
        format!("\u{feff}{remaining}")
    } else {
        remaining
    };
    if let Err(error) = write_atomic(&inbox, &remaining) {
        fs::remove_file(checked_path(root, &page)?)?;
        return Err(error.into());
    }
    Ok(page)
}

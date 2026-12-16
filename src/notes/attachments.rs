use super::*;
use std::io::{ErrorKind, Read};
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) const MAX_ATTACHMENT_SIZE: usize = 25 * 1024 * 1024;
const ATTACHMENTS: &str = "attachments";

pub(crate) fn valid_attachment_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 1024 &&
        !matches!(name, "." | "..") && !name.contains(['/', '\\']) &&
        !name.chars().any(char::is_control)
}

fn attachment_directory(root: &Path, create: bool) -> Result<PathBuf, NoteError> {
    let expected = root.canonicalize()?.join(ATTACHMENTS);
    let directory = root.join(ATTACHMENTS);
    if create {
        match fs::create_dir(&directory) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
    }
    checked_attachment_path(&directory, &expected)?;
    Ok(directory)
}

fn checked_attachment_path(path: &Path, expected: &Path) -> Result<(), NoteError> {
    match path.canonicalize() {
        Ok(resolved) if resolved == expected => Ok(()),
        Ok(_) => Err(NoteError::Invalid("Linked attachments are unsupported.".into())),
        Err(error) if error.kind() == ErrorKind::NotFound => Err(NoteError::NotFound),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn save_attachment(root: &Path, page: &str, page_id: &str, bytes: &[u8]) -> Result<String, NoteError> {
    if page.eq_ignore_ascii_case(INBOX) {
        return Err(NoteError::Invalid("Open a Notes page to attach files.".into()));
    }
    if bytes.len() > MAX_ATTACHMENT_SIZE {
        return Err(NoteError::Invalid("Attachments can be up to 25 MiB each.".into()));
    }
    let _guard = EDITS.lock().unwrap_or_else(PoisonError::into_inner);
    if super::page_id(root, page)? != page_id {
        return Err(NoteError::Conflict);
    }
    let directory = attachment_directory(root, true)?;
    let exists = |path: &Path| match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(NoteError::from(error)),
    };
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    loop {
        let nanos = chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default();
        let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
        let id = format!("{nanos:016x}{sequence:016x}");
        let path = directory.join(&id);
        // A new identifier must never replace an attached file or reuse a
        // temporary path left by an interrupted write.
        if !exists(&path)? && !exists(&path.with_extension(".tmp"))? {
            crate::store::write_atomic_bytes(&path, bytes)?;
            return Ok(id);
        }
    }
}

pub(crate) fn load_attachment(root: &Path, id: &str) -> Result<Vec<u8>, NoteError> {
    if id.len() != 32 || !id.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)) {
        return Err(NoteError::NotFound);
    }
    let directory = attachment_directory(root, false)?;
    let path = directory.join(id);
    checked_attachment_path(&path, &directory.canonicalize()?.join(id))?;
    if !path.is_file() {
        return Err(NoteError::NotFound);
    }
    let mut bytes = Vec::new();
    fs::File::open(&path)?.take((MAX_ATTACHMENT_SIZE + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_ATTACHMENT_SIZE {
        return Err(NoteError::Invalid("This attachment exceeds 25 MiB.".into()));
    }
    Ok(bytes)
}

// Only recognize passive raster formats for inline rendering. Everything
// else is served as a download, regardless of its extension or upload type.
pub(crate) fn attachment_image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else {
        None
    }
}

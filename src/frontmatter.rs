//! Line-preserving YAML front matter editing.
//!
//! Files look like `---\n<yaml>\n---\n<body>`. Edits touch only the lines they
//! change, so comments, unknown keys, ordering, and line endings survive.

const BOM: char = '\u{feff}';

struct Fm {
    /// Byte offset where the YAML starts (after the opening `---` line).
    yaml_start: usize,
    /// Byte offset where the closing `---` line starts.
    yaml_end: usize,
    /// Byte offset where the body starts.
    body_start: usize,
}

fn strip_bom(text: &str) -> (&str, &str) {
    match text.strip_prefix(BOM) {
        Some(rest) => (&text[..BOM.len_utf8()], rest),
        None => ("", text),
    }
}

fn locate(text: &str) -> Option<Fm> {
    let yaml_start = if text.starts_with("---\n") {
        4
    } else if text.starts_with("---\r\n") {
        5
    } else {
        return None;
    };
    let mut pos = yaml_start;
    while pos < text.len() {
        let line_end = text[pos..].find('\n').map(|i| pos + i + 1).unwrap_or(text.len());
        let line = text[pos..line_end].trim_end_matches(['\n', '\r']);
        if line == "---" {
            return Some(Fm { yaml_start, yaml_end: pos, body_start: line_end });
        }
        pos = line_end;
    }
    None
}

fn eol(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

fn is_key_line(line: &str, key: &str) -> bool {
    line.strip_prefix(key).is_some_and(|rest| rest.starts_with(':'))
}

/// Split into `(front matter YAML, body)`. Strips a leading UTF-8 BOM.
pub fn split(text: &str) -> (Option<&str>, &str) {
    let (_, text) = strip_bom(text);
    match locate(text) {
        Some(fm) => (Some(&text[fm.yaml_start..fm.yaml_end]), &text[fm.body_start..]),
        None => (None, text),
    }
}

/// Iterate YAML lines as (start, end-including-newline) byte ranges.
fn lines(text: &str, fm: &Fm) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut pos = fm.yaml_start;
    while pos < fm.yaml_end {
        let end = text[pos..fm.yaml_end].find('\n').map(|i| pos + i + 1).unwrap_or(fm.yaml_end);
        out.push((pos, end));
        pos = end;
    }
    out
}

/// Set top-level `key: value` (value is written verbatim; quote with
/// [`yaml_str`] when needed). Replaces the existing line or inserts one.
pub fn set_field(text: &str, key: &str, value: &str) -> String {
    let (bom, body) = strip_bom(text);
    let nl = eol(body);
    let Some(fm) = locate(body) else {
        return format!("{bom}---{nl}{key}: {value}{nl}---{nl}{body}");
    };
    for (start, end) in lines(body, &fm) {
        if is_key_line(&body[start..end], key) {
            let ending = &body[start..end][body[start..end].trim_end_matches(['\n', '\r']).len()..];
            return format!("{bom}{}{key}: {value}{ending}{}", &body[..start], &body[end..]);
        }
    }
    format!("{bom}{}{key}: {value}{nl}{}", &body[..fm.yaml_end], &body[fm.yaml_end..])
}

/// Remove top-level `key` from the front matter, if present.
pub fn remove_field(text: &str, key: &str) -> String {
    let (bom, body) = strip_bom(text);
    let Some(fm) = locate(body) else { return text.to_string() };
    for (start, end) in lines(body, &fm) {
        if is_key_line(&body[start..end], key) {
            return format!("{bom}{}{}", &body[..start], &body[end..]);
        }
    }
    text.to_string()
}

/// Replace everything after the front matter with `new_body`.
pub fn set_body(text: &str, new_body: &str) -> String {
    let (bom, body) = strip_bom(text);
    match locate(body) {
        Some(fm) => format!("{bom}{}{new_body}", &body[..fm.body_start]),
        None => format!("{bom}{new_body}"),
    }
}

/// A double-quoted YAML string literal.
pub fn yaml_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_basic_and_none() {
        assert_eq!(split("---\na: 1\n---\nbody\n"), (Some("a: 1\n"), "body\n"));
        assert_eq!(split("just text"), (None, "just text"));
        assert_eq!(split("---\nunclosed\n"), (None, "---\nunclosed\n"));
    }

    #[test]
    fn split_crlf_and_bom() {
        assert_eq!(split("\u{feff}---\r\na: 1\r\n---\r\nbody"), (Some("a: 1\r\n"), "body"));
    }

    #[test]
    fn set_field_replaces_only_that_line() {
        let src = "---\ntitle: X\n# keep me\nlast_done: 2026-11-01\naccount: 99\n---\nnotes\n";
        assert_eq!(
            set_field(src, "last_done", "2026-12-01"),
            "---\ntitle: X\n# keep me\nlast_done: 2026-12-01\naccount: 99\n---\nnotes\n"
        );
    }

    #[test]
    fn set_field_inserts_and_preserves_crlf() {
        assert_eq!(set_field("---\r\ntitle: X\r\n---\r\nb", "lead", "3"), "---\r\ntitle: X\r\nlead: 3\r\n---\r\nb");
    }

    #[test]
    fn set_field_creates_block() {
        assert_eq!(set_field("body", "a", "1"), "---\na: 1\n---\nbody");
    }

    #[test]
    fn set_field_ignores_nested_keys_and_body() {
        let src = "---\nmeta:\n  last_done: x\n---\nlast_done: in body\n";
        assert_eq!(
            set_field(src, "last_done", "y"),
            "---\nmeta:\n  last_done: x\nlast_done: y\n---\nlast_done: in body\n"
        );
    }

    #[test]
    fn set_field_does_not_match_key_prefix() {
        let src = "---\nlast_done_note: keep\n---\n";
        assert_eq!(set_field(src, "last_done", "y"), "---\nlast_done_note: keep\nlast_done: y\n---\n");
    }

    #[test]
    fn remove_field_works() {
        assert_eq!(remove_field("---\na: 1\nb: 2\n---\nx", "a"), "---\nb: 2\n---\nx");
        assert_eq!(remove_field("---\nb: 2\n---\nx", "a"), "---\nb: 2\n---\nx");
        assert_eq!(remove_field("no front", "a"), "no front");
    }

    #[test]
    fn set_body_replaces_body_keeps_front() {
        assert_eq!(set_body("---\na: 1\n---\nold\n", "new\n"), "---\na: 1\n---\nnew\n");
        assert_eq!(set_body("old", "new"), "new");
    }

    #[test]
    fn yaml_str_roundtrips() {
        let raw = "Pay: \"mortgage\" \\ now\nline2";
        let v: serde_yaml_ng::Value = serde_yaml_ng::from_str(&format!("t: {}", yaml_str(raw))).unwrap();
        assert_eq!(v["t"].as_str().unwrap(), raw);
    }
}

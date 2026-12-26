//! Checklists: one Markdown file per category in `data/lists/`.
//!
//! ```markdown
//! ---
//! title: Paternity Leave
//! color: violet
//! pinned: true
//! ---
//! - [ ] Assemble crib
//! - [ ] Freezer meals (due 2026-12-15)
//! - [x] Install car seat (done 2026-11-20)
//!
//! ## Done
//! - [x] Archived item (done 2026-10-01)
//! ```

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::frontmatter;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ListItem {
    /// Position among all checklist lines in the file (0-based).
    pub index: usize,
    pub text: String,
    pub done: bool,
    pub due: Option<NaiveDate>,
    pub done_on: Option<NaiveDate>,
    /// Below the `## Done` heading.
    pub archived: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct List {
    pub id: String,
    pub title: String,
    pub color: Option<String>,
    pub icon: Option<String>,
    pub pinned: bool,
    pub order: Option<i32>,
    pub items: Vec<ListItem>,
}

impl List {
    pub fn open(&self) -> impl Iterator<Item = &ListItem> {
        self.items.iter().filter(|i| !i.done && !i.archived)
    }

    /// Checked items not yet archived.
    pub fn done_count(&self) -> usize {
        self.items.iter().filter(|i| i.done && !i.archived).count()
    }

    pub fn overdue(&self, today: NaiveDate) -> usize {
        self.overdue_items(today).count()
    }

    pub fn overdue_items(&self, today: NaiveDate) -> impl Iterator<Item = &ListItem> {
        self.open().filter(move |i| i.due.is_some_and(|d| d < today))
    }
}

#[derive(Debug, Default, Deserialize)]
struct RawList {
    title: Option<String>,
    color: Option<String>,
    icon: Option<String>,
    pinned: Option<bool>,
    order: Option<i32>,
}

/// A parsed checklist line: (done, text-with-annotations).
pub(crate) fn checklist_line(line: &str) -> Option<(bool, &str)> {
    let t = line.trim_start().trim_end_matches(['\r', '\n']);
    let rest = t.strip_prefix("- [").or_else(|| t.strip_prefix("* ["))?;
    let mut chars = rest.chars();
    let mark = chars.next()?;
    let after = chars.as_str().strip_prefix("] ").or_else(|| (chars.as_str() == "]").then_some(""))?;
    match mark {
        ' ' => Some((false, after)),
        'x' | 'X' => Some((true, after)),
        _ => None,
    }
}

pub(crate) fn is_done_heading(line: &str) -> bool {
    line.trim().eq_ignore_ascii_case("## done")
}

/// `# Title` or `## Section` (levels 1-2) end a `## Done` archive section.
fn is_section_heading(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("# ") || t.starts_with("## ")
}

/// Split trailing `(due …)` / `(done …)` annotations off an item's text.
pub(crate) fn split_annotations(text: &str) -> (String, Option<NaiveDate>, Option<NaiveDate>) {
    let mut text = text.trim_end().to_string();
    let (mut due, mut done) = (None, None);
    for _ in 0..2 {
        let Some(open) = text.rfind(" (") else { break };
        if !text.ends_with(')') {
            break;
        }
        let inner = &text[open + 2..text.len() - 1];
        let parsed = inner
            .split_once(' ')
            .and_then(|(k, v)| NaiveDate::parse_from_str(v.trim(), "%Y-%m-%d").ok().map(|d| (k, d)));
        match parsed {
            Some(("due", d)) if due.is_none() => due = Some(d),
            Some(("done", d)) if done.is_none() => done = Some(d),
            _ => break,
        }
        text.truncate(open);
    }
    (text.trim().to_string(), due, done)
}

pub fn parse_list(id: &str, text: &str) -> Result<List, String> {
    let (yaml, body) = frontmatter::split(text);
    let raw: RawList = match yaml {
        Some(y) if !y.trim().is_empty() => serde_yaml_ng::from_str(y).map_err(|e| format!("front matter: {e}"))?,
        _ => RawList::default(),
    };
    let mut items = Vec::new();
    let mut archived = false;
    for line in body.lines() {
        if is_done_heading(line) {
            archived = true;
            continue;
        }
        if is_section_heading(line) {
            archived = false;
        }
        if let Some((done, rest)) = checklist_line(line) {
            let (text, due, done_on) = split_annotations(rest);
            // Only checked items are archived; an unchecked one under Done is still open.
            items.push(ListItem { index: items.len(), text, done, due, done_on, archived: archived && done });
        }
    }
    Ok(List {
        id: id.to_string(),
        title: raw.title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| id.to_string()),
        color: raw.color.filter(|c| !c.trim().is_empty()),
        icon: raw.icon.filter(|c| !c.trim().is_empty()),
        pinned: raw.pinned.unwrap_or(false),
        order: raw.order,
        items,
    })
}

/// Put previously arranged lists first, preserving the default order for new lists.
pub fn dashboard_order<'a>(lists: &'a [List], order: &[String]) -> Vec<&'a List> {
    let ranks: std::collections::HashMap<_, _> = order.iter().enumerate().map(|(i, id)| (id.as_str(), i)).collect();
    let mut sorted: Vec<_> = lists.iter().collect();
    sorted.sort_by_key(|list| ranks.get(list.id.as_str()).copied().unwrap_or(usize::MAX));
    sorted
}

/// Include pinned and overdue lists, or show all lists when none qualify.
pub fn dashboard_visible<'a>(lists: &'a [&List], today: NaiveDate) -> impl Iterator<Item = &'a List> {
    let qualifies = move |list: &List| list.pinned || list.overdue(today) > 0;
    let show_all = !lists.iter().any(|list| qualifies(list));
    lists.iter().copied().filter(move |list| show_all || qualifies(list))
}

// ---------- Line-preserving edits ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListEditError {
    /// The item at that position isn't the one the caller saw (file changed).
    Conflict,
}

fn eol(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// (front matter prefix, body lines with their endings).
fn split_body(text: &str) -> (&str, Vec<&str>) {
    let (_, body) = frontmatter::split(text);
    let prefix = &text[..text.len() - body.len()];
    (prefix, body.split_inclusive('\n').collect())
}

fn ensure_eol(line: &str, nl: &str) -> String {
    if line.ends_with('\n') { line.to_string() } else { format!("{line}{nl}") }
}

/// Add an open item after the last open (non-archived) item.
pub fn add_item(text: &str, item: &str) -> String {
    let nl = eol(text);
    let (prefix, lines) = split_body(text);
    let flat = item.replace("\r\n", " ").replace(['\r', '\n'], " ");
    let new_line = format!("- [ ] {}{nl}", flat.trim());
    let heading = lines.iter().position(|l| is_done_heading(l));
    let last_open = lines[..heading.unwrap_or(lines.len())]
        .iter()
        .rposition(|l| checklist_line(l).is_some());
    let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    match (last_open, heading) {
        (Some(i), _) => {
            out[i] = ensure_eol(&out[i], nl);
            out.insert(i + 1, new_line);
        }
        (None, Some(h)) => out.insert(h, new_line),
        (None, None) => {
            if let Some(last) = out.last_mut() {
                *last = ensure_eol(last, nl);
            }
            out.push(new_line);
        }
    }
    format!("{prefix}{}", out.concat())
}

/// Check or uncheck the item at `index`, which must have text `expected`.
pub fn toggle_item(text: &str, index: usize, expected: &str, today: NaiveDate) -> Result<String, ListEditError> {
    edit_item(text, index, expected, None, today)
}

/// Set the item at `index` (text `expected`) to checked/unchecked. Asking for
/// the state it already has changes nothing, so a stale page can't flip it back.
pub fn set_item(text: &str, index: usize, expected: &str, done: bool, today: NaiveDate) -> Result<String, ListEditError> {
    edit_item(text, index, expected, Some(done), today)
}

/// Change the text and deadline without changing the checkbox or completion date.
pub fn update_item(
    source: &str,
    index: usize,
    expected: (&str, Option<NaiveDate>),
    replacement: (&str, Option<NaiveDate>),
) -> Result<String, ListEditError> {
    let (prefix, mut lines) = split_body(source);
    let (position, line, rest) = lines
        .iter()
        .enumerate()
        .filter_map(|(i, &line)| checklist_line(line).map(|(_, rest)| (i, line, rest)))
        .nth(index)
        .ok_or(ListEditError::Conflict)?;
    let (text, due, done_on) = split_annotations(rest);
    if (text.as_str(), due) != expected {
        return Err(ListEditError::Conflict);
    }
    if expected == replacement {
        return Ok(source.to_string());
    }
    let (text, due) = replacement;
    let content = if due == expected.1 && !expected.0.is_empty() {
        // Keep existing annotations verbatim for text-only edits.
        format!("{text}{}", &rest.trim_start()[expected.0.len()..])
    } else {
        let mut new = text.to_string();
        if let Some(date) = due {
            new.push_str(&format!(" (due {date})"));
        }
        if let Some(date) = done_on {
            new.push_str(&format!(" (done {date})"));
        }
        new
    };
    let lead = &line[..line.find('[').ok_or(ListEditError::Conflict)? + 3];
    let ending = &line[line.trim_end_matches(['\r', '\n']).len()..];
    let updated = format!("{lead} {content}{ending}");
    lines[position] = &updated;
    Ok(format!("{prefix}{}", lines.concat()))
}

fn edit_item(text: &str, index: usize, expected: &str, want: Option<bool>, today: NaiveDate) -> Result<String, ListEditError> {
    let (prefix, lines) = split_body(text);
    let mut seen = 0;
    let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    for (i, line) in lines.iter().enumerate() {
        let Some((done, rest)) = checklist_line(line) else { continue };
        if seen != index {
            seen += 1;
            continue;
        }
        let (item_text, due, _) = split_annotations(rest);
        if item_text != expected.trim() {
            return Err(ListEditError::Conflict);
        }
        if want == Some(done) {
            return Ok(text.to_string());
        }
        let bracket = line.find('[').ok_or(ListEditError::Conflict)?;
        let lead = &line[..bracket];
        let ending = &line[line.trim_end_matches(['\r', '\n']).len()..];
        let mut content = item_text;
        if let Some(d) = due {
            content.push_str(&format!(" (due {d})"));
        }
        let mark = if done {
            ' '
        } else {
            content.push_str(&format!(" (done {today})"));
            'x'
        };
        out[i] = format!("{lead}[{mark}] {content}{ending}");
        return Ok(format!("{prefix}{}", out.concat()));
    }
    Err(ListEditError::Conflict)
}

/// Move checked, not-yet-archived items under the `## Done` heading.
pub fn archive_done(text: &str) -> String {
    let nl = eol(text);
    let (prefix, lines) = split_body(text);
    let heading = lines.iter().position(|l| is_done_heading(l));
    let end = heading.unwrap_or(lines.len());
    let mut moved = Vec::new();
    let mut kept = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if i < end && checklist_line(line).is_some_and(|(done, _)| done) {
            moved.push(ensure_eol(line, nl));
        } else {
            kept.push(line.to_string());
        }
    }
    if moved.is_empty() {
        return text.to_string();
    }
    match kept.iter().position(|l| is_done_heading(l)) {
        Some(h) => {
            kept[h] = ensure_eol(&kept[h], nl);
            for (k, line) in moved.into_iter().enumerate() {
                kept.insert(h + 1 + k, line);
            }
        }
        None => {
            if let Some(last) = kept.last_mut() {
                *last = ensure_eol(last, nl);
            }
            if !kept.is_empty() {
                kept.push(nl.to_string());
            }
            kept.push(format!("## Done{nl}"));
            kept.extend(moved);
        }
    }
    format!("{prefix}{}", kept.concat())
}

/// A new, pinned, empty list file.
pub fn new_list_file(title: &str) -> String {
    format!("---\ntitle: {}\npinned: true\n---\n", frontmatter::yaml_str(title.trim()))
}

// ---------- Quick add ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickAdd {
    /// The list to add to; `None` means the inbox.
    pub list_id: Option<String>,
    pub text: String,
}

fn prefix_matches(list: &List, p: &str) -> (bool, bool) {
    let title = list.title.to_lowercase();
    let exact = list.id == crate::store::slugify(p) || title == p;
    let partial = title.starts_with(p) || title.split_whitespace().any(|w| w.starts_with(p));
    (exact, partial)
}

/// `"paternity: buy diapers"` → the Paternity Leave list, text "buy diapers".
/// Anything without a recognizable list prefix stays whole and goes to the inbox.
pub fn route_quick(input: &str, lists: &[List]) -> QuickAdd {
    let whole = QuickAdd { list_id: None, text: input.trim().to_string() };
    let Some((prefix, rest)) = input.split_once(':') else { return whole };
    let p = prefix.trim().to_lowercase();
    let rest = rest.trim();
    if p.chars().count() < 2 || rest.is_empty() {
        return whole;
    }
    let exact = lists.iter().find(|l| prefix_matches(l, &p).0);
    let partial = || lists.iter().find(|l| prefix_matches(l, &p).1);
    match exact.or_else(partial) {
        Some(l) => QuickAdd { list_id: Some(l.id.clone()), text: rest.to_string() },
        None => whole,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    const PAT: &str = "---\ntitle: Paternity Leave\ncolor: violet\npinned: true\n---\nSome notes.\n\n- [ ] Assemble crib\n- [ ] Freezer meals (due 2026-12-15)\n- [x] Install car seat (done 2026-11-20)\n* [X] Pack hospital bag\n\n## Done\n- [x] Tour hospital (done 2026-10-01)\n";

    #[test]
    fn parses_items_annotations_and_archive() {
        let l = parse_list("paternity-leave", PAT).unwrap();
        assert_eq!((l.title.as_str(), l.color.as_deref(), l.pinned), ("Paternity Leave", Some("violet"), true));
        let got: Vec<_> = l.items.iter().map(|i| (i.index, i.text.as_str(), i.done, i.due, i.done_on, i.archived)).collect();
        assert_eq!(got, [
            (0, "Assemble crib", false, None, None, false),
            (1, "Freezer meals", false, Some(d(2026, 12, 15)), None, false),
            (2, "Install car seat", true, None, Some(d(2026, 11, 20)), false),
            (3, "Pack hospital bag", true, None, None, false),
            (4, "Tour hospital", true, None, Some(d(2026, 10, 1)), true),
        ]);
        assert_eq!((l.open().count(), l.done_count()), (2, 2));
        assert_eq!(l.overdue(d(2026, 12, 16)), 1);
        assert_eq!(l.overdue(d(2026, 12, 15)), 0);
    }

    #[test]
    fn crlf_bom_and_defaults() {
        let l = parse_list("misc", "\u{feff}- [ ] one\r\n- [x] two\r\n").unwrap();
        assert_eq!((l.title.as_str(), l.pinned, l.items.len()), ("misc", false, 2));
        assert_eq!(l.items[0].text, "one");
    }

    #[test]
    fn bad_front_matter_is_error() {
        assert!(parse_list("x", "---\ntitle: [oops\n---\n- [ ] a\n").is_err());
    }

    #[test]
    fn add_item_goes_after_last_open_item() {
        let out = add_item(PAT, "Buy diapers");
        assert!(out.contains("* [X] Pack hospital bag\n- [ ] Buy diapers\n\n## Done\n"), "{out}");
        assert_eq!(add_item("---\ntitle: X\n---\nNotes.", "a"), "---\ntitle: X\n---\nNotes.\n- [ ] a\n");
        assert_eq!(add_item("", "a"), "- [ ] a\n");
        assert_eq!(add_item("## Done\n- [x] old\n", "a"), "- [ ] a\n## Done\n- [x] old\n");
        assert_eq!(add_item("- [ ] one\r\n", "two"), "- [ ] one\r\n- [ ] two\r\n");
        assert_eq!(add_item("- [ ] one", "two"), "- [ ] one\n- [ ] two\n");
    }

    #[test]
    fn toggle_checks_and_unchecks_with_dates() {
        let today = d(2026, 12, 1);
        let out = toggle_item(PAT, 0, "Assemble crib", today).unwrap();
        assert!(out.contains("- [x] Assemble crib (done 2026-12-01)\n"), "{out}");
        let out = toggle_item(PAT, 1, "Freezer meals", today).unwrap();
        assert!(out.contains("- [x] Freezer meals (due 2026-12-15) (done 2026-12-01)\n"), "{out}");
        let back = parse_list("p", &out).unwrap();
        assert_eq!((back.items[1].due, back.items[1].done_on), (Some(d(2026, 12, 15)), Some(today)));
        let out = toggle_item(PAT, 2, "Install car seat", today).unwrap();
        assert!(out.contains("- [ ] Install car seat\n"), "{out}");
        let out = toggle_item(PAT, 3, "Pack hospital bag", today).unwrap();
        assert!(out.contains("* [ ] Pack hospital bag\n"), "{out}");
    }

    #[test]
    fn toggle_refuses_when_file_changed() {
        let today = d(2026, 12, 1);
        assert_eq!(toggle_item(PAT, 0, "Freezer meals", today), Err(ListEditError::Conflict));
        assert_eq!(toggle_item(PAT, 99, "x", today), Err(ListEditError::Conflict));
    }

    #[test]
    fn toggle_keeps_crlf() {
        let out = toggle_item("- [ ] one\r\n- [ ] two\r\n", 1, "two", d(2026, 12, 1)).unwrap();
        assert_eq!(out, "- [ ] one\r\n- [x] two (done 2026-12-01)\r\n");
    }

    #[test]
    fn archive_moves_checked_under_done_heading() {
        let out = archive_done(PAT);
        let l = parse_list("p", &out).unwrap();
        let open: Vec<_> = l.items.iter().filter(|i| !i.archived).map(|i| i.text.as_str()).collect();
        assert_eq!(open, ["Assemble crib", "Freezer meals"]);
        let archived: Vec<_> = l.items.iter().filter(|i| i.archived).map(|i| i.text.as_str()).collect();
        assert_eq!(archived, ["Install car seat", "Pack hospital bag", "Tour hospital"]);
        assert!(out.starts_with("---\ntitle: Paternity Leave\n") && out.contains("Some notes.\n"));
        assert_eq!(archive_done("- [x] a\n- [ ] b\n"), "- [ ] b\n\n## Done\n- [x] a\n");
        assert_eq!(archive_done("- [ ] b\n"), "- [ ] b\n");
    }

    #[test]
    fn new_list_file_roundtrips() {
        let l = parse_list("x", &new_list_file("AI: \"ideas\"")).unwrap();
        assert_eq!((l.title.as_str(), l.pinned, l.items.len()), ("AI: \"ideas\"", true, 0));
    }

    fn sample_lists() -> Vec<List> {
        vec![
            parse_list("paternity-leave", "---\ntitle: Paternity Leave\n---\n").unwrap(),
            parse_list("ai-project-ideas", "---\ntitle: AI Project Ideas\n---\n").unwrap(),
            parse_list("inbox", "---\ntitle: Inbox\n---\n").unwrap(),
        ]
    }

    #[test]
    fn quick_add_routes_by_prefix() {
        let ls = sample_lists();
        let r = |s: &str| {
            let q = route_quick(s, &ls);
            (q.list_id, q.text)
        };
        assert_eq!(r("paternity: buy diapers"), (Some("paternity-leave".into()), "buy diapers".into()));
        assert_eq!(r("AI: try local llm"), (Some("ai-project-ideas".into()), "try local llm".into()));
        assert_eq!(r("ai project ideas: x"), (Some("ai-project-ideas".into()), "x".into()));
        assert_eq!(r("  Paternity Leave :  crib  "), (Some("paternity-leave".into()), "crib".into()));
        assert_eq!(r("inbox: later"), (Some("inbox".into()), "later".into()));
    }

    #[test]
    fn quick_add_without_matching_prefix_keeps_full_text() {
        let ls = sample_lists();
        for s in ["call dr: 3pm", "just a thought", "p: x", "paternity:", "  spaced  "] {
            let q = route_quick(s, &ls);
            assert_eq!((q.list_id, q.text.as_str()), (None, s.trim()), "{s}");
        }
    }

    #[test]
    fn done_section_ends_at_next_heading_and_unchecked_items_stay_open() {
        let l = parse_list("x", "- [ ] a\n## Done\n- [x] old\n- [ ] reopened\n## Later\n- [ ] research strollers\n# Top\n- [x] checked later\n").unwrap();
        let got: Vec<_> = l.items.iter().map(|i| (i.text.as_str(), i.done, i.archived)).collect();
        assert_eq!(got, [
            ("a", false, false),
            ("old", true, true),
            ("reopened", false, false),
            ("research strollers", false, false),
            ("checked later", true, false),
        ]);
        assert_eq!(l.open().count(), 3);
    }

    #[test]
    fn extra_spaces_in_item_text_are_trimmed_and_toggle_works() {
        let text = "- [ ]  Call vet  \n";
        let l = parse_list("x", text).unwrap();
        assert_eq!(l.items[0].text, "Call vet");
        assert!(toggle_item(text, 0, "Call vet", d(2026, 12, 1)).is_ok());
    }

    #[test]
    fn set_item_is_idempotent_for_stale_pages() {
        let today = d(2026, 12, 1);
        // Page showed "Install car seat" as checked; user clicks Uncheck (wants done=false).
        let out = set_item(PAT, 2, "Install car seat", false, today).unwrap();
        assert!(out.contains("- [ ] Install car seat\n"));
        // Clicking again from the same stale page must not re-check it.
        assert_eq!(set_item(&out, 2, "Install car seat", false, today).unwrap(), out);
        // Asking for the state it already has is a no-op.
        assert_eq!(set_item(PAT, 0, "Assemble crib", false, today).unwrap(), PAT);
    }

    #[test]
    fn add_item_flattens_newlines() {
        assert_eq!(add_item("", "a\n## Done\r\nb"), "- [ ] a ## Done b\n");
    }

    #[test]
    fn invalid_due_text_stays_in_text() {
        let l = parse_list("x", "- [ ] call (due someday)\n").unwrap();
        assert_eq!((l.items[0].text.as_str(), l.items[0].due), ("call (due someday)", None));
    }
}

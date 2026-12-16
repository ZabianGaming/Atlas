//! Generated `INDEX.md`: the token-efficient entry point for LLMs.

use std::fmt::Write as _;
use std::io;
use std::path::Path;

use chrono::{Days, NaiveDate};

use crate::model::{LoadError, RecurringItem, Snapshot};
use crate::urgency::{evaluate_history, Evaluation, History, Rules, Status};

pub fn evaluate_item(item: &RecurringItem, today: NaiveDate) -> Evaluation {
    let rules = Rules { schedule: &item.schedule, target: item.target, lead: item.lead };
    let history = History { last_done: item.last_done, done_through: item.done_through, snooze_until: item.snooze_until };
    evaluate_history(&rules, &history, today)
}

/// Problems in otherwise-readable files that depend on today's date.
pub fn date_warnings(snap: &Snapshot, today: NaiveDate) -> Vec<LoadError> {
    snap.recurring
        .iter()
        .filter_map(|i| {
            let d = i.last_done.filter(|d| *d > today)?;
            Some(LoadError {
                rel_path: format!("recurring/{}.md", i.id),
                message: format!("last_done {d} is in the future; ignored until fixed"),
            })
        })
        .collect()
}

/// Load errors plus date warnings, for display.
pub fn all_problems(snap: &Snapshot, today: NaiveDate) -> Vec<LoadError> {
    let mut v = snap.errors.clone();
    v.extend(date_warnings(snap, today));
    v
}

fn opt(d: Option<NaiveDate>) -> String {
    d.map(|d| d.to_string()).unwrap_or_else(|| "—".into())
}

pub fn render_index(snap: &Snapshot, today: NaiveDate) -> String {
    let evals: Vec<(&RecurringItem, Evaluation)> =
        snap.recurring.iter().map(|i| (i, evaluate_item(i, today))).collect();
    let horizon = today.checked_add_days(Days::new(30)).unwrap_or(today);

    let section = |out: &mut String, title: &str, pick: &dyn Fn(&Evaluation) -> bool, line: &dyn Fn(&Evaluation) -> String, overdue: bool| {
        let mut rows: Vec<&(&RecurringItem, Evaluation)> = evals.iter().filter(|(_, e)| pick(e)).collect();
        if overdue {
            rows.sort_by(|a, b| b.1.days_overdue.cmp(&a.1.days_overdue).then_with(|| a.0.title.cmp(&b.0.title)));
        } else {
            rows.sort_by(|a, b| a.1.target_date.cmp(&b.1.target_date).then_with(|| a.0.title.cmp(&b.0.title)));
        }
        let _ = writeln!(out, "## {title} ({})", rows.len());
        for (item, e) in rows {
            let _ = writeln!(out, "- recurring/{}.md — {} ({})", item.id, item.title, line(e));
        }
    };

    let mut out = String::new();
    let _ = writeln!(out, "# Atlas index — generated {today}. Do not edit; regenerated automatically.");
    let _ = writeln!(out, "Schema and file formats: data/README.md");
    let _ = writeln!(out);
    section(&mut out, "Overdue", &|e| e.status == Status::Overdue,
        &|e| format!("due {}, {}d overdue", opt(e.hard_due), e.days_overdue.unwrap_or(0)), true);
    section(&mut out, "Past target", &|e| e.status == Status::Late,
        &|e| format!("target {}, hard due {}", opt(e.target_date), opt(e.hard_due)), false);
    section(&mut out, "Due within 7 days", &|e| matches!(e.status, Status::Today | Status::Soon),
        &|e| {
            if e.hard_due != e.target_date {
                format!("target {}, hard due {}", opt(e.target_date), opt(e.hard_due))
            } else {
                format!("target {}", opt(e.target_date))
            }
        }, false);
    // Snoozed lines need the item's snooze date, which lives on the item.
    {
        let mut rows: Vec<&(&RecurringItem, Evaluation)> =
            evals.iter().filter(|(_, e)| e.status == Status::Snoozed).collect();
        rows.sort_by(|a, b| a.1.target_date.cmp(&b.1.target_date).then_with(|| a.0.title.cmp(&b.0.title)));
        let _ = writeln!(out, "## Snoozed ({})", rows.len());
        for (item, e) in rows {
            let _ = writeln!(out, "- recurring/{}.md — {} (snoozed until {}, hard due {})",
                item.id, item.title, opt(item.snooze_until), opt(e.hard_due));
        }
    }
    section(&mut out, "Upcoming 30 days",
        &|e| e.status == Status::Upcoming && e.target_date.is_some_and(|t| t <= horizon),
        &|e| format!("target {}", opt(e.target_date)), false);
    section(&mut out, "Done this cycle", &|e| e.status == Status::Done,
        &|e| format!("next target {}", opt(e.target_date)), false);
    let _ = writeln!(out, "## Lists ({})", snap.lists.len());
    for l in &snap.lists {
        let overdue = l.overdue(today);
        let extra = if overdue > 0 { format!(", {overdue} overdue") } else { String::new() };
        let _ = writeln!(out, "- lists/{}.md — {}: {} open, {} done{extra}", l.id, l.title, l.open().count(), l.done_count());
    }
    let in_30 = today.checked_add_days(Days::new(30)).unwrap_or(today);
    let soon = crate::store::calendar_between(&snap.events, today, in_30);
    let _ = writeln!(out, "## Events next 30 days ({})", soon.len());
    for occurrence in soon {
        let entry = occurrence.entry;
        let e = &entry.event;
        let time = e.time.map(|t| format!(" {}", t.format("%H:%M"))).unwrap_or_default();
        let done = e.completion(occurrence.date).map(|date| format!(" (done {date})")).unwrap_or_default();
        let _ = writeln!(out, "- calendar/{} — {}{time} {}{done}", entry.source.file, occurrence.date, e.title);
    }
    let _ = writeln!(out, "## Notes ({})", snap.notes.len());
    let _ = writeln!(out, "Note attachment files are stored in attachments/.");
    for n in &snap.notes {
        let _ = writeln!(out, "- notes/{} — {}", n.path, n.title);
    }
    let problems = all_problems(snap, today);
    let _ = writeln!(out, "## Load errors ({})", problems.len());
    for err in &problems {
        let _ = writeln!(out, "- {} — {}", err.rel_path, err.message);
    }
    out
}

/// Write `INDEX.md` only when its content changed. Returns whether it wrote.
pub fn write_index_if_changed(root: &Path, content: &str) -> io::Result<bool> {
    let path = root.join("INDEX.md");
    if std::fs::read_to_string(&path).is_ok_and(|old| old == content) {
        return Ok(false);
    }
    crate::store::write_atomic(&path, content)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::store::Store;
    use chrono::NaiveDate;
    use std::fs;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn fixture() -> (tempfile::TempDir, Snapshot) {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("recurring");
        fs::create_dir_all(&r).unwrap();
        let files = [
            ("statements.md", "---\ntitle: Download bank & credit card statements\ncategory: Finance\nschedule: every 6 months from 2026-06-01\nlead: 14\nlast_done: 2025-12-01\n---\n"),
            ("mortgage.md", "---\ntitle: Mortgage\ncategory: Bills\nschedule: monthly 1\nlast_done: 2026-11-01\n---\n"),
            ("electric.md", "---\ntitle: Electric\ncategory: Bills\nschedule: monthly 10\ntarget: 9\nlast_done: 2026-11-01\n---\n"),
            ("car-payment-verify.md", "---\ntitle: Verify car payment went through\ncategory: Bills\nkind: verify\nschedule: monthly 13\ntarget: -2\nlast_done: 2026-11-15\n---\n"),
        ];
        for (name, text) in files {
            fs::write(r.join(name), text).unwrap();
        }
        let snap = Store::new(t.path().to_path_buf()).load_all();
        assert!(snap.errors.is_empty());
        (t, snap)
    }

    const GOLDEN: &str = "\
# Atlas index — generated 2026-11-25. Do not edit; regenerated automatically.
Schema and file formats: data/README.md

## Overdue (1)
- recurring/statements.md — Download bank & credit card statements (due 2026-06-01, 177d overdue)
## Past target (0)
## Due within 7 days (2)
- recurring/electric.md — Electric (target 2026-12-01, hard due 2026-12-10)
- recurring/mortgage.md — Mortgage (target 2026-12-01)
## Snoozed (0)
## Upcoming 30 days (1)
- recurring/car-payment-verify.md — Verify car payment went through (target 2026-12-15)
## Done this cycle (0)
## Lists (0)
## Events next 30 days (0)
## Notes (0)
Note attachment files are stored in attachments/.
## Load errors (0)
";

    #[test]
    fn render_index_matches_golden() {
        let (_t, snap) = fixture();
        assert_eq!(render_index(&snap, d(2026, 11, 25)), GOLDEN);
    }

    #[test]
    fn render_index_lists_errors_snoozed_late_done() {
        let (_t, mut snap) = fixture();
        snap.errors.push(LoadError { rel_path: "recurring/bad.md".into(), message: "schedule: unknown form".into() });
        // Dec 5: electric past target; snooze mortgage; car verify done.
        for it in snap.recurring.iter_mut() {
            match it.id.as_str() {
                "mortgage" => it.snooze_until = Some(d(2026, 12, 8)),
                "car-payment-verify" => {
                    it.last_done = Some(d(2026, 12, 5));
                    it.done_through = Some(d(2026, 12, 13));
                }
                _ => {}
            }
        }
        let out = render_index(&snap, d(2026, 12, 5));
        assert!(out.contains("## Load errors (1)\n- recurring/bad.md — schedule: unknown form\n"), "{out}");
        assert!(out.contains("## Past target (1)\n- recurring/electric.md — Electric (target 2026-12-01, hard due 2026-12-10)\n"), "{out}");
        assert!(out.contains("## Snoozed (1)\n- recurring/mortgage.md — Mortgage (snoozed until 2026-12-08, hard due 2026-12-01)\n"), "{out}");
        assert!(out.contains("## Done this cycle (1)\n- recurring/car-payment-verify.md — Verify car payment went through (next target 2027-01-15)\n"), "{out}");
    }

    #[test]
    fn future_last_done_is_reported() {
        let (_t, mut snap) = fixture();
        snap.recurring.iter_mut().find(|i| i.id == "electric").unwrap().last_done = Some(d(2027, 11, 1));
        let warnings = date_warnings(&snap, d(2026, 12, 11));
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].rel_path, "recurring/electric.md");
        assert!(warnings[0].message.contains("last_done 2027-11-01 is in the future"), "{}", warnings[0].message);
        let out = render_index(&snap, d(2026, 12, 11));
        assert!(out.contains("## Load errors (1)\n- recurring/electric.md — last_done 2027-11-01 is in the future"), "{out}");
    }

    #[test]
    fn lists_section() {
        let (_t, mut snap) = fixture();
        snap.lists.push(crate::lists::parse_list("pat", "---\ntitle: Paternity\n---\n- [ ] a (due 2026-11-01)\n- [ ] b\n- [x] c\n").unwrap());
        let out = render_index(&snap, d(2026, 11, 25));
        assert!(out.contains("## Lists (1)\n- lists/pat.md — Paternity: 2 open, 1 done, 1 overdue\n"), "{out}");
    }

    #[test]
    fn write_if_changed_skips_identical() {
        let t = tempfile::tempdir().unwrap();
        assert!(write_index_if_changed(t.path(), "a").unwrap());
        let m1 = fs::metadata(t.path().join("INDEX.md")).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(!write_index_if_changed(t.path(), "a").unwrap());
        let m2 = fs::metadata(t.path().join("INDEX.md")).unwrap().modified().unwrap();
        assert_eq!(m1, m2);
        assert!(write_index_if_changed(t.path(), "b").unwrap());
    }
}

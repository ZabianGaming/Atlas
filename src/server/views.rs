//! View models: everything templates need, computed and formatted up front.

/// A circular progress ring (SVG, radius 26).
#[derive(Debug, Clone, PartialEq)]
pub struct Ring {
    pub label: String,
    pub done: usize,
    pub total: usize,
    pub dash: f64,
    pub circumference: f64,
}

impl Ring {
    pub const RADIUS: f64 = 26.0;

    pub fn new(label: impl Into<String>, done: usize, total: usize) -> Ring {
        let circumference = 2.0 * std::f64::consts::PI * Self::RADIUS;
        let dash = if total == 0 { 0.0 } else { circumference * done.min(total) as f64 / total as f64 };
        Ring { label: label.into(), done, total, dash, circumference }
    }

    pub fn complete(&self) -> bool {
        self.total > 0 && self.done >= self.total
    }
}

use std::collections::BTreeMap;

use chrono::{Days, NaiveDate};

use crate::index::evaluate_item;
use crate::model::{Kind, LoadError, RecurringItem, Snapshot};
use crate::urgency::{Evaluation, Status};

/// One obligation as shown on a card or row.
#[derive(Debug, Clone)]
pub struct CardVm {
    pub id: String,
    pub title: String,
    pub category: String,
    pub schedule: String,
    pub status: Status,
    pub status_class: &'static str,
    pub badge: String,
    pub dates_line: String,
    pub is_verify: bool,
    pub amount: Option<String>,
    pub link: Option<String>,
    pub icon: &'static str,
    pub pill_class: &'static str,
    pub edit_url: String,
    pub complete_url: String,
    pub can_snooze: bool,
    target: Option<NaiveDate>,
    days_overdue: i64,
}

impl CardVm {
    /// Icon tile color.
    pub fn tone(&self) -> &'static str {
        match self.pill_class {
            "pill-red" => "red",
            "pill-amber" => "amber",
            "pill-green" => "green",
            _ => "violet",
        }
    }
}

pub struct SnoozePreset {
    pub label: &'static str,
    pub date: String,
}

pub struct DashboardVm {
    pub today_label: String,
    pub rings: Vec<Ring>,
    pub overdue_count: usize,
    pub next_up: Option<String>,
    pub attention: Vec<CardVm>,
    pub upcoming: Vec<CardVm>,
    pub errors: Vec<LoadError>,
    pub snooze_presets: Vec<SnoozePreset>,
    pub snooze_min: String,
    pub bills: Vec<super::panels::BillRow>,
    pub finance: super::panels::FinanceVm,
    pub calendar: super::panels::CalendarVm,
    pub bill_month: String,
    pub seasonal: Vec<super::panels::SeasonalRow>,
    pub glance: Vec<super::panels::GlanceRow>,
    pub lists: Vec<super::listviews::ListCardVm>,
    pub notes: Vec<super::notes_page::NoteRow>,
}

/// `Dec 1`
pub fn short_date(d: NaiveDate) -> String {
    d.format("%b %-d").to_string()
}

/// `Wed, Nov 25, 2026`
pub fn header_date(d: NaiveDate) -> String {
    d.format("%a, %b %-d, %Y").to_string()
}

/// Data the page layout (sidebar + top bar) needs on every page.
pub struct Shell {
    /// Rendered as an out-of-band refresh fragment.
    pub oob: bool,
    pub nav: &'static str,
    pub date_label: String,
    pub overdue: usize,
    pub recurring: usize,
    pub lists_open: usize,
    pub notes: usize,
}

impl Shell {
    pub fn new(nav: &'static str, snap: &Snapshot, today: NaiveDate) -> Shell {
        let overdue = super::panels::overdue_total(snap, today);
        let lists_open = snap.lists.iter().map(|l| l.open().count()).sum();
        Shell { oob: false, nav, date_label: header_date(today), overdue, recurring: snap.recurring.len(), lists_open, notes: snap.notes.len() }
    }
}

/// `$1,850.00`
pub fn money(amount: f64) -> String {
    let fixed = format!("{:.2}", amount.abs());
    let (int, frac) = fixed.split_once('.').unwrap_or((&fixed, "00"));
    let mut grouped = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let sign = if amount < 0.0 { "-" } else { "" };
    format!("{sign}${grouped}.{frac}")
}

fn add_days(d: NaiveDate, n: u64) -> NaiveDate {
    d.checked_add_days(Days::new(n)).unwrap_or(d)
}

pub fn card_for(item: &RecurringItem, e: &Evaluation, today: NaiveDate) -> CardVm {
    let days_to_target = e.days_to_target.unwrap_or(0);
    let badge = match e.status {
        Status::Overdue => format!("OVERDUE {}d", e.days_overdue.unwrap_or(0)),
        Status::Late => {
            let n = e.hard_due.map(|h| (h - today).num_days()).unwrap_or(0);
            format!("PAST TARGET · due in {n}d")
        }
        Status::Today => "TODAY".into(),
        Status::Soon => format!("Due in {days_to_target}d"),
        Status::Snoozed => format!("SNOOZED → {}", item.snooze_until.map(short_date).unwrap_or_default()),
        Status::Upcoming => format!("in {days_to_target}d"),
        Status::Done => "DONE".into(),
    };
    let dates_line = match (e.target_date, e.hard_due) {
        (Some(t), Some(h)) if t != h => format!("target {} · due {}", short_date(t), short_date(h)),
        (Some(t), _) => format!("target {}", short_date(t)),
        _ => "no more occurrences".into(),
    };
    let dates_line = if e.status == Status::Done && e.target_date.is_some() {
        format!("next {dates_line}")
    } else {
        dates_line
    };
    CardVm {
        id: item.id.clone(),
        title: item.title.clone(),
        category: item.category.clone(),
        schedule: item.schedule_raw.clone(),
        status: e.status,
        status_class: match e.status {
            Status::Overdue => "st-overdue",
            Status::Late => "st-late",
            Status::Today => "st-today",
            Status::Soon => "st-soon",
            Status::Snoozed => "st-snoozed",
            Status::Upcoming => "st-upcoming",
            Status::Done => "st-done",
        },
        badge,
        dates_line,
        is_verify: item.kind == Kind::Verify,
        amount: item.amount.map(money),
        link: item.link.clone(),
        icon: super::panels::item_icon(item),
        edit_url: format!("/recurring/{}/edit", item.id),
        complete_url: format!("/recurring/{}/complete", item.id),
        can_snooze: matches!(e.status, Status::Overdue | Status::Late | Status::Today | Status::Soon | Status::Snoozed),
        pill_class: match e.status {
            Status::Overdue | Status::Today => "pill-red",
            Status::Late | Status::Soon => "pill-amber",
            Status::Snoozed => "pill-violet",
            Status::Upcoming => "pill-muted",
            Status::Done => "pill-green",
        },
        target: e.target_date,
        days_overdue: e.days_overdue.unwrap_or(0),
    }
}

fn calendar_card(entry: &crate::store::CalendarEntry, today: NaiveDate) -> CardVm {
    let event = &entry.event;
    let days = (event.date - today).num_days();
    let (status, status_class, pill_class, badge) = if days == 0 {
        (Status::Today, "st-today", "pill-red", "Today".into())
    } else {
        (Status::Soon, "st-soon", "pill-amber", format!("In {days}d"))
    };
    let mut dates_line = short_date(event.date);
    if let Some(time) = event.time {
        dates_line.push_str(&format!(" · {}", time.format("%-I:%M %p")));
    }
    if let Some(location) = &event.location {
        dates_line.push_str(&format!(" · {location}"));
    }
    let source = super::calendar::event_query(&entry.source);
    CardVm {
        id: format!("event-{}-{}", crate::notes::text_hash(&entry.source.file), entry.source.line),
        title: event.title.clone(),
        category: "Calendar".into(),
        schedule: String::new(),
        status,
        status_class,
        badge,
        dates_line,
        is_verify: false,
        amount: None,
        link: None,
        icon: "calendar",
        pill_class,
        edit_url: format!("/calendar/edit?date={}&{source}", event.date),
        complete_url: format!("/calendar/complete?{source}"),
        can_snooze: false,
        target: Some(event.date),
        days_overdue: 0,
    }
}

/// Sort most urgent first: overdue by most days overdue, others by target.
pub fn sort_cards(cards: &mut [CardVm]) {
    cards.sort_by(|a, b| {
        a.status
            .cmp(&b.status)
            .then_with(|| b.days_overdue.cmp(&a.days_overdue))
            .then_with(|| a.target.cmp(&b.target))
            .then_with(|| a.title.cmp(&b.title))
    });
}

/// Pinned notes first, then most recently modified.
pub fn recent_notes(snap: &Snapshot, n: usize) -> Vec<super::notes_page::NoteRow> {
    let mut notes: Vec<&crate::notes::NoteRef> = snap.notes.iter().collect();
    notes.sort_by(|a, b| b.pinned.cmp(&a.pinned).then_with(|| b.modified.cmp(&a.modified)).then_with(|| a.title.cmp(&b.title)));
    notes.into_iter().take(n).map(|x| super::notes_page::note_row(x, "")).collect()
}

pub fn build_dashboard(snap: &Snapshot, today: NaiveDate, calendar: super::panels::CalendarVm) -> DashboardVm {
    let horizon = add_days(today, 30);
    let mut attention = Vec::new();
    let mut upcoming = Vec::new();
    let mut per_cat: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut next: Option<(NaiveDate, &RecurringItem, i64)> = None;

    for item in &snap.recurring {
        let e = evaluate_item(item, today);
        if e.status != Status::Upcoming {
            let entry = per_cat.entry(item.category.as_str()).or_default();
            entry.1 += 1;
            if e.status == Status::Done {
                entry.0 += 1;
            }
        }
        if e.status != Status::Done {
            if let Some(t) = e.target_date {
                if next.as_ref().is_none_or(|(nt, ni, _)| t < *nt || (t == *nt && item.title < ni.title)) {
                    next = Some((t, item, e.days_to_target.unwrap_or(0)));
                }
            }
        }
        let card = card_for(item, &e, today);
        match e.status {
            Status::Overdue | Status::Late | Status::Today | Status::Soon | Status::Snoozed => attention.push(card),
            Status::Upcoming if e.target_date.is_some_and(|t| t <= horizon) => upcoming.push(card),
            _ => {}
        }
    }
    attention.extend(snap.events.iter()
        .filter(|entry| entry.event.done_on.is_none() && entry.event.in_reminder_window(today))
        .map(|entry| calendar_card(entry, today)));
    sort_cards(&mut attention);
    sort_cards(&mut upcoming);

    let next_up = next.map(|(_, item, n)| {
        let when = match n {
            0 => "today".to_string(),
            n if n < 0 => format!("{}d late", -n),
            n => format!("{n}d"),
        };
        format!("{} · {when}", item.title)
    });

    DashboardVm {
        today_label: today.format("%A, %B %-d").to_string(),
        rings: per_cat.into_iter().map(|(cat, (done, total))| Ring::new(cat, done, total)).collect(),
        overdue_count: attention.iter().filter(|c| c.status == Status::Overdue).count(),
        next_up,
        attention,
        upcoming,
        errors: crate::index::all_problems(snap, today),
        snooze_presets: [("+1d", 1), ("+3d", 3), ("+7d", 7)]
            .into_iter()
            .map(|(label, n)| SnoozePreset { label, date: add_days(today, n).to_string() })
            .collect(),
        snooze_min: add_days(today, 1).to_string(),
        bills: super::panels::bills_checklist(snap, today),
        finance: super::panels::finance(snap, today),
        calendar,
        bill_month: today.format("%B %Y").to_string(),
        seasonal: super::panels::seasonal(snap, today),
        glance: super::panels::glance(snap, today),
        lists: super::listviews::dashboard_lists(&snap.lists, &snap.dashboard_list_order, today),
        notes: recent_notes(snap, 4),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::store::Store;
    use chrono::NaiveDate;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn default_dashboard(snap: &crate::model::Snapshot, today: NaiveDate) -> DashboardVm {
        use chrono::Datelike;
        let calendar = super::super::panels::calendar(snap, today, today.year(), today.month(), None);
        build_dashboard(snap, today, calendar)
    }
    fn snap() -> (tempfile::TempDir, crate::model::Snapshot) {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("recurring");
        std::fs::create_dir_all(&r).unwrap();
        for (name, text) in [
            ("statements.md", "---\ntitle: Download bank & credit card statements\ncategory: Finance\nschedule: every 6 months from 2026-06-01\nlead: 14\nlast_done: 2025-12-01\n---\n"),
            ("mortgage.md", "---\ntitle: Mortgage\ncategory: Bills\nschedule: monthly 1\nlast_done: 2026-11-01\namount: 1850\n---\n"),
            ("electric.md", "---\ntitle: Electric\ncategory: Bills\nschedule: monthly 10\ntarget: 9\nlast_done: 2026-11-01\n---\n"),
            ("car-payment-verify.md", "---\ntitle: Verify car payment went through\ncategory: Bills\nkind: verify\nschedule: monthly 13\ntarget: -2\nlast_done: 2026-11-15\n---\n"),
            ("water.md", "---\ntitle: Water\ncategory: Bills\nschedule: monthly 28\nlast_done: 2026-11-22\n---\n"),
        ] {
            std::fs::write(r.join(name), text).unwrap();
        }
        let s = Store::new(t.path().to_path_buf()).load_all();
        assert!(s.errors.is_empty());
        (t, s)
    }

    #[test]
    fn dashboard_orders_and_badges() {
        let (_t, snap) = snap();
        let vm = default_dashboard(&snap, d(2026, 11, 25));
        let ids: Vec<_> = vm.attention.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["statements", "electric", "mortgage"]);
        assert_eq!(vm.attention[0].badge, "OVERDUE 177d");
        assert_eq!(vm.attention[0].status_class, "st-overdue");
        assert_eq!(vm.attention[1].badge, "Due in 6d");
        assert_eq!(vm.attention[1].dates_line, "target Dec 1 · due Dec 10");
        assert_eq!(vm.attention[2].dates_line, "target Dec 1");
        assert_eq!(vm.attention[2].amount.as_deref(), Some("$1,850.00"));
        assert_eq!(vm.upcoming.len(), 1);
        assert_eq!(vm.upcoming[0].badge, "in 20d");
        assert!(vm.upcoming[0].is_verify);
        assert_eq!(vm.overdue_count, 1);
        let labels: Vec<_> = vm.rings.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(labels, ["Bills", "Finance"]);
        assert_eq!((vm.rings[0].done, vm.rings[0].total), (1, 3));
        assert_eq!((vm.rings[1].done, vm.rings[1].total), (0, 1));
        assert_eq!(vm.next_up.as_deref(), Some("Download bank & credit card statements · 177d late"));
        assert_eq!(vm.today_label, "Wednesday, November 25");
    }

    #[test]
    fn other_badges() {
        let (_t, mut snap) = snap();
        for it in snap.recurring.iter_mut() {
            if it.id == "mortgage" {
                it.snooze_until = Some(d(2026, 12, 20));
            }
        }
        // Dec 1: electric's target day; mortgage snoozed (would be today).
        let vm = default_dashboard(&snap, d(2026, 12, 1));
        let by = |id: &str| vm.attention.iter().find(|c| c.id == id).unwrap().badge.clone();
        assert_eq!(by("electric"), "TODAY");
        assert_eq!(by("mortgage"), "SNOOZED → Dec 20");
        let vm = default_dashboard(&snap, d(2026, 12, 5));
        assert_eq!(vm.attention.iter().find(|c| c.id == "electric").unwrap().badge, "PAST TARGET · due in 5d");
    }

    #[test]
    fn empty_snapshot_has_no_next() {
        let vm = default_dashboard(&crate::model::Snapshot::default(), d(2026, 11, 25));
        assert!(vm.attention.is_empty() && vm.rings.is_empty() && vm.next_up.is_none());
    }

    #[test]
    fn amount_formatting() {
        assert_eq!(money(1850.0), "$1,850.00");
        assert_eq!(money(45.5), "$45.50");
        assert_eq!(money(1234567.891), "$1,234,567.89");
        assert_eq!(money(0.0), "$0.00");
    }

    #[test]
    fn ring_geometry() {
        let r = Ring::new("Bills", 2, 4);
        assert!((r.circumference - 163.363).abs() < 0.01, "{}", r.circumference);
        assert!((r.dash - 81.681).abs() < 0.01, "{}", r.dash);
        assert_eq!(Ring::new("x", 0, 0).dash, 0.0);
        assert_eq!(Ring::new("x", 3, 3).dash, Ring::new("x", 3, 3).circumference);
    }
}

//! Dashboard panels beyond the attention list: bills checklist, finance
//! overview, month calendar, seasonal items, and at-a-glance counts.

use chrono::{Datelike, Days, NaiveDate};

use super::views::{money, short_date, Ring};
use crate::index::evaluate_item;
use crate::model::{RecurringItem, Snapshot};
use crate::recurrence::{Schedule, Unit};
use crate::urgency::{Evaluation, Status};

/// Icons available in `assets/icons.svg` that items may name with `icon:`.
pub const ICONS: &[&str] = &[
    "alarm-clock", "baby", "bell", "book-open", "briefcase", "calendar", "car", "cpu", "droplet", "dumbbell",
    "fan", "file-text", "flame", "gift", "graduation-cap", "heart", "house", "inbox", "landmark", "layers",
    "leaf", "lightbulb", "list-checks", "receipt", "repeat", "shield-check", "shopping-cart", "smartphone",
    "square-check", "user", "wallet", "wifi", "wrench", "zap",
];

/// The icon for an item: explicit `icon:` key, else a keyword in the title,
/// else its category, else a generic repeat icon.
pub fn item_icon(item: &RecurringItem) -> &'static str {
    if let Some(name) = item.icon.as_deref() {
        if let Some(found) = ICONS.iter().find(|i| **i == name.trim()) {
            return found;
        }
    }
    let title = item.title.to_lowercase();
    // More specific words first ("credit card statements" is not a car).
    const KEYWORDS: &[(&[&str], &str)] = &[
        (&["statement"], "file-text"),
        (&["tax"], "landmark"),
        (&["insurance"], "shield-check"),
        (&["mortgage", "rent"], "house"),
        (&["electric", "power"], "zap"),
        (&["car", "auto", "vehicle"], "car"),
        (&["water", "sewer"], "droplet"),
        (&["internet", "wifi"], "wifi"),
        (&["phone", "cell"], "smartphone"),
        (&["hvac", "filter", "furnace"], "fan"),
        (&["gas", "heat"], "flame"),
        (&["yard", "lawn", "garden", "leaves"], "leaf"),
    ];
    // Match whole words, allowing plurals/suffixes ("statements", "electricity").
    let words: Vec<&str> = title.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    for (keys, icon) in KEYWORDS {
        let hit = keys.iter().any(|k| {
            words.iter().any(|w| *w == *k || (k.len() >= 4 && w.starts_with(k)) || w.strip_suffix('s') == Some(k))
        });
        if hit {
            return icon;
        }
    }
    match item.category.to_lowercase().as_str() {
        "bills" => "receipt",
        "finance" | "finances" => "landmark",
        "home" | "house" | "maintenance" => "wrench",
        _ => "repeat",
    }
}

fn add_days(d: NaiveDate, n: i64) -> NaiveDate {
    if n >= 0 {
        d.checked_add_days(Days::new(n as u64)).unwrap_or(d)
    } else {
        d.checked_sub_days(Days::new((-n) as u64)).unwrap_or(d)
    }
}

fn is_bill(item: &RecurringItem) -> bool {
    item.category.eq_ignore_ascii_case("bills")
}

// ---------- Monthly bills checklist ----------

pub struct BillRow {
    pub id: String,
    pub title: String,
    pub icon: &'static str,
    pub amount: Option<String>,
    pub paid: bool,
    /// "Paid Nov 22" or "Due Dec 10".
    pub note: String,
    pub pill: String,
    pub pill_class: &'static str,
}

fn bill_pill(e: &Evaluation) -> (String, &'static str) {
    let days = e.days_to_target.unwrap_or(0);
    match e.status {
        Status::Done => ("Paid".into(), "pill-green"),
        Status::Overdue => (format!("Overdue {}d", e.days_overdue.unwrap_or(0)), "pill-red"),
        Status::Late => ("Past target".into(), "pill-amber"),
        Status::Today => ("Due today".into(), "pill-red"),
        Status::Soon => (format!("Due in {days}d"), "pill-amber"),
        Status::Snoozed => ("Snoozed".into(), "pill-violet"),
        Status::Upcoming => ("Pending".into(), "pill-muted"),
    }
}

pub fn bills_checklist(snap: &Snapshot, today: NaiveDate) -> Vec<BillRow> {
    let mut rows: Vec<(BillRow, Option<NaiveDate>)> = snap
        .recurring
        .iter()
        .filter(|i| is_bill(i))
        .map(|item| {
            let e = evaluate_item(item, today);
            let paid = e.status == Status::Done;
            let note = if paid {
                format!("Paid {}", item.last_done.map(short_date).unwrap_or_default())
            } else {
                format!("Due {}", e.due.map(short_date).unwrap_or_default())
            };
            let (pill, pill_class) = bill_pill(&e);
            let row = BillRow {
                id: item.id.clone(),
                title: item.title.clone(),
                icon: item_icon(item),
                amount: item.amount.map(money),
                paid,
                note,
                pill,
                pill_class,
            };
            (row, e.target_date)
        })
        .collect();
    rows.sort_by(|(a, at), (b, bt)| {
        b.paid.cmp(&a.paid).then_with(|| at.cmp(bt)).then_with(|| a.title.cmp(&b.title))
    });
    rows.into_iter().map(|(r, _)| r).collect()
}

// ---------- Finance overview ----------

pub struct FinanceVm {
    pub paid_count: usize,
    pub total_count: usize,
    pub pct: u32,
    pub paid_amount: String,
    pub remaining_amount: String,
    pub total_amount: String,
    /// Paid share of the dollar total, 0-100, for the progress bar.
    pub bar_pct: u32,
    pub ring: Ring,
    pub has_amounts: bool,
    /// Big donut (radius 52) geometry.
    pub big_dash: f64,
    pub big_circ: f64,
}

pub fn finance(snap: &Snapshot, today: NaiveDate) -> FinanceVm {
    let (mut paid_count, mut total_count) = (0usize, 0usize);
    let (mut paid, mut remaining) = (0f64, 0f64);
    let mut has_amounts = false;
    for item in snap.recurring.iter().filter(|i| is_bill(i)) {
        let done = evaluate_item(item, today).status == Status::Done;
        total_count += 1;
        if done {
            paid_count += 1;
        }
        if let Some(a) = item.amount {
            has_amounts = true;
            if done { paid += a } else { remaining += a }
        }
    }
    let total = paid + remaining;
    let pct = (paid_count * 100).checked_div(total_count).unwrap_or(0) as u32;
    FinanceVm {
        paid_count,
        total_count,
        pct,
        paid_amount: money(paid),
        remaining_amount: money(remaining),
        total_amount: money(total),
        bar_pct: if total > 0.0 { (paid / total * 100.0).round() as u32 } else { 0 },
        ring: Ring::new("Bills paid", paid_count, total_count),
        has_amounts,
        big_circ: 2.0 * std::f64::consts::PI * 52.0,
        big_dash: if total_count == 0 { 0.0 } else { 2.0 * std::f64::consts::PI * 52.0 * paid_count as f64 / total_count as f64 },
    }
}

// ---------- Calendar ----------

pub struct DayCell {
    /// Number of calendar events that day (blue dots).
    pub events: usize,
    pub day: u32,
    pub date: NaiveDate,
    pub label: String,
    pub selectable: bool,
    pub is_selected: bool,
    pub in_month: bool,
    pub is_today: bool,
    pub dots: usize,
    pub overdue: bool,
}

pub struct UpcomingRow {
    pub date_label: String,
    pub title: String,
    pub icon: &'static str,
    pub status_class: &'static str,
}

pub struct CalendarVm {
    pub label: String,
    pub month: String,
    pub selected: Option<NaiveDate>,
    pub agenda_label: String,
    pub prev: String,
    pub next: String,
    pub weeks: Vec<Vec<DayCell>>,
    pub upcoming: Vec<UpcomingRow>,
}

fn month_start(year: i32, month: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, 1).unwrap_or_default()
}

fn ym(d: NaiveDate) -> String {
    d.format("%Y-%m").to_string()
}

/// Every target date (when the owner wants it done) in `[from, to]`.
fn target_dates(item: &RecurringItem, from: NaiveDate, to: NaiveDate) -> Vec<NaiveDate> {
    let mut out = Vec::new();
    // Targets can sit up to 60 days from their due date in either direction.
    let mut cursor = add_days(from, -61);
    for _ in 0..400 {
        let Some(due) = item.schedule.next_on_or_after(cursor) else { break };
        let target = add_days(due, -(item.target as i64));
        if target > to && due > to {
            break;
        }
        if target >= from && target <= to {
            out.push(target);
        }
        cursor = add_days(due, 1);
    }
    out
}

/// Sunday-first month grid and an agenda for the selected day or upcoming items.
pub fn calendar(snap: &Snapshot, today: NaiveDate, year: i32, month: u32, selected: Option<NaiveDate>) -> CalendarVm {
    let first = month_start(year, month);
    let grid_start = add_days(first, -(first.weekday().num_days_from_sunday() as i64));
    let next_first = first.checked_add_months(chrono::Months::new(1)).unwrap_or(first);
    let last = add_days(next_first, -1);
    let grid_end = add_days(last, 6 - last.weekday().num_days_from_sunday() as i64);

    let evals: Vec<(&RecurringItem, Evaluation)> = snap.recurring.iter().map(|i| (i, evaluate_item(i, today))).collect();
    let mut dots: std::collections::HashMap<NaiveDate, (usize, bool)> = std::collections::HashMap::new();
    for (item, e) in &evals {
        for t in target_dates(item, grid_start, grid_end) {
            let entry = dots.entry(t).or_default();
            entry.0 += 1;
            if e.status == Status::Overdue && e.target_date == Some(t) {
                entry.1 = true;
            }
        }
    }

    let mut weeks = Vec::new();
    let mut event_counts = std::collections::HashMap::new();
    for occurrence in crate::store::calendar_between(&snap.events, grid_start, grid_end) {
        *event_counts.entry(occurrence.date).or_insert(0usize) += 1;
    }
    let mut day = grid_start;
    while day <= grid_end {
        let mut week = Vec::with_capacity(7);
        for _ in 0..7 {
            let (n, overdue) = dots.get(&day).copied().unwrap_or_default();
            let events = event_counts.get(&day).copied().unwrap_or(0).min(3);
            week.push(DayCell {
                events, day: day.day(), date: day, label: day.format("%A, %B %-d, %Y").to_string(),
                selectable: (1..=9999).contains(&day.year()), in_month: day.month() == month,
                is_today: day == today, is_selected: selected == Some(day), dots: n.min(3), overdue,
            });
            day = add_days(day, 1);
        }
        weeks.push(week);
    }

    let horizon = add_days(today, 7);
    let mut upcoming: Vec<_> = evals
        .iter()
        .filter_map(|(item, e)| {
            let t = if let Some(date) = selected {
                target_dates(item, date, date).first().copied()?
            } else {
                e.target_date.filter(|t| e.status != Status::Done && *t >= today && *t <= horizon)?
            };
            Some((t, None, UpcomingRow {
                date_label: t.format("%a, %b %-d").to_string(),
                title: item.title.clone(),
                icon: item_icon(item),
                status_class: if e.target_date == Some(t) { e.status.css_class() } else { "" },
            }))
        })
        .collect();
    let events = match selected {
        Some(day) => crate::store::calendar_between(&snap.events, day, day),
        None => snap.events.iter().filter_map(|entry| entry.upcoming_reminder(today, entry.event.repeat.is_none())).collect(),
    };
    for occurrence in events {
        let e = &occurrence.entry.event;
        let date = occurrence.date;
        let when = match e.time {
            Some(_) => format!("{} · {}", date.format("%a, %b %-d"), e.time_label()),
            None => date.format("%a, %b %-d").to_string(),
        };
        let title = match &e.location {
            Some(l) => format!("{} — {l}", e.title),
            None => e.title.clone(),
        };
        let sort_time = selected.and(e.time);
        upcoming.push((date, sort_time, UpcomingRow { date_label: when, title, icon: "calendar", status_class: "event" }));
    }
    upcoming.sort_by(|a, b| (a.0, a.1, &a.2.title).cmp(&(b.0, b.1, &b.2.title)));

    CalendarVm {
        label: first.format("%B %Y").to_string(),
        month: ym(first),
        selected,
        agenda_label: selected.map_or_else(|| "Upcoming (next 7 days)".into(), |date| date.format("%a, %b %-d, %Y").to_string()),
        prev: ym(first.checked_sub_months(chrono::Months::new(1)).unwrap_or(first)),
        next: ym(next_first),
        weeks,
        upcoming: upcoming.into_iter().map(|(_, _, r)| r).collect(),
    }
}

// ---------- Seasonal / yearly ----------

pub struct SeasonalRow {
    pub id: String,
    pub title: String,
    pub icon: &'static str,
    pub cadence: String,
    pub next: String,
    pub pill: String,
    pub pill_class: &'static str,
}

fn long_interval(s: &Schedule) -> Option<String> {
    match *s {
        Schedule::Yearly { .. } => Some("Every year".into()),
        Schedule::Every { n, unit: Unit::Months, .. } if n >= 2 => {
            Some(if n == 12 { "Every year".into() } else { format!("Every {n} months") })
        }
        Schedule::Every { n, unit: Unit::Weeks, .. } if n >= 8 => Some(format!("Every {n} weeks")),
        Schedule::Every { n, unit: Unit::Days, .. } if n >= 56 => Some(format!("Every {n} days")),
        _ => None,
    }
}

pub fn seasonal(snap: &Snapshot, today: NaiveDate) -> Vec<SeasonalRow> {
    let mut rows: Vec<(Status, Option<NaiveDate>, SeasonalRow)> = snap
        .recurring
        .iter()
        .filter_map(|item| {
            let cadence = long_interval(&item.schedule)?;
            let e = evaluate_item(item, today);
            let (pill, pill_class) = match e.status {
                Status::Overdue => ("Overdue", "pill-red"),
                Status::Late | Status::Today => ("Due now", "pill-red"),
                Status::Soon => ("Due soon", "pill-amber"),
                Status::Snoozed => ("Snoozed", "pill-muted"),
                Status::Upcoming => ("Upcoming", "pill-violet"),
                Status::Done => ("Done", "pill-green"),
            };
            let next = e.target_date.map(|t| {
                let verb = if e.status == Status::Overdue { "Was due" } else { "Next" };
                format!("{verb}: {}", t.format("%b %-d, %Y"))
            }).unwrap_or_default();
            Some((e.status, e.target_date, SeasonalRow {
                id: item.id.clone(),
                title: item.title.clone(),
                icon: item_icon(item),
                cadence,
                next,
                pill: pill.into(),
                pill_class,
            }))
        })
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.title.cmp(&b.2.title)));
    rows.into_iter().map(|(_, _, r)| r).collect()
}

// ---------- At a glance ----------

pub struct GlanceRow {
    pub label: &'static str,
    pub value: usize,
    pub icon: &'static str,
    pub tone: &'static str,
}

/// Overdue recurring items plus overdue (open, past-due) list items.
pub fn overdue_titles(snap: &Snapshot, today: NaiveDate) -> impl Iterator<Item = &str> {
    let recurring = snap.recurring.iter()
        .filter(move |item| evaluate_item(item, today).status == Status::Overdue)
        .map(|item| item.title.as_str());
    let lists = snap.lists.iter()
        .flat_map(move |list| list.overdue_items(today))
        .map(|item| item.text.as_str());
    recurring.chain(lists)
}

pub fn overdue_total(snap: &Snapshot, today: NaiveDate) -> usize {
    overdue_titles(snap, today).count()
}

pub fn glance(snap: &Snapshot, today: NaiveDate) -> Vec<GlanceRow> {
    let statuses: Vec<Status> = snap.recurring.iter().map(|i| evaluate_item(i, today).status).collect();
    let count = |f: &dyn Fn(Status) -> bool| statuses.iter().filter(|s| f(**s)).count();
    vec![
        GlanceRow { label: "Overdue", value: overdue_total(snap, today), icon: "triangle-alert", tone: "red" },
        GlanceRow { label: "Due within 7 days", value: count(&|s| matches!(s, Status::Today | Status::Soon | Status::Late)), icon: "alarm-clock", tone: "amber" },
        GlanceRow { label: "Done this cycle", value: count(&|s| s == Status::Done), icon: "circle-check-big", tone: "green" },
        GlanceRow {
            label: "Events (next 7 days)",
            value: crate::store::calendar_between(&snap.events, today, add_days(today, 7)).len(),
            icon: "calendar",
            tone: "blue",
        },
        GlanceRow { label: "Recurring items", value: statuses.len(), icon: "repeat", tone: "violet" },
        GlanceRow {
            label: "Open list items",
            value: snap.lists.iter().map(|l| l.open().count()).sum(),
            icon: "list-checks",
            tone: "blue",
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Snapshot;
    use crate::store::Store;
    use chrono::NaiveDate;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn snap() -> (tempfile::TempDir, Snapshot) {
        let t = tempfile::tempdir().unwrap();
        let r = t.path().join("recurring");
        std::fs::create_dir_all(&r).unwrap();
        for (name, text) in [
            ("statements.md", "---\ntitle: Download bank & credit card statements\ncategory: Finance\nschedule: every 6 months from 2026-06-01\nlead: 14\nlast_done: 2025-12-01\n---\n"),
            ("mortgage.md", "---\ntitle: Mortgage\ncategory: Bills\nschedule: monthly 1\nlast_done: 2026-11-01\namount: 1850\n---\n"),
            ("electric.md", "---\ntitle: Electric\ncategory: Bills\nschedule: monthly 10\ntarget: 9\nlast_done: 2026-11-01\n---\n"),
            ("car-payment-verify.md", "---\ntitle: Verify car payment went through\ncategory: Bills\nkind: verify\nschedule: monthly 13\ntarget: -2\nlast_done: 2026-11-15\n---\n"),
            ("water.md", "---\ntitle: Water\ncategory: Bills\nschedule: monthly 28\nlast_done: 2026-11-22\namount: 60\n---\n"),
            ("hoa.md", "---\ntitle: Pay HOA\ncategory: Home\nicon: landmark\nschedule: yearly 03-01\nlast_done: 2026-03-01\n---\n"),
        ] {
            std::fs::write(r.join(name), text).unwrap();
        }
        let s = Store::new(t.path().to_path_buf()).load_all();
        assert!(s.errors.is_empty(), "{:?}", s.errors);
        (t, s)
    }

    fn item<'a>(s: &'a Snapshot, id: &str) -> &'a crate::model::RecurringItem {
        s.recurring.iter().find(|i| i.id == id).unwrap()
    }

    #[test]
    fn icons_from_explicit_key_keywords_then_category() {
        let (_t, s) = snap();
        assert_eq!(item_icon(item(&s, "mortgage")), "house");
        assert_eq!(item_icon(item(&s, "electric")), "zap");
        assert_eq!(item_icon(item(&s, "car-payment-verify")), "car");
        assert_eq!(item_icon(item(&s, "water")), "droplet");
        assert_eq!(item_icon(item(&s, "statements")), "file-text");
        assert_eq!(item_icon(item(&s, "hoa")), "landmark");
        let mut other = item(&s, "water").clone();
        other.title = "Something".into();
        assert_eq!(item_icon(&other), "receipt"); // Bills category default
        other.category = "Misc".into();
        assert_eq!(item_icon(&other), "repeat");
        other.icon = Some("not-an-icon".into());
        assert_eq!(item_icon(&other), "repeat");
    }

    #[test]
    fn bills_checklist_paid_first_then_by_due() {
        let (_t, s) = snap();
        let rows = bills_checklist(&s, d(2026, 11, 25));
        let ids: Vec<_> = rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["water", "electric", "mortgage", "car-payment-verify"]);
        assert!(rows[0].paid);
        assert_eq!(rows[0].note, "Paid Nov 22");
        assert_eq!((rows[0].pill.as_str(), rows[0].pill_class), ("Paid", "pill-green"));
        assert_eq!(rows[0].amount.as_deref(), Some("$60.00"));
        assert_eq!(rows[1].note, "Due Dec 10");
        assert_eq!((rows[1].pill.as_str(), rows[1].pill_class), ("Due in 6d", "pill-amber"));
        assert_eq!(rows[2].note, "Due Dec 1");
        assert_eq!((rows[3].pill.as_str(), rows[3].pill_class), ("Pending", "pill-muted"));
    }

    #[test]
    fn finance_totals() {
        let (_t, s) = snap();
        let f = finance(&s, d(2026, 11, 25));
        assert_eq!((f.paid_count, f.total_count, f.pct), (1, 4, 25));
        assert_eq!((f.paid_amount.as_str(), f.remaining_amount.as_str(), f.total_amount.as_str()), ("$60.00", "$1,850.00", "$1,910.00"));
        assert_eq!(f.bar_pct, 3); // 60 / 1910
    }

    #[test]
    fn calendar_month_grid_and_upcoming() {
        let (_t, s) = snap();
        let c = calendar(&s, d(2026, 11, 25), 2026, 11, None);
        assert_eq!(c.label, "November 2026");
        assert_eq!((c.prev.as_str(), c.next.as_str()), ("2026-10", "2026-12"));
        assert_eq!(c.weeks.len(), 5);
        let first = &c.weeks[0][0];
        assert_eq!((first.day, first.in_month, first.dots), (1, true, 2)); // mortgage + electric targets
        let today = c.weeks.iter().flatten().find(|c| c.is_today).unwrap();
        assert_eq!(today.day, 25);
        let dec1 = &c.weeks[4][2];
        assert_eq!((dec1.day, dec1.in_month, dec1.dots), (1, false, 3)); // + statements
        let up: Vec<_> = c.upcoming.iter().map(|u| (u.date_label.as_str(), u.title.as_str())).collect();
        assert_eq!(up, [("Tue, Dec 1", "Electric"), ("Tue, Dec 1", "Mortgage")]);
    }

    #[test]
    fn calendar_shows_events_as_dots_and_upcoming() {
        let (t, _) = snap();
        let path = t.path().join("calendar");
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("2026.md"), "- 2026-11-27 14:30 | Peds checkup | location: Clinic\n- 2026-11-27 | Pay day\n- 2027-01-01 | Far away\n").unwrap();
        let s = Store::new(t.path().to_path_buf()).load_all();
        let c = calendar(&s, d(2026, 11, 25), 2026, 11, None);
        let fri = c.weeks.iter().flatten().find(|c| c.in_month && c.day == 27).unwrap();
        assert_eq!(fri.events, 2);
        let up: Vec<_> = c.upcoming.iter().map(|u| (u.date_label.as_str(), u.title.as_str())).collect();
        assert_eq!(up, [
            ("Fri, Nov 27", "Pay day"),
            ("Fri, Nov 27 · 2:30 PM", "Peds checkup — Clinic"),
            ("Tue, Dec 1", "Electric"),
            ("Tue, Dec 1", "Mortgage"),
        ]);
    }

    #[test]
    fn upcoming_honors_long_event_reminders() {
        let (t, _) = snap();
        let path = t.path().join("calendar");
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("2026.md"), "- 2026-12-05 | Passport appt | remind: 14d\n- 2026-12-06 | Haircut\n").unwrap();
        let s = Store::new(t.path().to_path_buf()).load_all();
        let c = calendar(&s, d(2026, 11, 25), 2026, 11, None);
        assert!(c.upcoming.iter().any(|u| u.title == "Passport appt"));
        assert!(!c.upcoming.iter().any(|u| u.title == "Haircut"));
    }

    #[test]
    fn calendar_january_prev_wraps_year() {
        let (_t, s) = snap();
        let c = calendar(&s, d(2026, 11, 25), 2027, 1, None);
        assert_eq!((c.prev.as_str(), c.next.as_str()), ("2026-12", "2027-02"));
        assert!(c.weeks[0][0].day > 20 && !c.weeks[0][0].in_month); // Jan 1 2027 is a Friday
    }

    #[test]
    fn seasonal_lists_long_interval_items() {
        let (_t, s) = snap();
        let rows = seasonal(&s, d(2026, 11, 25));
        let got: Vec<_> = rows.iter().map(|r| (r.title.as_str(), r.cadence.as_str(), r.pill_class)).collect();
        assert_eq!(got, [
            ("Download bank & credit card statements", "Every 6 months", "pill-red"),
            ("Pay HOA", "Every year", "pill-violet"),
        ]);
        assert_eq!(rows[1].next, "Next: Mar 1, 2027");
    }

    #[test]
    fn overdue_counts_include_list_items() {
        let (_t, mut s) = snap();
        s.lists.push(crate::lists::parse_list("l", "- [ ] late (due 2026-11-01)\n- [ ] ok\n").unwrap());
        let g = glance(&s, d(2026, 11, 25));
        assert_eq!((g[0].label, g[0].value), ("Overdue", 2));
        assert_eq!(overdue_total(&s, d(2026, 11, 25)), 2);
    }

    #[test]
    fn glance_counts() {
        let (_t, s) = snap();
        let g = glance(&s, d(2026, 11, 25));
        let got: Vec<_> = g.iter().map(|r| (r.label, r.value)).collect();
        assert_eq!(got, [("Overdue", 1), ("Due within 7 days", 2), ("Done this cycle", 1), ("Events (next 7 days)", 0), ("Recurring items", 6), ("Open list items", 0)]);
    }
}

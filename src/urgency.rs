//! Urgency engine: turns a schedule plus completion history into a status.
//!
//! For an occurrence D (the date it is actually due):
//! - `target_date = D - target days` (when the owner *wants* it done)
//! - `hard_due = max(D, target_date)` (when it is truly overdue)
//! - `window_open = target_date - lead days` (when it starts showing as "soon")
//!
//! A completion on day L covers occurrence D iff `L >= window_open(D)`.

use chrono::{Days, NaiveDate};

use crate::recurrence::{Schedule, Series};

/// Ordered by severity: most urgent first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Status {
    Overdue,
    Late,
    Today,
    Soon,
    Snoozed,
    Upcoming,
    Done,
}

impl Status {
    pub fn css_class(&self) -> &'static str {
        match self {
            Status::Overdue => "overdue",
            Status::Late => "late",
            Status::Today => "today",
            Status::Soon => "soon",
            Status::Snoozed => "snoozed",
            Status::Upcoming => "upcoming",
            Status::Done => "done",
        }
    }
}

pub struct Rules<'a> {
    pub schedule: &'a Schedule,
    /// Days before the due date the owner wants it done (negative = after).
    pub target: i32,
    /// Days before the target date it starts showing as "soon".
    pub lead: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evaluation {
    pub status: Status,
    pub due: Option<NaiveDate>,
    pub target_date: Option<NaiveDate>,
    pub hard_due: Option<NaiveDate>,
    pub days_to_target: Option<i64>,
    pub days_overdue: Option<i64>,
}

#[derive(Clone, Copy)]
struct Occ {
    due: NaiveDate,
    target: NaiveDate,
    hard_due: NaiveDate,
    window_open: NaiveDate,
}

fn shift(d: NaiveDate, days: i64) -> NaiveDate {
    if days >= 0 {
        d.checked_add_days(Days::new(days as u64)).unwrap_or(d)
    } else {
        d.checked_sub_days(Days::new((-days) as u64)).unwrap_or(d)
    }
}

impl Rules<'_> {
    /// Occurrence due on `due`. Its "soon" window never opens before the day
    /// after the previous occurrence's due date, so one check-off can never
    /// cover two occurrences.
    fn occ(&self, due: NaiveDate, prev_due: Option<NaiveDate>) -> Occ {
        let target = shift(due, -(self.target as i64));
        let mut window_open = shift(target, -(self.lead as i64));
        if let Some(p) = prev_due {
            window_open = window_open.max(shift(p, 1));
        }
        Occ { due, target, hard_due: due.max(target), window_open }
    }

    /// The last occurrence strictly before `due` (searching ~2 years back).
    fn prev_due(&self, due: NaiveDate) -> Option<NaiveDate> {
        let mut cursor = shift(due, -800);
        let mut found = None;
        for _ in 0..MAX_STEPS {
            match self.schedule.next_on_or_after(cursor) {
                Some(d) if d < due => {
                    found = Some(d);
                    cursor = shift(d, 1);
                }
                _ => break,
            }
        }
        found
    }

    /// Walk occurrences from `start`; returns (occurrence before the match, match).
    fn walk(&self, start: NaiveDate, mut is_match: impl FnMut(&Occ) -> bool) -> (Option<Occ>, Option<Occ>) {
        let mut prev: Option<Occ> = None;
        let mut cursor = start;
        for _ in 0..MAX_STEPS {
            let Some(d) = self.schedule.next_on_or_after(cursor) else { return (prev, None) };
            let prev_due = match prev {
                Some(p) => Some(p.due),
                None => self.prev_due(d),
            };
            let o = self.occ(d, prev_due);
            if is_match(&o) {
                return (prev, Some(o));
            }
            prev = Some(o);
            cursor = shift(d, 1);
        }
        (prev, None)
    }
}

const MAX_STEPS: usize = 2000;

/// An item's completion history.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct History {
    pub last_done: Option<NaiveDate>,
    /// Due date of the occurrence the last check-off was for (set by the UI),
    /// so completing early still counts for the occurrence it was meant for.
    pub done_through: Option<NaiveDate>,
    pub snooze_until: Option<NaiveDate>,
}

/// Returns (previous covered occurrence, current occurrence).
fn locate(rules: &Rules, h: &History, today: NaiveDate) -> (Option<Occ>, Option<Occ>) {
    // A completion date in the future is a typo; never let it hide anything.
    let last = h.last_done.filter(|d| *d <= today);
    let through = h.done_through;
    if let Schedule::Repeat(series) = rules.schedule {
        return locate_series(rules, series, last, through, today);
    }
    let anchor = match (last, through) {
        (None, None) => {
            // No history: the first occurrence still in progress.
            if let Schedule::Once { date } = rules.schedule {
                return (None, Some(rules.occ(*date, None)));
            }
            let (_, cur) = rules.walk(shift(today, -61), |o| o.hard_due >= today);
            return (None, cur);
        }
        (Some(l), Some(t)) => l.min(t),
        (Some(l), None) => l,
        (None, Some(t)) => t,
    };
    rules.walk(shift(anchor, -400), |o| {
        let covered = last.is_some_and(|l| l >= o.window_open) || through.is_some_and(|t| o.due <= t);
        !covered
    })
}

fn locate_series(
    rules: &Rules,
    series: &Series,
    last: Option<NaiveDate>,
    through: Option<NaiveDate>,
    today: NaiveDate,
) -> (Option<Occ>, Option<Occ>) {
    let occurrence = |due: NaiveDate| {
        rules.occ(due, due.pred_opt().and_then(|previous| series.previous_on_or_before(previous)))
    };
    if last.is_none() && through.is_none() {
        let open = shift(today, i64::from(rules.target.min(0)));
        let current = series.next_on_or_after(open).or_else(|| series.previous_on_or_before(open));
        return (None, current.map(occurrence));
    }

    // A completion covers a date only once its lead window opens. The window
    // also starts after the prior occurrence, so it cannot cover a second
    // occurrence after the completion date.
    let covered_by_completion = last.and_then(|last| {
        let window_limit = shift(last, i64::from(rules.target) + i64::from(rules.lead));
        let limit = series.next_on_or_after(last).map_or(window_limit, |due| due.min(window_limit));
        series.previous_on_or_before(limit)
    });
    let covered_through = through.and_then(|due| series.previous_on_or_before(due));
    let covered = covered_by_completion.max(covered_through);
    let current = match covered {
        Some(date) => date.succ_opt().and_then(|start| series.next_on_or_after(start)),
        None => series.next_on_or_after(series.start),
    };
    (covered.map(occurrence), current.map(occurrence))
}

pub fn evaluate(
    rules: &Rules,
    last_done: Option<NaiveDate>,
    snooze_until: Option<NaiveDate>,
    today: NaiveDate,
) -> Evaluation {
    evaluate_history(rules, &History { last_done, done_through: None, snooze_until }, today)
}

pub fn evaluate_history(rules: &Rules, h: &History, today: NaiveDate) -> Evaluation {
    let snooze_until = h.snooze_until;
    let (prev, cur) = locate(rules, h, today);
    let Some(c) = cur else {
        return Evaluation {
            status: Status::Done,
            due: None,
            target_date: None,
            hard_due: None,
            days_to_target: None,
            days_overdue: None,
        };
    };
    let mut days_overdue = None;
    let base = if today > c.hard_due {
        days_overdue = Some((today - c.hard_due).num_days());
        Status::Overdue
    } else if today > c.target {
        Status::Late
    } else if today == c.target {
        Status::Today
    } else if today >= c.window_open {
        Status::Soon
    } else if prev.is_some_and(|p| p.hard_due >= today) {
        Status::Done
    } else {
        Status::Upcoming
    };
    let escalated = matches!(base, Status::Overdue | Status::Late | Status::Today | Status::Soon);
    let status = if escalated && snooze_until.is_some_and(|s| today < s) {
        days_overdue = None;
        Status::Snoozed
    } else {
        base
    };
    Evaluation {
        status,
        due: Some(c.due),
        target_date: Some(c.target),
        hard_due: Some(c.hard_due),
        days_to_target: Some((c.target - today).num_days()),
        days_overdue,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recurrence::Schedule;
    use chrono::NaiveDate;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }
    fn s(x: &str) -> Schedule {
        x.parse().unwrap()
    }

    #[test]
    fn electric_cycle() {
        let sch = s("monthly 10");
        let r = Rules { schedule: &sch, target: 9, lead: 7 };
        let e = |last, today| evaluate(&r, last, None, today);
        let up = e(Some(d(2026, 11, 1)), d(2026, 11, 20));
        assert_eq!(
            (up.status, up.due, up.target_date, up.days_to_target),
            (Status::Upcoming, Some(d(2026, 12, 10)), Some(d(2026, 12, 1)), Some(11))
        );
        assert_eq!(e(Some(d(2026, 11, 1)), d(2026, 11, 25)).status, Status::Soon);
        assert_eq!(e(Some(d(2026, 11, 1)), d(2026, 12, 1)).status, Status::Today);
        assert_eq!(e(Some(d(2026, 11, 1)), d(2026, 12, 5)).status, Status::Late);
        let o = e(Some(d(2026, 11, 1)), d(2026, 12, 11));
        assert_eq!((o.status, o.days_overdue), (Status::Overdue, Some(1)));
        let done = e(Some(d(2026, 12, 1)), d(2026, 12, 2));
        assert_eq!((done.status, done.due), (Status::Done, Some(d(2027, 1, 10))));
        assert_eq!(e(Some(d(2026, 12, 1)), d(2026, 12, 11)).status, Status::Upcoming);
    }

    #[test]
    fn mortgage_has_no_late_band() {
        let sch = s("monthly 1");
        let r = Rules { schedule: &sch, target: 0, lead: 7 };
        let ev = evaluate(&r, Some(d(2026, 11, 1)), None, d(2026, 12, 2));
        assert_eq!((ev.status, ev.hard_due, ev.days_overdue), (Status::Overdue, Some(d(2026, 12, 1)), Some(1)));
    }

    #[test]
    fn verify_target_after_due() {
        let sch = s("monthly 13");
        let r = Rules { schedule: &sch, target: -2, lead: 7 };
        let ev = evaluate(&r, Some(d(2026, 11, 15)), None, d(2026, 12, 14));
        assert_eq!((ev.status, ev.due, ev.target_date), (Status::Soon, Some(d(2026, 12, 13)), Some(d(2026, 12, 15))));
        assert_eq!(evaluate(&r, Some(d(2026, 11, 15)), None, d(2026, 12, 16)).status, Status::Overdue);
    }

    #[test]
    fn no_history_uses_next_occurrence() {
        let m = s("monthly 1");
        assert_eq!(evaluate(&Rules { schedule: &m, target: 0, lead: 7 }, None, None, d(2026, 11, 25)).status, Status::Soon);
        let e = s("monthly 10");
        assert_eq!(evaluate(&Rules { schedule: &e, target: 9, lead: 7 }, None, None, d(2026, 12, 5)).status, Status::Late);
    }

    #[test]
    fn once_never_done_past_date_is_overdue_and_done_once_completed() {
        let sch = s("once 2026-11-01");
        let r = Rules { schedule: &sch, target: 0, lead: 7 };
        assert_eq!(evaluate(&r, None, None, d(2026, 11, 25)).status, Status::Overdue);
        let done = evaluate(&r, Some(d(2026, 11, 2)), None, d(2026, 11, 25));
        assert_eq!((done.status, done.due), (Status::Done, None));
    }

    #[test]
    fn very_old_last_done_is_overdue_from_first_missed() {
        let sch = s("monthly 1");
        let r = Rules { schedule: &sch, target: 0, lead: 7 };
        let ev = evaluate(&r, Some(d(2025, 1, 1)), None, d(2026, 11, 25));
        assert_eq!((ev.status, ev.hard_due), (Status::Overdue, Some(d(2025, 2, 1))));
    }

    #[test]
    fn snooze_hides_escalation_until_date() {
        let sch = s("monthly 10");
        let r = Rules { schedule: &sch, target: 9, lead: 7 };
        let last = Some(d(2026, 11, 1));
        let snooze = Some(d(2026, 12, 20));
        assert_eq!(evaluate(&r, last, snooze, d(2026, 12, 11)).status, Status::Snoozed);
        assert_eq!(evaluate(&r, last, snooze, d(2026, 12, 20)).status, Status::Overdue);
        assert_eq!(evaluate(&r, last, snooze, d(2026, 11, 20)).status, Status::Upcoming);
    }

    #[test]
    fn one_completion_covers_one_daily_cycle() {
        let sch = s("every 1 days from 2026-01-01");
        let r = Rules { schedule: &sch, target: 0, lead: 2 };
        let ev = evaluate(&r, Some(d(2026, 11, 25)), None, d(2026, 11, 26));
        assert_eq!((ev.status, ev.due), (Status::Today, Some(d(2026, 11, 26))));
    }

    #[test]
    fn large_lead_does_not_skip_months() {
        let sch = s("monthly 1");
        let r = Rules { schedule: &sch, target: 0, lead: 40 };
        let ev = evaluate(&r, Some(d(2026, 11, 25)), None, d(2026, 11, 26));
        assert_eq!((ev.status, ev.due), (Status::Done, Some(d(2027, 1, 1))));
        // Paid Oct 1 (for Oct 1): Nov 1 is current; its window opens Oct 2, not Sep 22.
        let ev = evaluate(&r, Some(d(2026, 10, 1)), None, d(2026, 11, 1));
        assert_eq!((ev.status, ev.due), (Status::Today, Some(d(2026, 11, 1))));
    }

    #[test]
    fn done_through_covers_early_completion() {
        let sch = s("monthly 10");
        let r = Rules { schedule: &sch, target: 9, lead: 7 };
        let h = History { last_done: Some(d(2026, 11, 20)), done_through: Some(d(2026, 12, 10)), snooze_until: None };
        let ev = evaluate_history(&r, &h, d(2026, 11, 21));
        assert_eq!((ev.status, ev.due), (Status::Done, Some(d(2027, 1, 10))));
        // Without done_through the early payment doesn't count (window opens Nov 24).
        assert_eq!(evaluate(&r, Some(d(2026, 11, 20)), None, d(2026, 11, 21)).status, Status::Upcoming);
    }

    #[test]
    fn never_done_negative_target_keeps_occurrence_in_progress() {
        let sch = s("monthly 13");
        let r = Rules { schedule: &sch, target: -2, lead: 7 };
        let ev = evaluate(&r, None, None, d(2026, 12, 14));
        assert_eq!((ev.status, ev.due), (Status::Soon, Some(d(2026, 12, 13))));
    }

    #[test]
    fn future_last_done_is_ignored() {
        let sch = s("monthly 10");
        let r = Rules { schedule: &sch, target: 9, lead: 7 };
        let today = d(2026, 12, 11);
        assert_eq!(evaluate(&r, Some(d(2027, 11, 1)), None, today), evaluate(&r, None, None, today));
    }

    #[test]
    fn severity_order() {
        let mut v = vec![Status::Done, Status::Upcoming, Status::Snoozed, Status::Soon, Status::Today, Status::Late, Status::Overdue];
        v.sort();
        assert_eq!(v, [Status::Overdue, Status::Late, Status::Today, Status::Soon, Status::Snoozed, Status::Upcoming, Status::Done]);
        assert_eq!(Status::Overdue.css_class(), "overdue");
    }
}

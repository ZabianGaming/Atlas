//! View models for checklists ("Quick Tasks by Area" and the Lists page).

use chrono::{Days, NaiveDate};

use super::panels::ICONS;
use super::views::short_date;
use crate::lists::List;

pub struct ListItemVm {
    pub index: usize,
    pub text: String,
    pub done: bool,
    pub due_label: Option<String>,
    pub due_date: String,
    /// `due-overdue`, `due-soon` or `due-later`.
    pub due_class: &'static str,
}

pub struct ListCardVm {
    pub id: String,
    pub title: String,
    pub icon: &'static str,
    /// Accent color name: violet, blue, green, amber, red, teal.
    pub color: &'static str,
    pub open_count: usize,
    pub total: usize,
    /// Done share 0-100 for the progress bar.
    pub pct: u32,
    pub items: Vec<ListItemVm>,
    pub archived: Vec<ListItemVm>,
    pub earlier: Option<String>,
    pub later: Option<String>,
    /// Items not shown because of the per-card limit.
    pub more: usize,
    pub overdue: usize,
}

const COLORS: &[&str] = &["violet", "blue", "green", "amber", "red", "teal"];
const ROTATION: &[&str] = &["violet", "blue", "green", "amber"];

pub fn list_icon(list: &List) -> &'static str {
    if let Some(name) = list.icon.as_deref() {
        if let Some(found) = ICONS.iter().find(|i| **i == name.trim()) {
            return found;
        }
    }
    let t = list.title.to_lowercase();
    const KEYWORDS: &[(&[&str], &str)] = &[
        (&["inbox"], "inbox"),
        (&["paternity", "maternity", "baby", "parent"], "baby"),
        (&["ai", "llm", "tech"], "cpu"),
        (&["idea"], "lightbulb"),
        (&["home", "house", "maintenance"], "house"),
        (&["personal", "admin"], "user"),
        (&["shopping", "errand", "grocer"], "shopping-cart"),
        (&["work", "job", "career"], "briefcase"),
        (&["health", "fitness"], "heart"),
        (&["finance", "money", "budget"], "wallet"),
        (&["gift"], "gift"),
    ];
    let words: Vec<&str> = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    for (keys, icon) in KEYWORDS {
        if keys.iter().any(|k| words.iter().any(|w| *w == *k || (k.len() >= 4 && w.starts_with(k)))) {
            return icon;
        }
    }
    "list-checks"
}

pub fn list_color(list: &List, position: usize) -> &'static str {
    list.color
        .as_deref()
        .and_then(|c| COLORS.iter().find(|x| **x == c.trim().to_lowercase()))
        .copied()
        .unwrap_or(ROTATION[position % ROTATION.len()])
}

fn item_vm(item: &crate::lists::ListItem, today: NaiveDate) -> ListItemVm {
    let soon = today.checked_add_days(Days::new(3)).unwrap_or(today);
    let due_class = match item.due {
        Some(d) if !item.done && d < today => "due-overdue",
        Some(d) if !item.done && d <= soon => "due-soon",
        _ => "due-later",
    };
    ListItemVm {
        index: item.index,
        text: item.text.clone(),
        done: item.done,
        due_label: item.due.map(short_date),
        due_date: item.due.map(|date| date.to_string()).unwrap_or_default(),
        due_class,
    }
}

/// A card: open items first (overdue/soonest due first), then checked ones.
pub fn list_card(list: &List, position: usize, today: NaiveDate, limit: Option<usize>) -> ListCardVm {
    let mut open: Vec<_> = list.open().collect();
    open.sort_by_key(|i| (i.due.is_none(), i.due, i.index));
    let done: Vec<_> = list.items.iter().filter(|i| i.done && !i.archived).collect();
    let all: Vec<ListItemVm> = open.iter().chain(done.iter()).map(|i| item_vm(i, today)).collect();
    let total = open.len() + done.len();
    let shown = all.len().min(limit.unwrap_or(usize::MAX));
    ListCardVm {
        id: list.id.clone(),
        title: list.title.clone(),
        icon: list_icon(list),
        color: list_color(list, position),
        open_count: open.len(),
        total,
        pct: if total == 0 { 0 } else { (done.len() * 100 / total) as u32 },
        more: all.len() - shown,
        items: all.into_iter().take(shown).collect(),
        archived: if limit.is_none() {
            list.items.iter().filter(|item| item.archived).map(|item| item_vm(item, today)).collect()
        } else {
            Vec::new()
        },
        earlier: None,
        later: None,
        overdue: list.overdue(today),
    }
}

pub fn dashboard_lists(lists: &[List], order: &[String], today: NaiveDate) -> Vec<ListCardVm> {
    let default: Vec<_> = lists.iter().collect();
    let positions: std::collections::HashMap<_, _> = crate::lists::dashboard_visible(&default, today)
        .enumerate()
        .map(|(i, list)| (list.id.as_str(), i))
        .collect();
    let sorted = crate::lists::dashboard_order(lists, order);
    let visible: Vec<_> = crate::lists::dashboard_visible(&sorted, today).collect();
    visible
        .iter()
        .enumerate()
        .map(|(i, list)| {
            let mut card = list_card(list, positions[list.id.as_str()], today, Some(6));
            card.earlier = i.checked_sub(1).map(|prev| visible[prev].id.clone());
            card.later = visible.get(i + 1).map(|next| next.id.clone());
            card
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lists::parse_list;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn card_orders_open_by_due_then_done() {
        let l = parse_list(
            "p",
            "---\ntitle: Paternity Leave\n---\n- [ ] no due\n- [ ] later (due 2026-12-20)\n- [x] done one\n- [ ] overdue (due 2026-11-01)\n- [ ] soon (due 2026-11-27)\n## Done\n- [x] old\n",
        )
        .unwrap();
        let c = list_card(&l, 0, d(2026, 11, 25), Some(4));
        let got: Vec<_> = c.items.iter().map(|i| (i.text.as_str(), i.due_class)).collect();
        assert_eq!(got, [("overdue", "due-overdue"), ("soon", "due-soon"), ("later", "due-later"), ("no due", "due-later")]);
        assert_eq!((c.open_count, c.total, c.more, c.pct, c.overdue), (4, 5, 1, 20, 1));
        assert_eq!((c.icon, c.color), ("baby", "violet"));
    }

    #[test]
    fn icons_and_colors() {
        let ai = parse_list("ai", "---\ntitle: AI Project Ideas\ncolor: Amber\n---\n").unwrap();
        assert_eq!((list_icon(&ai), list_color(&ai, 0)), ("cpu", "amber"));
        let x = parse_list("x", "---\ntitle: Misc\ncolor: plaid\n---\n").unwrap();
        assert_eq!((list_icon(&x), list_color(&x, 1)), ("list-checks", "blue"));
    }

    #[test]
    fn dashboard_includes_unpinned_lists_with_overdue_items() {
        let a = parse_list("a", "---\ntitle: A\npinned: true\n---\n").unwrap();
        let b = parse_list("b", "---\ntitle: B\n---\n- [ ] late (due 2026-01-01)\n").unwrap();
        let c = parse_list("c", "---\ntitle: C\n---\n- [ ] fine\n").unwrap();
        let ids: Vec<_> = dashboard_lists(&[a, b, c], &[], d(2026, 2, 1)).into_iter().map(|l| l.id).collect();
        assert_eq!(ids, ["a", "b"]);
    }

    #[test]
    fn dashboard_shows_pinned_or_all() {
        let a = parse_list("a", "---\ntitle: A\npinned: true\n---\n").unwrap();
        let b = parse_list("b", "---\ntitle: B\n---\n").unwrap();
        assert_eq!(dashboard_lists(&[a.clone(), b.clone()], &[], d(2026, 1, 1)).len(), 1);
        assert_eq!(dashboard_lists(&[b], &[], d(2026, 1, 1)).len(), 1);
    }
}

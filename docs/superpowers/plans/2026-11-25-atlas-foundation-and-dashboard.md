# Atlas Foundation + Dashboard Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A running `atlas.exe` that opens a dark "cyber" dashboard window showing every recurring obligation with escalating urgency, lets the owner complete/undo/snooze/create/edit/delete them, and keeps all data as plain Markdown files plus a generated `INDEX.md` for LLMs.

**Architecture:** One Rust package with a library (`atlas`) and a thin binary. An axum server on `127.0.0.1:7878` renders askama templates, refreshed in place by htmx when a Server-Sent Event says data changed. The files in `data/` are the only source of truth; a file watcher picks up outside edits (LLM, text editor), and every UI write is an atomic file write.

**Tech Stack:** Rust 1.90 (stable), axum 0.8, tokio, askama 0.14, serde + serde_yaml_ng, chrono, notify-debouncer-mini, rust-embed, tower (tests), tempfile (tests), htmx 2.0.x (vendored), vanilla JS/CSS.

**Spec:** `docs/superpowers/specs/2026-11-25-atlas-design.md` (this plan covers delivery phases 1–2: §6, §7.1–7.3, §7.7, §8, §9 dashboard + recurring pages).

## Global Constraints

- Localhost only: bind `127.0.0.1`, default port `7878`. No auth.
- Dark-only UI. All colors/radii/fonts/glow defined as CSS custom properties in `assets/theme.css`; no hard-coded colors elsewhere.
- No Node/npm build step. Frontend assets are vendored static files embedded via rust-embed.
- Files in `data/` are the single source of truth; the server keeps no state that is not on disk.
- Every write to `data/` is atomic (write `*.tmp` in the same directory, then rename).
- UI edits change only the front-matter lines they touch; unknown keys, comments, body, and line endings (LF or CRLF) are preserved.
- `data/` is git-ignored by the code repo and versioned as its own local git repo (auto-commit).
- Continuous animation (overdue pulse) runs only while the window is focused and visible; `prefers-reduced-motion` disables it. No polling from the page; updates arrive via SSE.
- Overdue/late items cannot be dismissed — only completed or snoozed to an explicit date.
- Recurring item ids are file stems matching `^[a-z0-9-]{1,80}$`; anything else is a 404.

## Review Focus

1. A recurring file hand- or LLM-edited into invalid YAML or an unparseable schedule → the dashboard still loads, the bad file is listed visibly with its error, and other items work (tests in Task 5 and Task 12).
2. Files saved by Windows editors with CRLF line endings and/or a UTF-8 BOM → parse correctly, and edits keep CRLF (tests in Task 4).
3. Atlas writing `INDEX.md`, `log/`, `.git/`, or `*.tmp` must not cause a watcher → regenerate → write loop; `INDEX.md` is rewritten only when its content changes (tests in Task 7 and Task 8).
4. Accidental check-off → Undo restores the exact previous `last_done` (or removes it if there was none) (tests in Task 6 and Task 12).
5. Launching `atlas.exe` a second time while it is already running → just opens the window again, no error (test in Task 10).

---

## File Structure

```
Cargo.toml
atlas.toml                      # committed default config: data_dir = "data", port = 7878, open_window = true
src/
  main.rs                       # CLI arg parsing, single-instance check, run server, open window
  lib.rs                        # pub mod declarations
  config.rs                     # Config load/defaults
  recurrence.rs                 # Schedule grammar + occurrence math
  urgency.rs                    # Status computation (target/lead/hard due/snooze/done)
  frontmatter.rs                # split / set_field / remove_field / yaml_str (line-preserving)
  model.rs                      # RecurringItem, Kind, NewRecurring, LoadError, Snapshot
  store.rs                      # load_all, writes (complete/undo/snooze/create/update/delete), layout+seed, log
  index.rs                      # INDEX.md rendering + write-if-changed
  autosave.rs                   # data/ git auto-commit
  launch.rs                     # Edge app-window launch, health probe
  server/
    mod.rs                      # AppState, Clock, router(), run()
    watch.rs                    # file watcher, relevance filter, minute tick
    events.rs                   # SSE endpoint
    assets.rs                   # embedded static files
    views.rs                    # view models: Ring, CardVm, DashboardVm, build_dashboard()
    dashboard.rs                # dashboard + action handlers
    recurring.rs                # recurring list + forms handlers
assets/
  theme.css  app.css  app.js  htmx.min.js  fonts/Inter-Variable.woff2  fonts/JetBrainsMono-Variable.woff2
templates/
  base.html  macros.html  dashboard.html  partials/dashboard_main.html  partials/card.html
  partials/toast.html  recurring_list.html  recurring_form.html
data_templates/
  README.md                     # schema guide copied into data/README.md (include_str!)
  seed/*.md                     # first-run seed items
tests/
  http_dashboard.rs  http_recurring.rs  http_infra.rs
```

Unit tests live in `#[cfg(test)] mod tests` inside each `src/*.rs`; HTTP tests live in `tests/`.

---

### Task 1: Project scaffold + config

**Files:**
- Create: `Cargo.toml`, `src/lib.rs`, `src/main.rs` (stub `fn main(){}` for now), `src/config.rs`, `atlas.toml`
- Modify: `.gitignore` (already has `/target`, `/data/`)

**Interfaces:**
- Produces:
  - `pub struct Config { pub data_dir: PathBuf, pub port: u16, pub open_window: bool }`
  - `impl Config { pub fn load(path: &Path) -> anyhow::Result<Config> }` — missing file → defaults; relative `data_dir` resolved against the config file's parent directory.
  - Defaults: `data_dir = <config dir>/data`, `port = 7878`, `open_window = true`.

- [ ] **Step 1: Create Cargo.toml** with package `atlas`, edition 2021, `[lib] path = "src/lib.rs"`, `[[bin]] name = "atlas"`. Dependencies: `axum = "0.8"`, `tokio = { version = "1", features = ["full"] }`, `askama = "0.14"`, `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`, `serde_yaml_ng = "0.10"`, `toml = "0.8"`, `chrono = { version = "0.4", features = ["serde"] }`, `notify-debouncer-mini = "0.6"`, `rust-embed = "8"`, `mime_guess = "2"`, `anyhow = "1"`, `thiserror = "2"`, `tracing = "0.1"`, `tracing-subscriber = "0.3"`, `tokio-stream = { version = "0.1", features = ["sync"] }`, `futures-util = "0.3"`. Dev: `tempfile = "3"`, `tower = { version = "0.5", features = ["util"] }`, `http-body-util = "0.1"`. (Builder may bump to the latest compatible minor versions.)

- [ ] **Step 2: Write failing tests in `src/config.rs`**

```rust
#[test] fn missing_file_gives_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let c = Config::load(&dir.path().join("atlas.toml")).unwrap();
    assert_eq!(c.data_dir, dir.path().join("data"));
    assert_eq!(c.port, 7878);
    assert!(c.open_window);
}
#[test] fn relative_data_dir_resolves_against_config_dir() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("atlas.toml"), "data_dir = \"mydata\"\nport = 9000\nopen_window = false\n").unwrap();
    let c = Config::load(&dir.path().join("atlas.toml")).unwrap();
    assert_eq!(c.data_dir, dir.path().join("mydata"));
    assert_eq!(c.port, 9000);
    assert!(!c.open_window);
}
#[test] fn absolute_data_dir_kept() { /* data_dir = "C:/elsewhere/data" → PathBuf::from("C:/elsewhere/data") */ }
#[test] fn invalid_toml_is_error() { /* "port = \"abc\"" → Err */ }
```

- [ ] **Step 3: Run** `cargo test config` — Expected: FAIL (Config not defined).
- [ ] **Step 4: Implement `Config::load`** (serde struct with all-optional fields, then fill defaults).
- [ ] **Step 5: Run** `cargo test config` — Expected: 4 passed.
- [ ] **Step 6: Create `atlas.toml`** with `data_dir = "data"`, `port = 7878`, `open_window = true`.
- [ ] **Step 7: Commit** `git add -A && git commit -m "feat: project scaffold and config"`

---

### Task 2: Recurrence grammar

**Files:** Create `src/recurrence.rs`

**Interfaces:**
- Produces:
  - `pub enum Unit { Days, Weeks, Months }`
  - `pub enum Schedule { Monthly { day: u32 }, Weekly { weekday: chrono::Weekday }, Yearly { month: u32, day: u32 }, Every { n: u32, unit: Unit, from: NaiveDate }, Once { date: NaiveDate } }` (derive Debug, Clone, PartialEq)
  - `impl FromStr for Schedule { type Err = ScheduleError }` (`ScheduleError(String)` with Display = human message)
  - `impl Schedule { pub fn next_on_or_after(&self, d: NaiveDate) -> Option<NaiveDate>; pub fn default_lead(&self) -> u32 }`

Grammar (case-insensitive, whitespace-tolerant): `monthly <1-31>`, `weekly <mon|tue|wed|thu|fri|sat|sun>`, `yearly <MM-DD>`, `every <N≥1> <day|days|week|weeks|month|months> from <YYYY-MM-DD>`, `once <YYYY-MM-DD>`.

Rules: day-of-month clamps to month end; `yearly 02-29` clamps to 02-28 in non-leap years; `every N months` occurrences are `from + k·N months` computed from the anchor (clamped), never chained; occurrences of `every` before `from` don't exist. `default_lead`: Monthly 7, Weekly 2, Yearly 14, Once 7, Every Months n≥2 → 14, Every Months n=1 → 7, Every Weeks → 2 if n=1 else 7, Every Days → 2 if n≤7 else 7.

- [ ] **Step 1: Write failing tests** (use helper `d(y,m,day)`):

```rust
#[test] fn parses_all_forms() {
    assert_eq!("monthly 1".parse::<Schedule>().unwrap(), Schedule::Monthly{day:1});
    assert_eq!("  Monthly   10 ".parse::<Schedule>().unwrap(), Schedule::Monthly{day:10});
    assert_eq!("weekly mon".parse::<Schedule>().unwrap(), Schedule::Weekly{weekday:Weekday::Mon});
    assert_eq!("yearly 04-15".parse::<Schedule>().unwrap(), Schedule::Yearly{month:4,day:15});
    assert_eq!("every 6 months from 2026-06-01".parse::<Schedule>().unwrap(),
               Schedule::Every{n:6,unit:Unit::Months,from:d(2026,6,1)});
    assert_eq!("once 2026-12-24".parse::<Schedule>().unwrap(), Schedule::Once{date:d(2026,12,24)});
}
#[test] fn rejects_bad_input() {
    for s in ["", "monthly 0", "monthly 32", "fortnightly", "weekly funday", "yearly 13-01",
              "every 0 months from 2026-01-01", "every 2 months", "once tomorrow"] {
        assert!(s.parse::<Schedule>().is_err(), "{s}");
    }
}
#[test] fn monthly_clamps_to_month_end() {
    let s: Schedule = "monthly 31".parse().unwrap();
    assert_eq!(s.next_on_or_after(d(2026,2,1)), Some(d(2026,2,28)));
    assert_eq!(s.next_on_or_after(d(2026,3,1)), Some(d(2026,3,31)));
}
#[test] fn monthly_same_day_counts() {
    let s: Schedule = "monthly 1".parse().unwrap();
    assert_eq!(s.next_on_or_after(d(2026,12,1)), Some(d(2026,12,1)));
    assert_eq!(s.next_on_or_after(d(2026,12,2)), Some(d(2027,1,1)));
}
#[test] fn weekly_next() { /* weekly mon from Wed 2026-11-25 → 2026-11-30 */ }
#[test] fn yearly_next_and_leap_clamp() {
    /* yearly 04-15 from 2026-11-25 → 2027-04-15; yearly 02-29 from 2027-01-01 → 2027-02-28; from 2028-01-01 → 2028-02-29 */
}
#[test] fn every_months_anchor_based() {
    let s: Schedule = "every 6 months from 2026-06-01".parse().unwrap();
    assert_eq!(s.next_on_or_after(d(2026,11,25)), Some(d(2026,12,1)));
    assert_eq!(s.next_on_or_after(d(2026,6,1)), Some(d(2026,6,1)));
    assert_eq!(s.next_on_or_after(d(2026,1,1)), Some(d(2026,6,1)));
    let m: Schedule = "every 1 month from 2026-01-31".parse().unwrap();
    assert_eq!(m.next_on_or_after(d(2026,3,1)), Some(d(2026,3,31)));
}
#[test] fn every_weeks() { /* every 2 weeks from 2026-11-02, on_or_after 2026-11-17 → 2026-11-30 */ }
#[test] fn once_after_date_is_none() { /* once 2026-12-24: on_or_after 2026-12-24 → Some, 2026-12-25 → None */ }
#[test] fn default_leads() { /* monthly 7, weekly 2, yearly 14, every 6 months 14 */ }
```

- [ ] **Step 2: Run** `cargo test recurrence` — Expected: FAIL.
- [ ] **Step 3: Implement** parser and `next_on_or_after`. For `Every`, compute k = smallest k ≥ 0 with occurrence(k) ≥ d (estimate k from the day/month difference, then step forward).
- [ ] **Step 4: Run** `cargo test recurrence` — Expected: all pass.
- [ ] **Step 5: Commit** `git commit -am "feat: recurrence grammar"` (add new files first).

---

### Task 3: Urgency engine

**Files:** Create `src/urgency.rs`

**Interfaces:**
- Consumes: `Schedule::next_on_or_after`, `Schedule::default_lead` (Task 2)
- Produces:
  - `pub enum Status { Upcoming, Soon, Today, Late, Overdue, Snoozed, Done }` (Debug, Clone, Copy, PartialEq, Eq, Ord by severity: Overdue < Late < Today < Soon < Snoozed < Upcoming < Done) plus `pub fn css_class(&self) -> &'static str` returning lowercase names.
  - `pub struct Rules<'a> { pub schedule: &'a Schedule, pub target: i32, pub lead: u32 }`
  - `pub struct Evaluation { pub status: Status, pub due: Option<NaiveDate>, pub target_date: Option<NaiveDate>, pub hard_due: Option<NaiveDate>, pub days_to_target: Option<i64>, pub days_overdue: Option<i64> }`
  - `pub fn evaluate(rules: &Rules, last_done: Option<NaiveDate>, snooze_until: Option<NaiveDate>, today: NaiveDate) -> Evaluation`

Algorithm (this is the decision the tests pin):
- For an occurrence D: `target_date = D - target days`, `hard_due = max(D, target_date)`, `window_open = target_date - lead days`.
- A completion on date `L` covers occurrence D iff `L >= window_open(D)`.
- **Current occurrence:** if `last_done = Some(L)`: the first occurrence D (iterating `next_on_or_after` from `L - 400 days`, max 2000 steps) that is not covered by L, i.e. `window_open(D) > L`. If `last_done = None`: `Once` → its date; otherwise `next_on_or_after(today)`. If none exists → status `Done`, all dates `None`.
- **Previous occurrence:** the last occurrence covered by L (the one just before the current).
- Status in order: snooze active (`today < snooze_until`) and base status would be Soon/Today/Late/Overdue → `Snoozed`; `today > hard_due` → `Overdue` (`days_overdue = today - hard_due`); `today > target_date` → `Late`; `today == target_date` → `Today`; `today >= window_open` → `Soon`; else if previous occurrence exists and `previous.hard_due >= today` → `Done`; else `Upcoming`.
- `days_to_target = target_date - today`.

- [ ] **Step 1: Write failing tests.** Fixtures: `electric = Rules{ monthly 10, target 9, lead 7 }`, `mortgage = Rules{ monthly 1, target 0, lead 7 }`, `car = Rules{ monthly 13, target -2, lead 7 }`.

```rust
#[test] fn electric_cycle() {
    let e = |last, today| evaluate(&electric(), last, None, today);
    let r = e(Some(d(2026,11,1)), d(2026,11,20));
    assert_eq!((r.status, r.due, r.target_date, r.days_to_target),
               (Status::Upcoming, Some(d(2026,12,10)), Some(d(2026,12,1)), Some(11)));
    assert_eq!(e(Some(d(2026,11,1)), d(2026,11,25)).status, Status::Soon);
    assert_eq!(e(Some(d(2026,11,1)), d(2026,12,1)).status, Status::Today);
    assert_eq!(e(Some(d(2026,11,1)), d(2026,12,5)).status, Status::Late);
    let o = e(Some(d(2026,11,1)), d(2026,12,11));
    assert_eq!((o.status, o.days_overdue), (Status::Overdue, Some(1)));
    let done = e(Some(d(2026,12,1)), d(2026,12,2));
    assert_eq!((done.status, done.due), (Status::Done, Some(d(2027,1,10))));
    assert_eq!(e(Some(d(2026,12,1)), d(2026,12,11)).status, Status::Upcoming);
}
#[test] fn mortgage_has_no_late_band() {
    let r = evaluate(&mortgage(), Some(d(2026,11,1)), None, d(2026,12,2));
    assert_eq!((r.status, r.hard_due, r.days_overdue), (Status::Overdue, Some(d(2026,12,1)), Some(1)));
}
#[test] fn verify_target_after_due() {
    let r = evaluate(&car(), Some(d(2026,11,15)), None, d(2026,12,14));
    assert_eq!((r.status, r.due, r.target_date), (Status::Soon, Some(d(2026,12,13)), Some(d(2026,12,15))));
    assert_eq!(evaluate(&car(), Some(d(2026,11,15)), None, d(2026,12,16)).status, Status::Overdue);
}
#[test] fn no_history_uses_next_occurrence() {
    assert_eq!(evaluate(&mortgage(), None, None, d(2026,11,25)).status, Status::Soon);
    assert_eq!(evaluate(&electric(), None, None, d(2026,12,5)).status, Status::Late);
}
#[test] fn once_never_done_past_date_is_overdue_and_done_once_completed() {
    let s: Schedule = "once 2026-11-01".parse().unwrap();
    let r = Rules{ schedule:&s, target:0, lead:7 };
    assert_eq!(evaluate(&r, None, None, d(2026,11,25)).status, Status::Overdue);
    assert_eq!(evaluate(&r, Some(d(2026,11,2)), None, d(2026,11,25)).status, Status::Done);
}
#[test] fn very_old_last_done_is_overdue_from_first_missed() {
    let r = evaluate(&mortgage(), Some(d(2025,1,1)), None, d(2026,11,25));
    assert_eq!((r.status, r.hard_due), (Status::Overdue, Some(d(2025,2,1))));
}
#[test] fn snooze_hides_escalation_until_date() {
    assert_eq!(evaluate(&electric(), Some(d(2026,11,1)), Some(d(2026,12,20)), d(2026,12,11)).status, Status::Snoozed);
    assert_eq!(evaluate(&electric(), Some(d(2026,11,1)), Some(d(2026,12,20)), d(2026,12,20)).status, Status::Overdue);
    assert_eq!(evaluate(&electric(), Some(d(2026,11,1)), Some(d(2026,12,20)), d(2026,11,20)).status, Status::Upcoming);
}
```

- [ ] **Step 2: Run** `cargo test urgency` — Expected: FAIL.
- [ ] **Step 3: Implement** `evaluate` per the algorithm above.
- [ ] **Step 4: Run** `cargo test urgency` — Expected: all pass.
- [ ] **Step 5: Commit** `feat: urgency engine`

---

### Task 4: Line-preserving front matter

**Files:** Create `src/frontmatter.rs`

**Interfaces:**
- Produces:
  - `pub fn split(text: &str) -> (Option<&str>, &str)` — strips a leading UTF-8 BOM; front matter is the text between a first line `---` and the next line `---` (LF or CRLF). Returns `(yaml, body)`.
  - `pub fn set_field(text: &str, key: &str, value: &str) -> String` — replaces the first top-level `key:` line in front matter, or inserts `key: value` before the closing `---`; creates a front matter block if none exists. Uses the file's existing line ending (CRLF if the text contains `\r\n`).
  - `pub fn remove_field(text: &str, key: &str) -> String`
  - `pub fn set_body(text: &str, body: &str) -> String`
  - `pub fn yaml_str(s: &str) -> String` — always a double-quoted YAML string with `\` and `"` escaped and newlines as `\n`.

- [ ] **Step 1: Write failing tests**

```rust
#[test] fn split_basic_and_none() {
    assert_eq!(split("---\na: 1\n---\nbody\n"), (Some("a: 1\n"), "body\n"));
    assert_eq!(split("just text"), (None, "just text"));
}
#[test] fn split_crlf_and_bom() {
    assert_eq!(split("\u{feff}---\r\na: 1\r\n---\r\nbody"), (Some("a: 1\r\n"), "body"));
}
#[test] fn set_field_replaces_only_that_line() {
    let src = "---\ntitle: X\n# keep me\nlast_done: 2026-11-01\naccount: 99\n---\nnotes\n";
    assert_eq!(set_field(src, "last_done", "2026-12-01"),
               "---\ntitle: X\n# keep me\nlast_done: 2026-12-01\naccount: 99\n---\nnotes\n");
}
#[test] fn set_field_inserts_and_preserves_crlf() {
    assert_eq!(set_field("---\r\ntitle: X\r\n---\r\nb", "lead", "3"), "---\r\ntitle: X\r\nlead: 3\r\n---\r\nb");
}
#[test] fn set_field_creates_block() { assert_eq!(set_field("body", "a", "1"), "---\na: 1\n---\nbody"); }
#[test] fn set_field_ignores_nested_keys_and_body() {
    let src = "---\nmeta:\n  last_done: x\n---\nlast_done: in body\n";
    assert_eq!(set_field(src, "last_done", "y"), "---\nmeta:\n  last_done: x\nlast_done: y\n---\nlast_done: in body\n");
}
#[test] fn remove_field_works() { /* removes the line; no-op when absent */ }
#[test] fn yaml_str_roundtrips() {
    let v: serde_yaml_ng::Value = serde_yaml_ng::from_str(&format!("t: {}", yaml_str("Pay: \"mortgage\" \\ now"))).unwrap();
    assert_eq!(v["t"].as_str().unwrap(), "Pay: \"mortgage\" \\ now");
}
```

- [ ] **Step 2: Run** `cargo test frontmatter` — Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test frontmatter` — Expected: all pass.
- [ ] **Step 5: Commit** `feat: line-preserving front matter editing`

---

### Task 5: Model + store loading + data layout/seed

**Files:** Create `src/model.rs`, `src/store.rs`, `data_templates/README.md`, `data_templates/seed/mortgage.md`, `electric.md`, `car-payment-verify.md`, `statements.md`

**Interfaces:**
- Consumes: `Schedule` (Task 2), `frontmatter::split` (Task 4)
- Produces:
  - `pub enum Kind { Task, Verify }` (serde lowercase; default Task)
  - `pub struct RecurringItem { pub id: String, pub path: PathBuf, pub title: String, pub category: String, pub kind: Kind, pub schedule: Schedule, pub schedule_raw: String, pub target: i32, pub lead: u32 /* resolved: explicit or default_lead */, pub last_done: Option<NaiveDate>, pub snooze_until: Option<NaiveDate>, pub amount: Option<f64>, pub link: Option<String>, pub body: String }`
  - `pub struct LoadError { pub rel_path: String /* e.g. "recurring/x.md", forward slashes */, pub message: String }`
  - `pub struct Snapshot { pub recurring: Vec<RecurringItem>, pub errors: Vec<LoadError> }`
  - `pub fn is_valid_id(id: &str) -> bool` — `^[a-z0-9-]{1,80}$`
  - `pub struct Store { root: PathBuf }`, `Store::new(root) -> Store`, `pub fn root(&self) -> &Path`
  - `pub fn ensure_layout(&self) -> io::Result<()>` — creates `recurring/ lists/ notes/ calendar/ log/`; writes `README.md` from `data_templates/README.md` if missing; if `.atlas-seeded` is absent, copies the seed files into `recurring/` (only those not already present) and creates `.atlas-seeded`.
  - `pub fn load_all(&self) -> Snapshot` — reads `recurring/*.md` (top-level only, `.md` only, sorted by id); a file failing to parse becomes a `LoadError` and never aborts loading.
- Defaults when a key is missing: `title` = id, `category` = "General", `kind` = task, `target` = 0, `lead` = `schedule.default_lead()`. Missing/invalid `schedule` → LoadError `"schedule: <reason>"`.

Seed contents (front matter only; body is one line of guidance):
- `mortgage.md`: title "Mortgage", category Bills, schedule `monthly 1`, target 0
- `electric.md`: title "Electric", category Bills, schedule `monthly 10`, target 9
- `car-payment-verify.md`: title "Verify car payment went through", category Bills, kind verify, schedule `monthly 13`, target -2
- `statements.md`: title "Download bank & credit card statements", category Finance, schedule `every 6 months from 2026-12-01`, target 0, lead 14

`data_templates/README.md`: the schema guide for LLMs and humans. It covers the folder layout, the full recurring front-matter key table (from spec §7.3), the recurrence grammar, urgency semantics (target/lead/hard due/verify), the rule that `INDEX.md` and `log/` are generated, and the instruction "read INDEX.md first". Keep it under ~120 lines.

- [ ] **Step 1: Write failing tests in `src/store.rs`**

```rust
#[test] fn ensure_layout_creates_dirs_readme_and_seed_once() {
    let t = tempfile::tempdir().unwrap(); let s = Store::new(t.path().to_path_buf());
    s.ensure_layout().unwrap();
    for dir in ["recurring","lists","notes","calendar","log"] { assert!(t.path().join(dir).is_dir()); }
    assert!(t.path().join("README.md").is_file());
    assert_eq!(s.load_all().recurring.len(), 4);
    std::fs::remove_file(t.path().join("recurring/mortgage.md")).unwrap();
    s.ensure_layout().unwrap();
    assert_eq!(s.load_all().recurring.len(), 3); // not reseeded
}
#[test] fn loads_fields_and_defaults() {
    // write recurring/electric.md: title Electric, category Bills, schedule "monthly 10", target 9, last_done 2026-11-01, amount 120.5
    // assert id "electric", target 9, lead 7 (default), last_done Some(2026-11-01), amount Some(120.5), kind Task
    // write recurring/bare.md with only "schedule: weekly mon" → title "bare", category "General", lead 2
}
#[test] fn bad_files_become_errors_not_failures() {
    // recurring/good.md valid; recurring/bad-yaml.md "---\ntitle: [unclosed\n---\n"; recurring/bad-sched.md schedule "fortnightly"
    let snap = s.load_all();
    assert_eq!(snap.recurring.len(), 1);
    assert_eq!(snap.errors.len(), 2);
    assert!(snap.errors.iter().any(|e| e.rel_path == "recurring/bad-sched.md" && e.message.starts_with("schedule:")));
}
#[test] fn ignores_non_md_and_subfolders() { /* notes.txt and recurring/sub/x.md not loaded */ }
#[test] fn crlf_bom_file_loads() { /* "\u{feff}---\r\ntitle: X\r\nschedule: monthly 1\r\n---\r\n" loads */ }
#[test] fn id_validation() {
    assert!(is_valid_id("car-payment-verify"));
    for bad in ["", "../x", "A", "a b", "a.md", &"a".repeat(81)] { assert!(!is_valid_id(bad)); }
}
```

- [ ] **Step 2: Run** `cargo test store` — Expected: FAIL.
- [ ] **Step 3: Implement** model types, `ensure_layout` (seed + README embedded via `include_str!`), and `load_all` (front matter via `split`, parsed with serde_yaml_ng into a private all-`Option` struct; dates as `NaiveDate`).
- [ ] **Step 4: Run** `cargo test store` — Expected: all pass.
- [ ] **Step 5: Commit** `feat: recurring model, store loading, data layout and seed`

---

### Task 6: Store writes + completion log

**Files:** Modify `src/store.rs`, `src/model.rs`

**Interfaces:**
- Consumes: `set_field`, `remove_field`, `set_body`, `yaml_str` (Task 4); `Schedule: FromStr` (Task 2)
- Produces:
  - `pub struct NewRecurring { pub title: String, pub category: String, pub kind: Kind, pub schedule: String, pub target: i32, pub lead: Option<u32>, pub amount: Option<f64>, pub link: Option<String>, pub notes: String }`
  - `pub enum StoreError { NotFound, Invalid(String), Io(io::Error) }` (thiserror)
  - On `Store`:
    - `fn complete(&self, id: &str, on: NaiveDate) -> Result<Option<NaiveDate>, StoreError>` — returns the previous `last_done`; sets `last_done`, removes `snooze_until`, appends to the log.
    - `fn undo_complete(&self, id: &str, prev: Option<NaiveDate>) -> Result<(), StoreError>` — sets or removes `last_done`.
    - `fn snooze(&self, id: &str, until: NaiveDate) -> Result<(), StoreError>`
    - `fn create(&self, new: &NewRecurring) -> Result<String, StoreError>` — returns the new id.
    - `fn update(&self, id: &str, new: &NewRecurring) -> Result<(), StoreError>`
    - `fn delete(&self, id: &str) -> Result<(), StoreError>` — moves the file to `.trash/<id>-<YYYYMMDDHHMMSS>.md`.
  - `pub fn write_atomic(path: &Path, contents: &str) -> io::Result<()>`
  - `pub fn slugify(title: &str) -> String` — lowercase; runs of non-`[a-z0-9]` become `-`; trimmed; truncated to 60 chars; empty → `"item"`.
- Validation (→ `Invalid`): empty title; schedule that fails to parse (message = parse error); `lead` > 365; `|target|` > 60. Invalid id → `NotFound`.
- Log line appended to `log/YYYY-MM.jsonl` (month of `on`): `{"date":"2026-12-01","id":"electric","title":"Electric","kind":"task","prev_last_done":"2026-11-01"}` (`prev_last_done` is `null` when none).
- `create` writes keys in this order: title, category, kind, schedule, target, lead (only if Some), amount (if Some), link (if Some); title/category/link via `yaml_str`; body = notes. `update` uses `set_field`/`remove_field` per key plus `set_body`, so unknown keys survive.

- [ ] **Step 1: Write failing tests**

```rust
#[test] fn complete_sets_date_clears_snooze_and_logs() {
    // electric.md has last_done 2026-11-01 and snooze_until 2026-12-20 and body "acct ends 42\n"
    let prev = s.complete("electric", d(2026,12,1)).unwrap();
    assert_eq!(prev, Some(d(2026,11,1)));
    let txt = read("recurring/electric.md");
    assert!(txt.contains("last_done: 2026-12-01") && !txt.contains("snooze_until") && txt.ends_with("acct ends 42\n"));
    let log = read("log/2026-12.jsonl");
    let v: serde_json::Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    assert_eq!(v["prev_last_done"], "2026-11-01"); assert_eq!(v["id"], "electric");
}
#[test] fn undo_restores_previous_or_removes() {
    let prev = s.complete("electric", d(2026,12,1)).unwrap();
    s.undo_complete("electric", prev).unwrap();
    assert_eq!(s.load_all().recurring[0].last_done, Some(d(2026,11,1)));
    // item with no last_done: complete then undo(None) → field absent from file
}
#[test] fn create_slugs_and_dedupes() {
    let n = NewRecurring{ title:"Water bill".into(), category:"Bills".into(), kind:Kind::Task,
        schedule:"monthly 20".into(), target:0, lead:None, amount:Some(45.0), link:None, notes:"".into() };
    assert_eq!(s.create(&n).unwrap(), "water-bill");
    assert_eq!(s.create(&n).unwrap(), "water-bill-2");
    let it = s.load_all().recurring.into_iter().find(|i| i.id=="water-bill").unwrap();
    assert_eq!((it.title.as_str(), it.amount), ("Water bill", Some(45.0)));
}
#[test] fn create_rejects_bad_schedule() { /* schedule "sometimes" → Err(Invalid(msg)) and no file written */ }
#[test] fn update_preserves_unknown_keys_and_replaces_body() {
    // file has "account: 1234" → after update title changed, account still present, body == new notes
}
#[test] fn delete_moves_to_trash() { /* file gone from recurring/, one file in .trash/ starting "electric-" */ }
#[test] fn unknown_or_invalid_id_is_not_found() {
    assert!(matches!(s.complete("nope", d(2026,1,1)), Err(StoreError::NotFound)));
    assert!(matches!(s.complete("../README", d(2026,1,1)), Err(StoreError::NotFound)));
}
#[test] fn slugify_cases() {
    assert_eq!(slugify("Pay: Mortgage!!"), "pay-mortgage");
    assert_eq!(slugify("???"), "item");
}
```

- [ ] **Step 2: Run** `cargo test store` — Expected: new tests FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test` — Expected: all pass.
- [ ] **Step 5: Commit** `feat: store writes, undo, completion log`

---

### Task 7: INDEX.md generation

**Files:** Create `src/index.rs`

**Interfaces:**
- Consumes: `Snapshot`, `RecurringItem` (Task 5); `evaluate`, `Rules`, `Status` (Task 3)
- Produces:
  - `pub fn evaluate_item(item: &RecurringItem, today: NaiveDate) -> Evaluation` (also used by views)
  - `pub fn render_index(snap: &Snapshot, today: NaiveDate) -> String`
  - `pub fn write_index_if_changed(root: &Path, content: &str) -> io::Result<bool>` (atomic write; returns false and doesn't touch the file when identical)

Exact format (sections always present, `(0)` when empty, items sorted by date ascending, ties by title, except Overdue, which sorts most days overdue first; dates `YYYY-MM-DD`):

```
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
## Load errors (0)
```

Line formats: Overdue `(due {hard_due}, {n}d overdue)`; Past target `(target {t}, hard due {h})`; Due within 7 days (Today+Soon) `(target {t})` plus `, hard due {h}` when h ≠ t; Snoozed `(snoozed until {s}, hard due {h})`; Upcoming 30 days = Upcoming with target ≤ today+30 `(target {t})`; Done this cycle `(next target {t})`; Load errors `- {rel_path} — {message}`.

- [ ] **Step 1: Write failing tests:**
  - `render_index_matches_golden`: builds a Snapshot by hand for today 2026-11-25 and asserts string equality with the example above. The four seed items use: statements `last_done 2025-12-01`, mortgage and electric `last_done 2026-11-01`, car verify `last_done 2026-11-15`.
  - `render_index_lists_errors`: one `LoadError{rel_path:"recurring/bad.md", message:"schedule: unknown form"}` → contains `## Load errors (1)\n- recurring/bad.md — schedule: unknown form`. `write_if_changed_skips_identical` (first call true, second false, mtime unchanged).
- [ ] **Step 2: Run** `cargo test index` — Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test index` — Expected: pass.
- [ ] **Step 5: Commit** `feat: generated INDEX.md`

---

### Task 8: Server core — state, router, assets, SSE, watcher, tick

**Files:** Create `src/server/mod.rs`, `src/server/assets.rs`, `src/server/events.rs`, `src/server/watch.rs`, `assets/htmx.min.js` (vendor htmx 2.0.4 from `https://unpkg.com/htmx.org@2.0.4/dist/htmx.min.js`), placeholder `assets/theme.css`, `assets/app.css`, `assets/app.js`; Test: `tests/http_infra.rs`

**Interfaces:**
- Consumes: `Store` (Tasks 5–6), `render_index`, `write_index_if_changed` (Task 7)
- Produces:
  - `pub trait Clock: Send + Sync { fn today(&self) -> NaiveDate; }`, `pub struct SystemClock;` (local date), `pub struct FixedClock(pub NaiveDate);`
  - `#[derive(Clone)] pub struct AppState { pub store: Arc<Store>, pub clock: Arc<dyn Clock>, pub changes: tokio::sync::broadcast::Sender<()> }`
  - `impl AppState { pub fn new(store: Store, clock: Arc<dyn Clock>) -> Self; pub fn notify_changed(&self) /* regenerate index, then send () */ }`
  - `pub fn router(state: AppState) -> axum::Router` — `GET /health` → `"atlas"`; `GET /assets/{*path}` (rust-embed `assets/`, content-type via mime_guess, `Cache-Control: no-cache`); `GET /events` SSE; page routes are added in Tasks 12–13.
  - `pub async fn serve(listener: tokio::net::TcpListener, state: AppState) -> anyhow::Result<()>` — spawns the watcher and tick, then runs axum.
  - `watch::is_relevant(rel: &Path) -> bool` — false for `INDEX.md`, anything under `.git/`, `log/`, `.trash/`, and files ending `.tmp`; true otherwise.
  - Watcher: notify-debouncer-mini with 300 ms debounce on `data/`, recursive; relevant events → `state.notify_changed()`.
  - Tick: every 60 s regenerate the index (write-if-changed); if `clock.today()` differs from the previous tick, send on `changes` (so statuses roll over at midnight).
  - SSE: each `changes` message → `event: changed\ndata: 1\n\n`; keep-alive every 30 s.

- [ ] **Step 1: Write failing tests**

```rust
// tests/http_infra.rs (helper app() builds AppState over a tempdir Store with FixedClock(2026-11-25))
#[tokio::test] async fn health_ok() { /* GET /health → 200, body "atlas" */ }
#[tokio::test] async fn serves_embedded_css() { /* GET /assets/theme.css → 200, content-type starts with "text/css" */ }
#[tokio::test] async fn missing_asset_404() { /* GET /assets/nope.css → 404 */ }
#[tokio::test] async fn sse_emits_changed() {
    // GET /events → content-type "text/event-stream"; call state.changes.send(()); read first body frame; contains "event: changed"
}
// src/server/watch.rs unit test
#[test] fn relevance_filter() {
    assert!(is_relevant(Path::new("recurring/mortgage.md")));
    for p in ["INDEX.md", ".git/index", "log/2026-11.jsonl", ".trash/x.md", "recurring/x.md.tmp"] {
        assert!(!is_relevant(Path::new(p)), "{p}");
    }
}
#[test] fn notify_changed_writes_index_once() { /* call twice with no data change: file mtime unchanged after second */ }
```

- [ ] **Step 2: Run** `cargo test --test http_infra` and `cargo test watch` — Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test` — Expected: all pass.
- [ ] **Step 5: Commit** `feat: server core with SSE, watcher, tick`

---

### Task 9: Data auto-save to a local git repo

**Files:** Create `src/autosave.rs`

**Interfaces:**
- Produces:
  - `pub fn git_available() -> bool`
  - `pub fn commit_all(root: &Path, message: &str) -> anyhow::Result<bool>` — if `root/.git` is missing, runs `git init`, then sets repo-local `user.name "Atlas"` and `user.email "atlas@localhost"`; runs `git add -A`, then commits only if `git status --porcelain` is non-empty; returns whether a commit was made. All git calls use `-C root` and `CREATE_NO_WINDOW` on Windows (`std::os::windows::process::CommandExt::creation_flags(0x08000000)`).
  - `pub fn spawn_autosave(root: PathBuf, rx: broadcast::Receiver<()>, debounce: Duration)` — after a change, waits until `debounce` (120 s in production) passes with no further changes, then commits `"atlas autosave"`. If git is unavailable, it logs one warning and returns.
- `serve` (Task 8) calls `spawn_autosave` and makes one startup commit.

- [ ] **Step 1: Write failing test** (returns early if `!git_available()`): `commit_all` in a tempdir with one file → true; second call → false; `git -C dir rev-list --count HEAD` == "1".
- [ ] **Step 2: Run** `cargo test autosave` — Expected: FAIL.
- [ ] **Step 3: Implement**, and wire it into `serve`.
- [ ] **Step 4: Run** `cargo test` — Expected: all pass.
- [ ] **Step 5: Commit** `feat: auto-commit data folder to local git`

---

### Task 10: Binary — single instance + Edge app window

**Files:** Create `src/launch.rs`; Modify `src/main.rs`

**Interfaces:**
- Consumes: `Config::load` (Task 1), `Store::ensure_layout` (Task 5), `serve`, `AppState`, `SystemClock` (Task 8)
- Produces:
  - `pub fn app_window_args(url: &str, profile_dir: &Path) -> Vec<String>` → `["--app=<url>", "--user-data-dir=<profile_dir>", "--window-size=1440,900", "--no-first-run"]`
  - `pub fn find_edge() -> Option<PathBuf>` — checks `%ProgramFiles(x86)%\Microsoft\Edge\Application\msedge.exe`, then `%ProgramFiles%\...`.
  - `pub fn open_window(url: &str)` — Edge with `app_window_args` and profile `%LOCALAPPDATA%\Atlas\edge-profile`; fallback `cmd /C start "" <url>`.
  - `pub fn probe_atlas(port: u16) -> bool` — raw `TcpStream` `GET /health HTTP/1.0` with a 1 s timeout; true iff the response body is `atlas`.
- `main`: args `--config <path>` (default `./atlas.toml`) and `--no-window`; init tracing; `ensure_layout`; bind `127.0.0.1:{port}`. On `AddrInUse`: if `probe_atlas` → `open_window` and exit 0, otherwise print "port {port} is in use by another program" and exit 1. On success: spawn the server, `open_window` if `open_window && !--no-window`, then await. In release builds: `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`.

- [ ] **Step 1: Write failing tests** in `src/launch.rs`: `app_window_args` exact vector for `("http://127.0.0.1:7878/", Path::new("C:/p"))`; `probe_atlas_true_for_atlas` (bind an ephemeral port, spawn `serve` with a tempdir store, `probe_atlas(port)` → true); `probe_atlas_false_for_other` (bind a plain TcpListener that replies `HTTP/1.0 200 OK\r\n\r\nnginx` → false); `probe_atlas_false_when_closed`.
- [ ] **Step 2: Run** `cargo test launch` — Expected: FAIL.
- [ ] **Step 3: Implement** `launch.rs` and `main.rs`.
- [ ] **Step 4: Run** `cargo test` — Expected: all pass. Then `cargo run`: the Edge app window opens on `http://127.0.0.1:7878/health` ("atlas" for now), and `data/` exists with README.md, INDEX.md, 4 seed files and `.git`. Run `cargo run` again in a second terminal: the window opens again and the process exits 0.
- [ ] **Step 5: Commit** `feat: binary with single-instance and app window`

---

### Task 11: Theme, base layout, progress ring

**Files:** Modify `assets/theme.css`, `assets/app.css`, `assets/app.js`; Create `assets/fonts/*` (Inter variable and JetBrains Mono variable woff2, both OFL), `templates/base.html`, `templates/macros.html`, `src/server/views.rs` (Ring only)

**Interfaces:**
- Produces:
  - `pub struct Ring { pub label: String, pub done: usize, pub total: usize, pub dash: f64, pub circumference: f64 }`, `Ring::new(label, done, total)` with radius 26 (`circumference = 2π·26`, `dash = circumference·done/total`, 0 when total = 0).
  - askama macro `ring(r)` in `macros.html`: 64×64 SVG, track circle plus accent arc (`stroke-dasharray="{dash} {circumference}"`, rotated −90°), center text `done/total` (or `—` when total = 0), label below.
  - `base.html` blocks: `title`, `content`. It loads `/assets/theme.css`, `/assets/app.css`, `/assets/htmx.min.js` and `/assets/app.js`. Its header has the wordmark "ATLAS", nav links (Dashboard `/`, Recurring `/recurring`), today's date (`Wed Nov 25`), and an empty `#toasts` container.
- `theme.css` tokens (exact starting values): `--bg #07090c; --surface #0d1117; --surface-2 #121821; --border #1c2530; --text #e6edf3; --muted #7d8a99; --accent #19e3c4; --accent-dim #0f8f7c; --amber #f5a524; --red #ff4d5e; --glow-accent 0 0 18px rgb(25 227 196 / .25); --glow-red 0 0 18px rgb(255 77 94 / .35); --glow-amber 0 0 16px rgb(245 165 36 / .3); --radius 12px; --font-sans "Inter", "Segoe UI Variable", system-ui, sans-serif; --font-mono "JetBrains Mono", Consolas, monospace;` plus `color-scheme: dark`.
- `app.css`: cards (surface, 1px border, radius), status classes `.st-upcoming .st-soon .st-today .st-late .st-overdue .st-snoozed .st-done`, each mapping to the border and glow tokens per spec §8. `@keyframes pulse` is applied to `.st-overdue` **only** under `body.is-active`, and disabled under `prefers-reduced-motion`. Card enter/status-change transitions run ≤ 250 ms. Numbers and countdowns use `--font-mono`.
- `app.js`:
  1. Toggle `body.is-active` = `document.hasFocus() && document.visibilityState === "visible"` on `focus`, `blur` and `visibilitychange`.
  2. `new EventSource("/events")`; on `changed`, call `htmx.trigger(document.body, "atlas:changed")`.
  3. Auto-remove `.toast` elements after 8 s.

- [ ] **Step 1: Write failing test** in `views.rs`: `Ring::new("Bills",2,4)` → `dash ≈ 81.681` (tolerance 0.01), `circumference ≈ 163.363`; `Ring::new("x",0,0).dash == 0.0`.
- [ ] **Step 2: Run** `cargo test views` — Expected: FAIL.
- [ ] **Step 3: Implement** Ring, the templates, CSS, JS and fonts.
- [ ] **Step 4: Run** `cargo test` — Expected: pass.
- [ ] **Step 5: Commit** `feat: theme, base layout, progress ring`

---

### Task 12: Dashboard page + complete/undo/snooze

**Files:** Modify `src/server/views.rs`, `src/server/mod.rs`; Create `src/server/dashboard.rs`, `templates/dashboard.html`, `templates/partials/dashboard_main.html`, `templates/partials/card.html`, `templates/partials/toast.html`; Test `tests/http_dashboard.rs`

**Interfaces:**
- Consumes: `evaluate_item` (Task 7), `Ring` (Task 11), Store writes (Task 6), `AppState` (Task 8)
- Produces:
  - `pub struct CardVm { pub id: String, pub title: String, pub category: String, pub status: Status, pub status_class: &'static str /* "st-overdue" etc. */, pub badge: String, pub dates_line: String, pub is_verify: bool, pub amount: Option<String>, pub link: Option<String> }`
  - `pub struct DashboardVm { pub today_label: String, pub rings: Vec<Ring>, pub overdue_count: usize, pub next_up: Option<String>, pub attention: Vec<CardVm>, pub upcoming: Vec<CardVm>, pub errors: Vec<LoadError> }`
  - `pub fn build_dashboard(snap: &Snapshot, today: NaiveDate) -> DashboardVm`
- Rules:
  - `attention` = Overdue, Late, Today, Soon, Snoozed. Sort by status severity (Task 3 `Ord`); Overdue by most days overdue first, others by target ascending, ties by title.
  - `upcoming` = Upcoming with target ≤ today+30, ascending.
  - Done items appear only in rings.
  - `rings` = one per category (alphabetical) over items whose status ≠ Upcoming: `done` = count(Done), `total` = that count. Categories with total 0 are omitted.
  - `next_up` = earliest-target non-Done item as `"{title} · {n}d"` (`"today"` when n = 0, `"{n}d late"` when negative).
  - Badges: Overdue `"OVERDUE {n}d"`; Late `"PAST TARGET · due in {n}d"` (n = hard_due − today); Today `"TODAY"`; Soon `"{n}d"`; Snoozed `"SNOOZED → {Mon D}"`; Upcoming `"in {n}d"`; Done `"DONE"`.
  - `dates_line`: `"target Dec 1 · due Dec 10"`; omit `· due …` when hard_due == target.
  - `amount` formatted `"$1,850.00"`. `today_label` = `"Wednesday, November 25"`.
- Routes:
  - `GET /` → `dashboard.html` (extends base). It contains `<main id="dash" hx-get="/fragments/dashboard" hx-trigger="atlas:changed from:body" hx-swap="innerHTML">` around `dashboard_main.html`.
  - `GET /fragments/dashboard` → `dashboard_main.html` only.
  - `dashboard_main.html` layout per spec §9: a top stat row (rings, "Overdue N" tile, "Next" tile); a "Needs attention" panel listing cards; an "Upcoming 30 days" panel. When errors are non-empty, a red-bordered "Couldn't read N file(s)" panel appears **above** "Needs attention", listing `rel_path — message`. An empty attention panel shows "All clear." in muted text.
  - Card actions: a ✓ button (`hx-post="/recurring/{id}/complete"`, `hx-target="#toasts"`, `hx-swap="beforeend"`); a snooze menu with `+1d`, `+3d`, `+7d` and a date input posting `until=YYYY-MM-DD` to `/recurring/{id}/snooze`; the title links to `link` (opens in the default browser via `target="_blank"`) when present. There is no dismiss/delete action on the dashboard.
  - `POST /recurring/{id}/complete` → completes with `clock.today()`; 200 with `toast.html` ("✓ {title} done · Undo"). Undo is a form posting `prev=<YYYY-MM-DD or empty>` to `/recurring/{id}/undo`. Header `HX-Trigger: atlas:changed`. Calls `state.notify_changed()`.
  - `POST /recurring/{id}/undo` (form `prev`) → 200, empty body, `HX-Trigger: atlas:changed`.
  - `POST /recurring/{id}/snooze` (form `until`) → 422 with message if `until <= today` or unparseable; else 204 + `HX-Trigger: atlas:changed`.
  - Unknown or invalid id on any action → 404.

- [ ] **Step 1: Write failing unit tests in `views.rs`**

```rust
#[test] fn dashboard_orders_and_badges() {
    // today 2026-11-25; items: statements (every 6 months from 2026-06-01, never done → but give last_done 2025-12-01 so overdue since 2026-06-01 = 177d),
    // mortgage (monthly 1, last_done 2026-11-01 → Soon 6d), electric (monthly 10 target 9, last_done 2026-11-01 → Soon 6d),
    // car verify (Bills, monthly 13 target -2, last_done 2026-11-15 → Upcoming in 20d), water (Bills, monthly 28, last_done 2026-11-22 → Done)
    let vm = build_dashboard(&snap, d(2026,11,25));
    let ids: Vec<_> = vm.attention.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["statements", "electric", "mortgage"]); // overdue first; ties by target then title
    assert_eq!(vm.attention[0].badge, "OVERDUE 177d");
    assert_eq!(vm.attention[1].dates_line, "target Dec 1 · due Dec 10");
    assert_eq!(vm.attention[2].dates_line, "target Dec 1");
    assert_eq!(vm.upcoming[0].badge, "in 20d");
    assert_eq!(vm.overdue_count, 1);
    let bills = vm.rings.iter().find(|r| r.label=="Bills").unwrap();
    assert_eq!((bills.done, bills.total), (1, 3)); // electric, mortgage active + water done
}
#[test] fn amount_formatting() { /* 1850.0 → "$1,850.00"; 45.5 → "$45.50" */ }
```

- [ ] **Step 2: Write failing HTTP tests in `tests/http_dashboard.rs`** (FixedClock 2026-11-25, tempdir store seeded with the files above):
  - `dashboard_renders_cards`: `GET /` → 200; body contains `Needs attention`, `OVERDUE 177d`, `st-overdue`, `hx-trigger="atlas:changed from:body"`.
  - `bad_file_shown_not_fatal`: add `recurring/broken.md` with schedule `fortnightly` → `GET /` 200 and body contains `recurring/broken.md`.
  - `complete_then_undo_roundtrip`: POST complete on electric → 200, header `hx-trigger: atlas:changed`, body contains `prev=2026-11-01` (or the hidden input value); file now has `last_done: 2026-11-25`. POST undo with `prev=2026-11-01` → file has `last_done: 2026-11-01`.
  - `snooze_validates`: `until=2026-11-25` → 422; `until=2026-12-01` → 204 and file has `snooze_until: 2026-12-01`.
  - `unknown_and_traversal_ids_404`: POST `/recurring/nope/complete` → 404; POST `/recurring/..%2FREADME/complete` → 404.
- [ ] **Step 3: Run** `cargo test` — Expected: new tests FAIL.
- [ ] **Step 4: Implement** view-model building, templates and handlers; register routes in `router`.
- [ ] **Step 5: Run** `cargo test` — Expected: all pass.
- [ ] **Step 6: Visual check:** `cargo run`, then confirm in the app window:
  - Seed items appear with the correct glow per status.
  - Checking one off shows a toast and its ring fills; Undo restores it.
  - Editing `data/recurring/mortgage.md` in a text editor (change `last_done`) updates the window within ~1 s without a reload.
  - The overdue pulse runs only while the window is focused.
- [ ] **Step 7: Commit** `feat: dashboard with complete/undo/snooze`

---

### Task 13: Recurring page — list, create, edit, delete

**Files:** Create `src/server/recurring.rs`, `templates/recurring_list.html`, `templates/recurring_form.html`; Modify `src/server/mod.rs`; Test `tests/http_recurring.rs`

**Interfaces:**
- Consumes: Store `create/update/delete` + `NewRecurring` (Task 6), `evaluate_item` (Task 7), `CardVm` badge/dates helpers (Task 12)
- Produces routes:
  - `GET /recurring` — items grouped by category (alphabetical), each group sorted by title. Each row shows the title, a "verify" tag when kind = verify, `schedule_raw`, `dates_line`, a status badge (with status class), the amount, and Edit and Delete actions. Delete uses `hx-confirm="Delete {title}? It moves to data/.trash."`. A "+ New" button links to the form. Load errors are listed at the top, the same as on the dashboard.
  - `GET /recurring/new`, `GET /recurring/{id}/edit` — `recurring_form.html` fields: title (required, autofocus), category (text plus a `<datalist>` of existing categories), kind (radio task/verify), schedule (text; help text lists the grammar forms with examples), target days (number, default 0, help "days before due you want it done; negative = after (for verify)"), lead (number, blank = default), amount, link, notes (textarea). Submitting with Enter works.
  - `POST /recurring` → create; on success `303 → /recurring`; on `StoreError::Invalid(msg)` → 422 re-rendering the form with the entered values and `msg` shown next to the field.
  - `POST /recurring/{id}` → update; same success/error behavior.
  - `POST /recurring/{id}/delete` → `303 → /recurring` (for htmx requests: 200 with `HX-Redirect: /recurring`).
  - All three call `state.notify_changed()`.

- [ ] **Step 1: Write failing HTTP tests**
  - `list_groups_by_category`: `GET /recurring` → body has `Bills` before `Finance`, and contains `monthly 10`.
  - `create_valid_redirects_and_writes`: POST form `title=Water bill&category=Bills&kind=task&schedule=monthly 20&target=0&lead=&amount=45&link=&notes=` → 303 `/recurring`; `data/recurring/water-bill.md` exists.
  - `create_invalid_schedule_rerenders`: `schedule=sometimes` → 422, body contains `sometimes` (value kept) and the parse error text.
  - `edit_form_prefilled_and_update`: `GET /recurring/electric/edit` contains `value="Electric"`; POST with `title=Electric (Ameren)` → 303; file title updated, unknown key preserved.
  - `delete_moves_to_trash`: POST delete → 303; file absent; `.trash/` has one file.
  - `edit_unknown_404`.
- [ ] **Step 2: Run** `cargo test --test http_recurring` — Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test` — Expected: all pass. Also run `cargo clippy --all-targets -- -D warnings` — Expected: clean.
- [ ] **Step 5: Visual check:** create "Water bill" from the UI. It appears on the dashboard in the right band, and `data/INDEX.md` lists it.
- [ ] **Step 6: Commit** `feat: recurring management pages`

---

## Next plans (not in scope here)

Phase 3 Lists + Ctrl+K capture · Phase 4 Notes · Phase 5 Calendar (local) · Phase 6 Polish (autostart shortcut, daily notification, tray icon, insights charts). Each gets its own plan against the same spec.

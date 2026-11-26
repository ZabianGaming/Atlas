# Atlas — Personal Command Dashboard: Design

Date: 2026-11-25
Status: Draft for approval

## 1. Intent

One always-open desktop window that holds everything the owner needs to keep track of: recurring obligations (bills, verifications, statement downloads, seasonal maintenance), quick categorized checklists, freeform notes, and a calendar. It replaces OneNote, Discord prep notes, scattered phone notes, and buried phone reminders.

**Why:** the owner is highly visual and has trouble with object permanence — if something isn't visible, it is forgotten. Phone apps and notifications fail because things get buried. Atlas keeps every important thing *on screen*, and makes it *louder* as its deadline approaches.

**Why custom-built:** total control over every function and visual. If a notification looks wrong, change it; if a pie chart would help, add it.

## 2. Goals

- **Front and center:** the dashboard shows, at a glance, what is overdue, due soon, and upcoming. Nothing important hides behind a click.
- **Escalating urgency:** items visibly change state as deadlines approach (calm → attention → warning → overdue).
- **Zero friction:** creating a category, adding an item, and checking it off each take seconds, keyboard-first.
- **Recurring obligations:** monthly bills with separate "target" and "hard due" dates, "verify autopay" checks, every-N-months tasks (statement downloads), yearly/seasonal tasks.
- **Notes:** a Markdown notes section replacing OneNote/Discord prep notes.
- **Calendar:** appointments and dated reminders, shown alongside obligations.
- **LLM-native data:** all data is plain text in a folder an LLM can read and edit directly, with a generated summary file so analysis is token-efficient.
- **Low CPU:** near-zero CPU when idle; animation only on change or while the window is focused.
- **Look:** dark-only, clean and crisp, modern "cyber" aesthetic (glowing cards, teal accents, progress rings, donut charts) per the reference screenshots.

## 3. Non-goals (v1)

- Phone access (planned later; architecture keeps it cheap — see §10).
- Automatic bank/statement downloading (fragile, requires storing credentials). Atlas *reminds and tracks*; the owner downloads.
- Email parsing/filtering.
- External calendar sync (Google/Outlook) — local calendar only in v1 (owner decision, 2026-11-25).
- Multi-user, accounts, auth. Single user, localhost only.
- Light mode.

## 4. Anti-goals (failure even if it "works")

- Things get buried again: deep navigation, collapsed-by-default sections for urgent items, or alerts that are easy to dismiss without acting.
- Adding an item feels slower than jotting a phone note.
- The app burns CPU/fans while sitting open all day.
- Data locked in a database or format an LLM (or the owner) can't read and edit by hand.
- Personal/financial data accidentally pushed to a public place.

## 5. Approaches considered

| | Approach | Trade-off | Verdict |
|---|---|---|---|
| A | **Rust (axum) local server + Edge `--app` window** | Phone access later = expose the server; scripts/LLMs can use the same HTTP API; server-rendered pages are tiny and easy to edit. Notifications are browser-level; closing the window needs a relaunch shortcut/tray. | **Chosen** |
| B | Tauri desktop app | Most native feel (tray, native toasts). Phone later needs a separate server bolted on; heavier build. Same rendering cost as A. | Rejected; core kept separable so a Tauri shell could wrap it later |
| C | Native Rust GUI (egui/iced) | Lightest RAM, but custom styling/charts/rich notes are hard and no phone path. | Rejected — fights the "customize everything" goal |

The owner picked A after confirming the browser window can deliver the reference look (it can — the look is pure CSS/SVG).

## 6. Architecture

```
 ┌───────────────────────── atlas.exe (single binary) ──────────────────────────┐
 │  axum HTTP server on 127.0.0.1:7878                                           │
 │   ├─ routes: pages (HTML via askama templates) + htmx fragments + JSON API    │
 │   ├─ store: in-memory model, loaded from data/ ; writes go to files           │
 │   ├─ watcher: notify crate watches data/ → reload → push SSE "changed" event  │
 │   ├─ scheduler: computes statuses (recurrence + escalation), regenerates      │
 │   │             data/INDEX.md, ticks once per minute (no busy loop)           │
 │   └─ static assets embedded (CSS, small JS, fonts, ECharts loaded on demand)  │
 │  On start: launches  msedge --app=http://127.0.0.1:7878  (if not already open)│
 └──────────────────────────────────────────────────────────────────────────────┘
            ▲ reads/writes                         ▲ edits directly
            │                                      │
        data/  (plain Markdown + YAML)  ◄──────── LLM / owner / text editor
```

**Stack (builder may substitute equivalents):** Rust stable, `axum` + `tokio`, `askama` (compile-time templates), `serde` + `serde_yml` (YAML front matter), `chrono`, `pulldown-cmark` (Markdown → HTML), `notify` (file watching), `rust-embed` (bundle assets). Frontend: server-rendered HTML + `htmx` for partial updates + small vanilla JS; hand-written SVG for progress rings; `ECharts` only on pages with larger charts. No Node build step.

**Single source of truth = the files.** The server never holds state that isn't on disk. Every UI write is an atomic file write (write temp → rename). External edits (LLM, text editor) are picked up by the watcher and pushed live to the window via Server-Sent Events, so the window updates without refresh.

**Process lifecycle:** `atlas.exe` starts with Windows (shortcut in the Startup folder). If the server is already running, launching it again just reopens the app window. A system-tray icon (open / quit) is a later phase.

## 7. Data model (LLM-native)

### 7.1 Location and privacy

- Code repo: `C:\Tools\Atlas` (git).
- Data: `C:\Tools\Atlas\data\` — **git-ignored by the code repo** and versioned as its *own* local git repo, auto-committed by Atlas (debounced, e.g. once per few minutes of changes). This gives full history/undo of personal data without any risk of pushing financial info along with code. An LLM opened at `C:\Tools\Atlas` can still read and edit `data/`.
- Data path is configurable (`atlas.toml`) so it can move later (e.g., a synced folder).

### 7.2 Layout

```
data/
  INDEX.md                  # GENERATED. Read this first. Status summary + file map.
  README.md                 # Hand-written schema guide for LLMs (formats below).
  recurring/
    mortgage.md
    electric.md
    car-payment-verify.md
    statements-chase.md
    hvac-filter.md
  lists/
    paternity-leave.md
    ai-project-ideas.md
  notes/
    <any folder structure>/<note>.md
  calendar/
    2026.md                 # one file per year of dated events/appointments
  log/
    2026-11.jsonl           # GENERATED append-only completion log (for charts/history)
```

Markdown + YAML front matter is chosen over JSON: it is more token-efficient, human-editable, and diff-friendly, while still trivially machine-parseable. The completion log is JSONL because it is append-only machine data.

### 7.3 Recurring obligation (`recurring/*.md`)

```markdown
---
title: Mortgage
category: Bills
kind: task            # task | verify   (verify = "confirm it happened", e.g. autopay)
schedule: monthly 1   # see recurrence grammar below
target: 0             # days before due you WANT it done (0 = on due date). Mortgage: due 1st.
lead: 7               # days before target when it starts showing as "due soon"
last_done: 2026-11-01
amount: 1850.00       # optional
link: https://...     # optional: where to go to do it
---
Free-form notes about this obligation (account #s ending, login hints, etc.).
```

Electric: `schedule: monthly 10`, `target: 9` → you want it paid by the 1st, hard due the 10th; UI shows both "target" and "hard due".
Car payment: `kind: verify`, `schedule: monthly 13`, `target: -2` (verify 2 days *after* the 13th).
Statements: `schedule: every 6 months from 2026-06-01`, `category: Finance`.

**Recurrence grammar** (small, readable, parsed by a hand-written parser):
- `monthly <day>` (day 1–31; clamps to month end)
- `weekly <mon|tue|...>`
- `yearly <MM-DD>`
- `every <N> <days|weeks|months> from <YYYY-MM-DD>`
- `once <YYYY-MM-DD>`

**Completion:** checking off writes `last_done: <today>` to the file and appends `{"date","id","title","kind"}` to `log/YYYY-MM.jsonl`. The next occurrence is computed from the schedule, not stored.

### 7.4 Lists (`lists/*.md`)

```markdown
---
title: Paternity Leave
color: teal          # optional accent
pinned: true         # pinned lists appear on the dashboard
---
- [ ] Assemble crib
- [ ] Freezer meals (due 2026-12-15)
- [x] Install car seat (done 2026-11-20)
```

A list file *is* a category. Creating a category = creating a file. Optional inline due date `(due YYYY-MM-DD)` makes a list item participate in escalation. Completed items stay in the file (with done date) until the owner archives them (an "Archive done" action moves them to a `## Done` section at the bottom).

### 7.5 Notes (`notes/**/*.md`)

Plain Markdown with optional front matter (`title`, `tags`, `pinned`). Folders = notebooks. Rendered with pulldown-cmark; edited in a plain textarea with live preview (a richer editor can come later).

### 7.6 Calendar (`calendar/YYYY.md`)

```markdown
- 2026-12-03 09:30 | Pediatrician | location: Main St Clinic | remind: 2d
- 2026-12-24        | Christmas Eve dinner
```

One line per event; `remind: Nd` controls when it enters the "due soon" band.

### 7.7 INDEX.md (generated, token-efficient entry point)

Regenerated on every change and every scheduler tick. Example:

```markdown
# Atlas index — generated 2026-11-25 19:00. Do not edit.
## Overdue (1)
- recurring/statements-chase.md — Chase statements (due 2026-11-01, 24d overdue)
## Due ≤7d (2)
- recurring/mortgage.md — Mortgage (target 2026-12-01)
- recurring/electric.md — Electric (target 2026-12-01, hard due 2026-12-10)
## Upcoming 30d (3) ...
## Lists
- lists/paternity-leave.md — 12 open / 4 done, 1 due soon
## Notes (27 files) — notes/finance/ (4), notes/projects/ (9) ...
## Files: schema in data/README.md
```

An LLM reads INDEX.md (~1–2k tokens) first and opens only the specific files it needs.

## 8. Urgency model (escalation)

Each dated item has a status computed from its *target* date and *lead* window:

| Status | Condition | Visual |
|---|---|---|
| `upcoming` | > lead days before target | dim card, neutral border |
| `soon` | within lead window | teal glow, countdown ("4d") |
| `today` | target is today | bright teal, ring at full |
| `late` | past target, before hard due | amber border + glow |
| `overdue` | past hard due (or target if no hard due) | red border, gentle pulse (only while window is focused) |
| `done` | completed for this cycle | collapses into the "done this cycle" progress ring |

Defaults: `lead` = 7 days for monthly, 14 for longer intervals; overridable per item. Overdue/late items **cannot be dismissed** — only completed or snoozed with an explicit date (snooze is visible as such).

Optional OS-level nudge: one browser notification per day summarizing overdue items (owner can turn off).

## 9. UI

**Foundational visual design (owner decision, 2026-11-25):** `docs/design/ref-1-command-center.png`, `ref-2-focus-board.png`, `ref-3-life-hub.png`. Left sidebar navigation, deep-navy surfaces, violet accent, icon tiles per panel and item, status pills, donut/progress rings. New pages and panels follow these references; panels appear only when real data backs them (no placeholder/fake data). The palette below was superseded by the violet theme in `assets/theme.css`.

Dark-only; tokens (colors, glow strength, radii, fonts) in one `theme.css`. Teal/cyan accent on near-black, crisp sans (e.g., Inter) + mono for numbers/countdowns. Cards with subtle borders and soft glow, per the reference images.

**Dashboard (home) — single screen, no scrolling for urgent content:**

```
┌ ATLAS ─────────────────────────────────────── Wed Nov 25 · Ctrl+K ┐
│ [ring: Bills 2/4 this month] [ring: Lists 61%] [Overdue: 1] [Next: Mortgage 6d] │
├─────────────── NEEDS ATTENTION ───────────┬──── THIS WEEK / CALENDAR ─┤
│ ● Chase statements      OVERDUE 24d  [✓]  │ Thu  Pediatrician 9:30    │
│ ● Mortgage              target Dec 1 [✓]  │ Mon  Electric target      │
│ ● Electric  target Dec 1 · due Dec 10 [✓] │ ...                       │
│ ○ Verify car payment    Dec 15            │                           │
├─────────────── PINNED LISTS ──────────────┴───────────────────────────┤
│ Paternity Leave (12)     │ AI Project Ideas (8)   │ + new list        │
│ ☐ Assemble crib          │ ☐ Atlas phone capture  │                   │
│ ☐ Freezer meals  Dec 15  │ ☐ ...                  │                   │
└───────────────────────────────────────────────────────────────────────┘
```

**Other pages:** Recurring (all obligations, grouped by category, edit schedule), Lists (all lists), Notes (tree + editor/preview, search), Calendar (month view), later Insights (charts from the log).

**Quick capture (friction removal):** global-in-window `Ctrl+K` command bar:
- `paternity: buy diapers` → adds to list matching "paternity"
- `note: idea about X` → appends to an Inbox note
- `event: 12/3 9:30 pediatrician` → calendar
- `bill: water monthly 20` → new recurring item
- fuzzy search/jump to anything
Plus inline "+ add" on every list; Enter adds and keeps focus for the next item.

**Motion rules:** transitions on change only (ring fills on completion, card slides when status changes). Continuous effects (overdue pulse) run only while the window is focused (`document.visibilityState` + `focus`/`blur`), otherwise static. No polling — updates arrive via SSE.

## 10. Future-proofing (not built in v1)

- **Phone:** bind server to the Tailscale interface + add a mobile-friendly capture page and a token. No data model change.
- **Tray icon / Tauri shell:** server core is a library crate (`atlas-core`) separate from the binary, so a tray or Tauri wrapper can reuse it.
- **Finance/insights modules:** charts built from `log/*.jsonl` and `amount` fields.
- **Email/statement automation:** out of scope; could later feed into the same files.

## 11. Delivery phases

1. **Foundation:** project skeleton, config, data loader/writer, recurrence + urgency engine (heavily unit-tested), file watcher + SSE, INDEX.md + data/README.md generation, Edge app-window launch, theme.
2. **Dashboard + Recurring:** dashboard layout, needs-attention panel, check-off/snooze, recurring CRUD, progress rings.
3. **Lists:** pinned lists on dashboard, create/add/check/archive, Ctrl+K quick capture.
4. **Notes:** tree, editor + preview, search, inbox.
5. **Calendar:** month view, events in dashboard "this week".
6. **Polish:** autostart, daily notification, tray icon, insights charts.

Each phase is usable on its own; the owner can start using Atlas after phase 2.

Current status, the prioritized next steps and the deferred-issues backlog live in `docs/ROADMAP.md`.

## 12. Decided vs. left to the builder

**Decided by the owner:** desktop-first, phone later; local-only calendar; Rust server + browser app window; dark-only modern cyber look with progress rings/charts; animate only on change or while focused; all data plain-text and LLM-readable.

**Calls made by Claude (owner may override):** Markdown+YAML over JSON; one file per recurring item/list; data/ as a separate local git repo git-ignored from code; generated INDEX.md; recurrence grammar; urgency bands and defaults; htmx + askama, no Node build; port 7878; Ctrl+K capture syntax; non-dismissable overdue items.

**Left to the builder:** exact crate versions, module structure inside the crate, CSS specifics within the theme tokens, auto-commit debounce timing, how the Edge executable is located (registry/known paths with fallback to default browser).

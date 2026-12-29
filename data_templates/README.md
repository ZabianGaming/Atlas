# Atlas data folder — schema guide

This folder is the single source of truth for Atlas. Records are plain text, and note attachments
are kept as separate files. Edit records directly
(by hand or with an LLM); the running app picks up changes within about a second.

**LLMs: read `INDEX.md` first.** It is a generated summary of what is overdue, due soon, and
upcoming, with the path of every file. Open only the files you need.

## Layout

| Path | What | Who writes it |
|---|---|---|
| `INDEX.md` | Status summary + file map | Generated — do not edit |
| `README.md` | This guide | You |
| `recurring/*.md` | One recurring obligation per file | You / Atlas UI |
| `lists/*.md` | Checklists, one category per file | You / Atlas UI |
| `notes/**/*.md` | Markdown pages | You / Atlas UI |
| `attachments/` | Local files and pictures referenced by Notes pages | Atlas |
| `.trash/notes/` | Removed pages and sections | Atlas |
| `notes/**/.order.json` | Custom page and section order within a folder | Atlas |
| `calendar/YYYY.md` | Dated events, one per line | You / Atlas UI |
| `log/YYYY-MM.jsonl` | Append-only completion history | Generated — do not edit |
| `.trash/` | Removed items and lists | Atlas |
| `.dashboard-list-order.json` | Custom order for Quick Tasks by Area | Atlas |
| `.git/` | Automatic local history of this folder | Atlas |

The file name (without `.md`) is the item's id: lowercase letters, digits and `-` only.

## Recurring obligations (`recurring/*.md`)

```markdown
---
title: Electric
category: Bills
kind: task
schedule: monthly 10
target: 9
lead: 7
last_done: 2026-11-01
amount: 120.00
link: https://example.com/pay
---
Free-form notes (account hints, how to pay, etc.).
```

| Key | Required | Meaning | Default |
|---|---|---|---|
| `title` | no | Display name | file id |
| `category` | no | Grouping (Bills, Finance, Home…) | `General` |
| `kind` | no | `task` = do it; `verify` = confirm something automatic happened | `task` |
| `schedule` | **yes** | When it comes due — see grammar below | — |
| `target` | no | Days *before* the due date you want it done. Negative = days *after* (useful for `verify`) | `0` |
| `lead` | no | Days before the target date it starts showing as "due soon" | by schedule (below) |
| `last_done` | no | Date you last completed it (`YYYY-MM-DD`). Atlas sets this when you check it off | none |
| `done_through` | no | Due date (`YYYY-MM-DD`) of the occurrence the last check-off was for. Atlas sets this so completing early counts for the right bill | none |
| `snooze_until` | no | Hide escalation until this date (`YYYY-MM-DD`). Cleared on completion | none |
| `amount` | no | Dollar amount, for display and future charts | none |
| `link` | no | URL where you do the task | none |

Any other keys are preserved untouched.

### Schedule grammar

| Form | Example | Meaning |
|---|---|---|
| `monthly <day>` | `monthly 10` | Every month on that day (clamped to month end, so `monthly 31` works) |
| `weekly <day>` | `weekly mon` | Every week; `mon tue wed thu fri sat sun` |
| `yearly <MM-DD>` | `yearly 04-15` | Every year on that date |
| `every <N> <days\|weeks\|months> from <YYYY-MM-DD>` | `every 6 months from 2026-12-01` | Every N units counted from the anchor date |
| `once <YYYY-MM-DD>` | `once 2026-12-24` | A single occurrence |

Default `lead`: monthly 7 · weekly 2 · yearly 14 · once 7 · every ≥2 months 14 · every 1 month 7 ·
every 1 week 2 · every ≥2 weeks 7 · every ≤7 days 2 · every >7 days 7.

### Urgency

For each occurrence's due date D: **target** = D − `target` days; **hard due** = the later of D and
target; the item shows as **soon** from target − `lead` days.

Statuses, least to most urgent: `upcoming` → `soon` → `today` (target is today) → `late` (past target,
before hard due) → `overdue` (past hard due). `snoozed` = escalated but snoozed. `done` = completed for
the current cycle and its due date hasn't passed yet.

A completion counts for an occurrence if `last_done` is on or after that occurrence's "soon" date
(which never opens before the previous occurrence's due date), or if `done_through` is on or after
its due date. A `last_done` in the future is ignored and reported as an error.
Example: electric due the 10th with `target: 9` (wanted by the 1st) and `lead: 7` — paying on the
1st covers the 10th's bill.

## Lists (`lists/*.md`)

One file per category (Paternity Leave, AI Project Ideas, ...). Creating a category = creating a file.

```markdown
---
title: Paternity Leave
color: violet        # optional: violet, blue, green, amber, red, teal
icon: baby           # optional, from the built-in icon set
pinned: true         # pinned lists show on the dashboard
order: 1             # optional default sort order
---
Any notes you like.

- [ ] Assemble crib
- [ ] Freezer meals (due 2026-12-15)
- [x] Install car seat (done 2026-11-20)

## Done
- [x] Archived items live below this heading
```

- `(due YYYY-MM-DD)` gives an item a deadline; overdue items are flagged in red.
- Atlas appends `(done YYYY-MM-DD)` when you check an item off and removes it when you uncheck.
- "Archive done" moves checked items under `## Done`.
- Use the pencil on the dashboard or Lists to edit an item's text or due date. In Lists, expand
  "Archived items" to edit an archived item.
- "Reorder lists" in Quick Tasks by Area saves a dashboard-specific order in
  `.dashboard-list-order.json`. The Lists page still uses the default sort.
- Removing a list moves its file to `.trash/lists/`. To recover it, move the file back to
  `lists/` and restore its original filename.
- Quick Add (`Ctrl+K` on the dashboard): `paternity: buy diapers` goes to the list whose name starts
  with "paternity"; anything without a matching `name:` prefix goes to `lists/inbox.md`.

## Notes (`notes/**/*.md`)

Plain Markdown. Overview contains pages at the notes root. New sections live under
`notes/.general/`. Older folders appear in the same tab row with their relative paths as labels.
Optional front matter:

```markdown
---
title: AI Ideas        # else the first "# Heading", else the file name
tags: [ai, home]
atlas_id: example-id   # Atlas assigns and preserves this for stable page links
atlas_parent: other-id # optional parent page in the same section
captured_on: 2026-12-13 # kept when filing a Quick Note
---
```

- File and folder names may use letters, digits, spaces and `_ . ( ) & , ' -`.
- Quick Add `note: text` appends `- YYYY-MM-DD — text` to `notes/Inbox.md`.
- Dashboard Quick Notes shows recent inbox captures. File a capture from the Inbox to create a page
  in a section and remove the original capture. Any additional text in the Inbox stays in that file.
- Renaming sections and moving pages preserve Markdown content. Atlas adds a page ID to legacy notes when moving
  them; the notes editor changes the page body while retaining front matter.
- New Page starts a blank page in the open section. Its title and visually formatted content
  save automatically to Markdown. Drag a page between rows to reorder it, or drop it on
  a section to move it there.
- Type a web address followed by Space, or paste text containing web addresses, to create
  links. Ctrl-click a link to open it while editing. Atlas saves after a short pause,
  periodically during continuous typing, and when you leave the page.
- The visual editor stores font size, colors, alignment, and a few other text styles as
  allowlisted inline HTML alongside ordinary Markdown.
- Use Attach, drop files into the editor, or paste a picture from the clipboard. Common
  raster images display inline. Other files show as an icon, which moves and resizes like a
  photo. Double-click it to download the file, or right-click it to show a link instead. An
  icon is stored as an image whose address ends in `?icon`. Each file can be up to 25 MiB. Back up `attachments/` alongside `notes/`. Removing a link or permanently
  deleting a note leaves the uploaded file available to other notes and backups.
- Drag a photo to move it. Drop it into the text, toward the right to wrap text, or
  at the far right on a wide page to use the margin. Hold Shift while dragging to
  keep the current placement. Right-click a photo to change its placement, or
  select it and drag its corner handle to resize it. Delete and Backspace remove
  the selected photo from the note.
- Photos dropped onto a page default to **Free position** at the drop location.
  Choose this placement for an existing photo to drag it directly over the page. Its position is
  saved relative to nearby text, which can continue underneath it. Use the arrow keys
  for one-pixel steps, or hold Shift for ten pixels.
- Choose **Free position with wrap** from a photo's Placement menu to keep it
  draggable. Text and list markers stay on the left while there is room for a
  readable line. When the left side is too narrow, text uses the right side if
  it fits there, then returns to full width below the photo.
- Backspace at the start of a list item removes a bullet level before merging lines.
  Tab and Shift+Tab adjust list levels or add and remove a tab in text. Press Escape
  before Tab to move focus out of the editor. Pasted lists retain their bullets and nesting.
- Right-click a page or section tab to move it to Trash. Blank Untitled pages and
  Untitled sections containing only blank Untitled pages are deleted immediately.
  Open Trash to restore saved items or confirm permanent deletion. Deleting a page leaves
  its subpages accessible in the section.
- Right-click a page to make it a subpage or promote it to the top level.
- The editor protects changes to the saved title and text while preserving section and
  subpage metadata. If saving fails, download a Markdown draft or reopen the saved page.

## Calendar (`calendar/YYYY.md`)

Calendar lines may contain an `event id:` field. Atlas assigns IDs when a
calendar is first published to the phone preview and keeps them when events
are edited or moved. Leave existing IDs in place and leave the field off new
events written by hand. Keep `calendar/.phone-deleted/` with the calendar
when backing it up. Its records keep a retried phone creation from restoring
an event that was already deleted.

One event per line, any other lines (headings, notes) are ignored:

```markdown
- 2026-12-03 09:30 | Pediatrician | location: Main St Clinic | remind: 2d
- 2026-12-24 | Christmas Eve dinner
```

- Date `YYYY-MM-DD`, optional 24h time `HH:MM`, then `| title`, then optional `| key: value` fields
  (`location`, `remind: Nd`, `done: YYYY-MM-DD`, `end time: HH:MM`).
- Checking off an event in Dashboard Due Soon writes its completion date to
  `done` and hides its reminder. The event stays on Calendar. Reopen the
  reminder from the event editor or remove the `done` field directly.
- Select an event in Month or Week view to open its details, then use Edit to make changes.
  Changing an event's year moves it to the destination year file.
- The Recurrence dialog is shared with Recurring tasks. Calendar series use an optional
  `recurrence: repeat {…}` rule on one line in the start year. Recurring tasks put the
  same rule in their `schedule` field. Existing task schedules and one-time calendar
  events remain valid.
- Rules can end by date, after a number of occurrences, or run indefinitely. Calendar
  views and INDEX.md calculate occurrences for their displayed dates. Calendar reminder
  check-offs are recorded per occurrence on the series line as
  `completed occurrences: YYYY-MM-DD=YYYY-MM-DD` (occurrence date=check-off date).
- Monthly or yearly rules that use a specific day fall on the last day of shorter months.
- Quick Add: `event: fri 3pm Peds checkup`, `event: 12/3 9:30 Dentist`, `event: tomorrow Call HR`,
  `event: dec 24 Dinner` (also `appt:`). Events show as blue dots on the dashboard calendar.

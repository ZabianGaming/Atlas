# Atlas roadmap

The living list of what is built, what comes next, and known deferred issues. The design rationale
is in `docs/superpowers/specs/2026-11-25-atlas-design.md` (§11 has the original phases); each
feature gets its own plan in `docs/superpowers/plans/` before it is built. Update this file when a
feature ships or the priorities change.

## Status (2026-11-26)

| Phase (spec §11) | State |
|---|---|
| 1. Foundation | Done |
| 2. Dashboard + Recurring | Done. Dashboard tiles reflow with the window and can be reordered and made smaller per browser profile. |
| 3. Lists + Quick Add | Done. Edit item text and due dates from Dashboard or Lists, recover removed lists from the trash, and reorder Quick Tasks by Area from the dashboard. |
| 4. Notes | Section tabs, last-page restore, drag to indent or promote pages, collapsible subpages, recoverable Trash that skips blank Untitled items, Quick Notes Inbox, visual editing with text and lists wrapping around draggable photos, file attachments as movable icons or links, list keyboard controls, automatic links, batched autosave and draft recovery, and drag-and-drop page placement. |
| 5. Calendar | Done. Month and week views, dashboard day details, event details and editing in dialogs, and `event:` Quick Add. Calendar events and Recurring tasks share recurrence patterns. |
| 6. Polish | Partial. Launch at login and daily overdue summaries are available. |

Also done: a root `atlas.exe` rebuilt by `scripts/build-exe.ps1`, which hot-restarts a running
instance, and the open window reloads itself on a new build.
Atlas shares one icon across the sidebar, browser, notifications, and Windows executable.
Dashboard Due Soon combines recurring reminders and calendar events with persistent check-off for both.
Each calendar series is a single record. Its next pending occurrence can appear in Due Soon, and calendar views calculate occurrences for their visible dates.
The dedicated Edge window restores its last saved size, position, and maximized state.

Launch at login is available through the opt-in
[`scripts/launch-at-login.ps1` workflow](superpowers/plans/2026-11-26-atlas-launch-at-login.md).

Enable the [daily overdue summary](superpowers/plans/2026-11-26-atlas-daily-summary.md)
from the sidebar and allow browser notifications. Atlas checks while a window is open.

## Next steps, in priority order

1. **Finance / Insights.** Spending charts (pie/donut and trends) built from recurring `amount`
   fields and the check-off log in `log/*.jsonl` (spec §10).
2. **Phone Notes.** The Home Screen pilot has a phone-first notes list, section picker, and
   full-screen editor with a formatting toolbar and native back navigation. It stores notes offline and syncs with
   desktop Atlas through Cloudflare. Photo sync uses private Cloudflare storage and a phone layout that
   keeps images in the text flow. Next, verify storage on an iPhone and expand the pilot to
   other file attachments and deletion. See [Phone Notes setup](PHONE-NOTES.md).
3. **Mobile dashboard.** The phone app opens to Today, with Calendar and Notes in its
   fixed bottom navigation. It has summary tiles and focus
   tasks on Today, list tiles with progress, recurring cards with status, and pinned or recent notes.
   Calendar slides between months as you swipe and shows the selected day's events
   with offline editing.
   Opt-in desktop sync publishes the snapshot and applies queued creation, edits,
   deletion and individual check-offs. The phone can edit entire recurring series.
   Lists, Recurring and dashboard Quick Notes are published from desktop and can be read offline.
   Editing these on the phone and Quick Add are future workflows.
   See the [mobile dashboard plan](superpowers/plans/2026-12-25-atlas-mobile-dashboard.md).
4. **Notes import and document previews.** Test importing a OneNote notebook and previewing attached documents.
5. **Receipts tab.** Available. The separate Receipts app opens as a phone tab and a desktop link, with its own
   Worker and storage. Receipt spending in Finance and return deadlines in Calendar are possible later. See the [Receipts tab plan](superpowers/plans/2026-12-27-atlas-receipts-tab.md).

Later polish (phase 6): a system-tray icon (open / quit), then visual polish against
`docs/design/ref-*.png`.

## Deferred minor issues

Known, accepted for now, and low risk. Fix them opportunistically or when the area is next touched.

**Quick Add**
- A time that doesn't parse ends up in the event title (`event: fri at 3pm x` gives the title
  "at 3pm x"). The confirmation toast shows what was saved.
- `decide 3 things` is read as Dec 3. `3/4` is always read month-first (March 4).
- `note:` and `event:` prefixes take priority over lists named "Notes" or "Events".
- Short prefixes such as `re:` can route to a list unexpectedly.

**Notes**
- File names with `#`, `+` or emoji, and an uppercase `.MD` extension, are shown as problems
  instead of being opened.

**Recurring**
- Undo after a check-off doesn't restore a snooze that the check-off cleared.
- The edit form can overwrite notes that were changed in the file outside the app while the form
  was open.
- Sort order of bills, and the precision of some labels.

**Calendar**
- A process interruption between the two writes of a year-to-year move can leave the event in
  both year files.

**Storage and server**
- Recurring read-modify-write operations can lose updates during simultaneous edits.
- A process interruption while filing a Quick Note can leave the capture in the inbox and a copy in its new page.
- Writes are atomic (temp file + rename) but not fsynced.
- A non-htmx request that fails validation gets a bare 422 rather than a page.
- Two launches at nearly the same moment can race the single-instance check.

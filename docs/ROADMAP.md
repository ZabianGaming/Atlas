# Atlas roadmap

The living list of what is built, what comes next, and known deferred issues. The design rationale
is in `docs/superpowers/specs/2026-11-25-atlas-design.md` (§11 has the original phases); each
feature gets its own plan in `docs/superpowers/plans/` before it is built. Update this file when a
feature ships or the priorities change.

## Status (2026-11-26)

| Phase (spec §11) | State |
|---|---|
| 1. Foundation | Done |
| 2. Dashboard + Recurring | Done |
| 3. Lists + Quick Add | Done |
| 4. Notes | Done |
| 5. Calendar | Partial: events, dashboard calendar panel and `event:` Quick Add are done; there is no full Calendar page yet |
| 6. Polish | Not started |

Also done: a root `atlas.exe` rebuilt by `scripts/build-exe.ps1`, which hot-restarts a running
instance, and the open window reloads itself on a new build.

## Next steps, in priority order

1. **Launch at login.** Atlas starts with Windows from a shortcut in the Startup folder pointing at
   the root `atlas.exe` (spec §6, process lifecycle). This is the core of "always open". Ship it as
   an opt-in script or setting; never install it without the owner's consent.
2. **Daily summary notification.** One notification per day listing overdue items, opt-in and
   easy to turn off (spec §8). No other notifications.
3. **Full Calendar page.** Month and week views, plus adding, editing and deleting events from the
   UI. Finishes phase 5.
4. **Finance / Insights.** Spending charts (pie/donut and trends) built from recurring `amount`
   fields and the check-off log in `log/*.jsonl` (spec §10).
5. **Phone capture.** Bind to the Tailscale interface, add a token and a mobile-friendly capture
   page (spec §10). No data model change.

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
- The dashboard calendar jumps back to the current month on every refresh.

**Storage and server**
- Read-modify-write has no lock: two edits to the same file at the same instant can lose one.
- Writes are atomic (temp file + rename) but not fsynced.
- A non-htmx request that fails validation gets a bare 422 rather than a page.
- Two launches at nearly the same moment can race the single-instance check.

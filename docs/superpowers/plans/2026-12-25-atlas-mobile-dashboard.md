# Atlas mobile dashboard and Calendar

## Target experience

Expand the existing Atlas Home Screen app into a companion for desktop Atlas. Open
to **Today** for upcoming events and reminders, then switch to **Calendar** or
**Notes** from the bottom navigation. Bring **Lists**, **Quick Add**, and
**Recurring** into the same app after Calendar sync works in both directions.
Calendar and the rest of the dashboard should be usable when the PC is off. The
phone downloads updates from Cloudflare when connected and keeps a local copy for
offline use. Desktop Atlas keeps working with the files in `data/`.

Keep the existing app address and its IndexedDB data so installed phones can upgrade
in place. Retain Notes search, photo viewing and offline editing. Use the existing
Cloudflare Access sign-in and desktop service credential. Keep note photos in the
private R2 bucket and add structured dashboard data to D1 through the existing
Worker.

## Milestone 1 · Calendar data and a read-only mobile preview

1. **Define Calendar identity.** Add a stable event ID that survives edits, moves
   across yearly files, and changes to a series. Atlas currently stores events as
   bullets in `data/calendar/YYYY.md`. Extend that format with an optional ID and
   verify that older files still load. Assign IDs with an atomic, retryable
   migration when Calendar sync is enabled. Preserve comments, unknown fields,
   existing completion history, and invalid lines the desktop flags for attention.
   Update data templates and generated index documentation when the format ships.
2. **Import a desktop snapshot.** Add D1 records for event details, recurrence and
   occurrence completions. Use an idempotent, opt-in desktop upload. Preview event
   counts and skipped entries before sending personal data to production. Keep
   Calendar sync separately configurable from Notes.
3. **Match desktop recurrence.** Store one record per series and compute
   occurrences only for the requested dates. Keep all-day events as dates. Define
   how the configured calendar time zone interprets existing desktop date and time
   values before import. Use that zone on both clients when a phone travels or
   crosses a daylight-saving boundary. Check the phone’s recurrence calculation
   against shared fixtures from the desktop engine.
4. **Build the phone views.** Today shows dated events and Calendar reminders
   first. Calendar opens to a scrollable agenda with a month picker or month
   overview. Tapping an event shows its details and completion state. Keep the
   date and scroll position when going back. Add the app-level navigation around
   the existing Notes interface. Use Atlas colors, safe-area spacing and
   thumb-sized controls.
5. **Cache the Calendar.** Download a defined recent and upcoming window and the
   series needed to calculate dates within it. Label unavailable date ranges and
   show when the snapshot last synced. Test that Today and Calendar open from the
   Home Screen in airplane mode after their first download.

**Release gate.** A staging import can run twice with the same result. Desktop
and mobile agree on events, recurrence and check-offs. The app can open the cached
agenda with the PC off. Existing Notes data and offline drafts survive the update.

## Milestone 2 · Two-way Calendar and offline changes

1. **Add the event editor.** Support creation, edits, deletion with confirmation,
   and check-off or reopening of an occurrence. Use compact date and time rows and
   reveal recurrence fields when enabled. Match desktop support for single events,
   daily through yearly series, end dates and occurrence counts. Make the scope of
   edits to recurring events explicit.
2. **Make changes retryable.** Give each pending mutation a unique operation ID
   and, for event edits, the revision it started from. Persist the queue in
   IndexedDB before confirming a change in the UI. Deduplicate retries after
   timeouts or reconnects. Keep deletion records so an offline device can receive
   deletions without resurrecting an event. Apply a check-off to its specific
   occurrence so it can sync independently of a title or location edit.
3. **Handle edits on both devices.** Use stable IDs to apply cloud changes to the
   desktop file atomically. When edits overlap or someone deletes an event the
   other device changed offline, retain the pending change and show a resolution
   prompt. A Calendar conflict should never silently overwrite an edit or create
   a second appointment.
4. **Surface sync state.** Show queued changes, last successful sync and sign-in
   recovery in a shared settings sheet. Upload when Atlas is online and open.
   Reopening the app or signing in again should resume the queue. Include Calendar
   changes when exporting pending data.

**Release gate.** Create and edit events in airplane mode, reopen Atlas offline,
then reconnect and verify the changes reach desktop Atlas when it next syncs.
Run the same tests in the other direction. Verify retry, stale edit, concurrent
check-off, delete/edit, time-zone, and sign-in-expiry cases using a real iPhone
Home Screen installation as well as automated tests.

## Milestone 3 · Lists, Quick Add and Recurring

1. Sync Lists and Quick Tasks by Area. Give checklist items durable IDs before
   syncing edits and check-offs. Bring over list ordering, due dates and recovery
   from Trash. Store mobile presentation preferences separately from shared list
   order.
2. Add a shared **Quick Add** entry point for events, tasks and notes. Keep the
   destination visible before submission. Use the same offline queue and retry
   behavior as the corresponding editor.
3. Bring over recurring tasks, snoozes and completion history. Reuse the Calendar
   recurrence controls and parity fixtures where the rules overlap. Add lists and
   recurring reminders to Today once their sources are available.
4. Review the remaining desktop dashboard panels individually. Preserve useful
   workflows such as upcoming bills and pinned lists in compact phone views.
   Define separate milestones for Windows-only integrations, iPhone notifications,
   and any remaining mobile Notes features.

**Release gate.** Changes to list items, order and recurring completions appear on
both devices after reconnecting. The daily workflows fit on a phone without
reproducing the desktop tile grid.

## Delivery and validation

- Work in separate feature branches per milestone. Develop schema changes and
  data imports against a separate Cloudflare Access app, D1 database and sample
  data. Take and verify a local backup before the first live Calendar import.
- Use additive cloud and local-cache migrations so an older open phone app can
  continue to use Notes during rollout. Leave Calendar writes gated until
  read-only parity and desktop import/export have passed. Validate that a rollback
  can pause Calendar sync while keeping queued changes and previously synced data.
- Run Rust and Worker tests, Clippy and the desktop build for implementation
  milestones. Test first launch and upgrade with existing Notes data, a narrow
  viewport, keyboard navigation, swipe-back, and a Home Screen launch while offline.
- Release the read-only Calendar first, then enable cloud writes, then add the
  remaining dashboard workflows. Verify live sign-in and privacy before importing
  production data at each milestone.

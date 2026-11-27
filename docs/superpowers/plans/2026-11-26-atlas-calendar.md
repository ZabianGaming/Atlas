# Calendar page

- Open Calendar from the sidebar or the dashboard calendar panel. Browse a
  Sunday-first month grid or a seven-day agenda. Keep the selected period in
  the URL and refresh it when files change.
- Add an event from the calendar or a day in the agenda. Edit its title, date,
  optional time, optional location, and reminder lead. Confirm deletion on a
  separate page.
- Use the existing Markdown format and retain Quick Add. Keep unrelated lines
  and event metadata when editing. Use the source file revision and line
  number to distinguish even identical events and reject stale edits.
- Serialize Atlas calendar writes. Move events that change years into the
  destination year file and restore the destination if the source write fails.
  Report unreadable calendar files on the Calendar page.
- Verify date boundaries, event ordering, create/edit/delete, year moves,
  stale submissions, invalid input, and preservation of existing Markdown.

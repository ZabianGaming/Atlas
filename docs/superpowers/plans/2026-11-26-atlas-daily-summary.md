# Daily overdue summary

Add a Daily summary control to the sidebar. Start with the preference off.
Turning it on asks the desktop browser for notification permission. The
browser profile keeps the preference and the most recent notification date.
Turn the summary off from the same control.

While an Atlas window is open, check for overdue items on startup, window
focus, and the existing live change event, which also fires when the local
date rolls over. Use the dashboard's overdue rules and the server's local
date. Skip empty days and send at most one summary per day per browser
profile, even with multiple Atlas windows open. Show the total and up to
three item titles, with a count for the rest.

Verify the endpoint against recurring and checklist examples. Exercise
permission, opt-out, rollover, reload, and simultaneous windows with a
controlled client test. Windows and browser notification settings govern
whether the system displays a summary.

Browser API references · [Notifications](https://notifications.spec.whatwg.org/) ·
[Web Locks](https://www.w3.org/TR/web-locks/)

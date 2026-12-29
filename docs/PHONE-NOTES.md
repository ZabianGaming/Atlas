# Atlas Phone Notes

The phone client is a Home Screen web app. It keeps note text and pending changes in IndexedDB.
Cloudflare Workers and D1 hold the shared copy, so the phone can sync while the PC is off. Desktop
Atlas continues to use its local Markdown files. It sends and receives note changes about every 20
seconds while running with sync enabled.

## Connect the desktop

1. Install the Atlas executable that includes phone sync.
2. Create a Cloudflare Access service token scoped to the Atlas application. Save its Client ID
   and Client Secret as JSON in a file readable by your Windows user, outside `data/` and Git.

   ```json
   { "client_id": "your-client-id", "client_secret": "your-client-secret" }
   ```

3. Add an opt-in section to your local `atlas.toml` and restart Atlas.

   ```toml
   [phone_sync]
   url = "https://atlas.example.com"
   access_credentials_file = "C:/Users/your-name/AppData/Local/Atlas/phone-access.json"
   ```

4. Sync starts with every active desktop page that fits the pilot’s text limits. To try with
   sample notes first, launch Atlas with a separate `--config`, port, and data directory.
   Desktop connection problems are logged in `%LOCALAPPDATA%/Atlas/atlas.log`.

## Connect the iPhone

1. Open the Worker address in Safari. Use **Share → Add to Home Screen → Open as Web App**.
2. Launch Atlas Notes from its Home Screen icon. Follow **Sign in** if prompted and wait for
   **Synced**. **Sync settings** shows whether the phone granted offline storage protection.
3. Try reading, editing, and creating notes in airplane mode. Quit and reopen the Home Screen
   app while still offline. Reconnect and open Atlas to upload queued edits. If the session has
   expired, sign in again when online. Queued edits stay on the phone during sign-in.

A note that is open on the desktop shows changes from the phone, or from another program, by itself.
The cursor and scroll position stay in place. While you are typing, the page waits until your edits are saved.

When the phone and desktop both change a note between syncs, the text typed on the phone stays in
the note. The other version is saved as a separate **(sync conflict)** note. Both devices download the two
versions. **Export unsynced notes** saves pending changes as JSON. Use it if an offline edit
needs a second copy before the next sync.

This pilot syncs titles, Markdown text, and photos attached on desktop. Browse desktop folders as sections, or search all
pages on the phone. New phone pages use the selected section when it exists on desktop;
pages created from All pages use Overview. Attached files show as icons or links there, but the files, outline changes, Trash, and the
Quick Notes Inbox stay on desktop. A desktop deletion leaves the cloud copy intact and sync
will not recreate a previously synced page locally. A page removed from the cloud also leaves the
phone on its next sync, unless it has unsent text. Each note body can be up to 256 KiB.

The editor shows formatted text. The toolbar above the keyboard has bold, italic, underline,
strikethrough, bulleted and numbered lists, checklists, indentation, headings, font size, links,
color, highlight, alignment, line spacing, subscript and superscript. Line spacing is kept on that phone and does not change the note. Typing `- `, `1. ` or `[] ` at the start of
a line also begins a list. Formatting is saved as the same Markdown as on desktop, and paragraphs
you leave alone keep their exact source. Tables and code are shown and kept, but the toolbar
does not add them.

While a note is open, only its text scrolls. The header and toolbar stay in place, and the toolbar
sits on top of the software keyboard, only while the keyboard is open. It shows bullets and indentation until you tap Aa, which adds
the text tools. They stay until you tap X or the keyboard closes. Swipe the toolbar for the rest.
Styles, sizes, and colors open in a strip above it so the keyboard stays open.

The phone displays desktop photos at their place in the text, limited to the screen width. It
retains the original placement when saving edits. Photos load when you open the note and can be used offline after download, subject to the phone's storage quota.
Missing photos show a placeholder. This supports PNG, JPEG, GIF, and WebP up to 25 MiB per photo.

## Cloudflare deployment

`wrangler.jsonc` is at the repository root for the Git-connected `atlas` Worker. Protect the
production hostname’s `/api/*` and `/sign-in` paths with the **same** Cloudflare Access
application. Use an **Allow** policy for the owner’s email and a **Service Auth** policy for the
desktop token. The public shell contains no notes and can still update when sign-in expires.
Keep the production origin stable so the installed app can retain its IndexedDB notes.

`/receipts/*` is forwarded unchanged to the separate `receipts` Worker through the `RECEIPTS` service
binding. Add `/receipts/api/*` and `/receipts/sign-in` to the same Access application, and leave the
rest of `/receipts/` public so its page can open offline. Receipts checks the Access token and the
owner itself. The `receipts` Worker must exist before Atlas is deployed. If it fails, only
`/receipts/` shows an error.

The phone's **Receipts** tab opens `/receipts/`. Desktop Atlas shows a **Receipts** link in the sidebar
when `[phone_sync]` is configured, and opens the same page in the browser. Receipts are stored only in
the cloud, not in `data/`. The Receipts page keeps its own copy of the tab bar, so change it in both
projects.

Set these Worker variables in Cloudflare before deploying:

- `ATLAS_ACCESS_ISSUER` is the Zero Trust team URL, for example
  `https://your-team.cloudflareaccess.com`, with no trailing slash.
- `ATLAS_ACCESS_AUD` is the application’s audience tag.

Set the owner as a secret before deploying, and enter the email used to sign in to Atlas:

```
npx wrangler secret put OWNER_EMAIL --name atlas
```

Only this email and the desktop service token can use the private routes. Anyone else gets 403, even
if the Access policy admits them. Without `OWNER_EMAIL`, private routes return 503 and sync stops.
Atlas treats every service token the Access policy admits as the desktop, so list only that one.

Enable R2 in the Cloudflare account and create the private `atlas-note-photos` bucket.
The Worker serves its photos through the same authenticated `/api/*` routes as notes.
Desktop sync uploads photos referenced by already-synced notes. To backfill those photos
without starting ongoing sync or copying any note text, run
`atlas.exe --config path/to/sync-config.toml --upload-phone-photos` with the local data path
and the desktop Access credentials configured.

The Worker verifies the Access assertion for every notes API request. Give a staging Worker a
separate Access application and D1 database. To roll out from the shared-key version, test the
phone sign-in, confirm anonymous API requests are denied, and verify a read with the desktop
service token before deleting the old `ATLAS_SYNC_KEY` secret. Existing desktop deployments
can still read a legacy `key_file` in their config while they use the old Worker. This Access
version of the Worker accepts only a valid Access assertion.

Run `npm ci` and `npm test` at the repository root, then use `npx wrangler deploy` for an
intentional release. Git-connected builds use the root configuration and npm lockfile. Never
commit or deploy your `data/` directory.

## Stage the read-only Calendar preview

1. Use a staging Worker and a separate D1 database, protected by staging Cloudflare
   Access. Apply the migrations in `phone/migrations/` to that database before
   deploying the preview Worker. Keep the production Notes database and bucket separate.
2. Use a temporary Atlas config with `data_dir` pointing to a copy or synthetic
   Calendar files, and `[phone_sync]` pointing to staging with its service credentials.
   Run `atlas.exe --config path/to/staging.toml --preview-phone-calendar` to count
   readable calendar records and problems without modifying files or contacting the cloud.
3. Run `atlas.exe --config path/to/staging.toml --publish-phone-calendar America/New_York`
   using the desktop's actual IANA time zone. Publish assigns stable IDs to valid
   records in the configured folder and sends a bounded read-only snapshot. The command
   can be run again to refresh it. Use a backed-up copy and keep the desktop app closed
   on that same data folder during the one-time ID assignment.
4. Open staging Atlas. **Today** shows events and upcoming reminders. **Calendar**
   shows an agenda starting at the selected date. Open an event to see the time,
   location, recurrence and completion state. Open Calendar while online before testing
   an offline launch. The phone keeps the last downloaded snapshot, covering 31 days
   before the publish date and 120 days after it.

Atlas uses its desktop recurrence engine to calculate occurrences in that window.
The manual publish command creates a read-only snapshot.

### Stage ongoing Calendar sync and phone edits

Enable this separately from Notes sync in a staging desktop config with copied or
synthetic Calendar files. Use the configured Access desktop service token for this
connection. The Worker checks the signed service identity for snapshot publication,
reading the desktop queue and acknowledging changes.

```toml
[phone_calendar]
timezone = "America/New_York"

[phone_calendar.connection]
url = "https://atlas-staging.example.com"
access_credentials_file = "path/to/staging-access.json"
```

Set the zone to match the desktop calendar, then run Atlas with that config.
Desktop checks for changes every 20 seconds and refreshes the rolling snapshot when
its contents change. The phone can create, edit, delete, complete, and reopen
events. Use the recurrence controls in the event form for daily, weekly, monthly,
or yearly schedules. Editing or deleting a recurring event affects its entire
series. Completing or reopening it affects the selected occurrence.

Phone changes are saved locally before upload. The Pending changes panel shows
changes waiting for desktop Atlas and conflicts that can be exported or dismissed.
Use one desktop sync instance per workspace. Use the manual snapshot publisher only
for workspaces using the read-only preview.

### Publish the desktop dashboard

Set `include_dashboard = true` under `[phone_calendar]`, before the
`[phone_calendar.connection]` table. Use the same desktop service credential
as Calendar. Atlas publishes Lists, Recurring items, and dashboard Quick Notes
while the PC is running. On the phone, open **Lists** or **Recurring** from the
bottom navigation. **Today** shows unfinished list items, recurring reminders,
and Quick Notes. The phone can read the last downloaded copy offline. Change
these items from desktop Atlas.

**Lists** shows a tile for each list with its progress. Open a tile to read its items.
**Recurring** groups verification tasks separately and filters by category. Tap a card for
its notes and link.

In **Notes**, use the pin in the editor to keep a note at the top. Pins and the **Recent**
filter are stored on that phone and do not sync. The list hides the preview of notes titled
as a secret, password, passcode, token or API key.

This is a live dashboard snapshot. Local Git history, completion logs, Notes
Trash, and unrelated files are outside the snapshot. Notes and Calendar keep
their own sync connections.

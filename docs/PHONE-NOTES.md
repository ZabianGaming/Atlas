# Atlas Phone Notes

The phone client is a Home Screen web app. It keeps note text and pending changes in IndexedDB.
Cloudflare Workers and D1 hold the shared copy, so the phone can sync while the PC is off. Desktop
Atlas continues to use its local Markdown files. It sends and receives note changes about every 20
seconds while running with sync enabled.

## Connect the desktop

1. Install the Atlas executable that includes phone sync.
2. Store the Worker’s `ATLAS_SYNC_KEY` in a file readable by your Windows user, outside `data/`
   and outside Git. The key grants full read/write access to this one Notes workspace.
3. Add an opt-in section to your local `atlas.toml` and restart Atlas.

   ```toml
   [phone_sync]
   url = "https://atlas.example.com"
   key_file = "C:/Users/your-name/AppData/Local/Atlas/phone-sync.key"
   ```

4. Sync starts with every active desktop page that fits the pilot’s text limits. To try with
   sample notes first, launch Atlas with a separate `--config`, port, and data directory.
   Desktop connection problems are logged in `%LOCALAPPDATA%/Atlas/atlas.log`.

## Connect the iPhone

1. Open the Worker address in Safari. Use **Share → Add to Home Screen → Open as Web App**.
2. Launch Atlas Notes from its Home Screen icon. Open **Sync settings**, enter the same sync key,
   and wait for **Synced** and the local storage status.
3. Try reading, editing, and creating notes in airplane mode. Quit and reopen the Home Screen
   app while still offline. Reconnect and open Atlas to upload queued edits.

When two devices edit the same revision, the Cloudflare service keeps the server version and
saves the competing edit as a separate **(sync conflict)** note. Both devices download the two
versions. **Export unsynced notes** saves pending changes as JSON. Use it if an offline edit
needs a second copy before the next sync.

This pilot syncs titles and Markdown text. Browse desktop folders as sections, or search all
pages on the phone. New phone pages use the selected section when it exists on desktop;
pages created from All pages use Overview. Attachments, outline changes, Trash, and the
Quick Notes Inbox stay on desktop. A desktop deletion leaves the cloud copy intact and sync
will not recreate a previously synced page locally. The phone may show Markdown syntax and
attachment references in text. Each note body can be up to 256 KiB.

## Cloudflare deployment

`wrangler.jsonc` is at the repository root for the Git-connected `atlas` Worker.
The Worker serves the public app shell and requires the private sync key for all data API
requests. For a separate Cloudflare account, create a D1 database and update its binding ID.
Use a distinct D1 database and key for staging tests with non-production data.

```powershell
npx wrangler d1 migrations apply atlas-notes --remote
npx wrangler secret put ATLAS_SYNC_KEY
npx wrangler deploy
```

Use a randomly generated key of 32 or more URL-safe characters. Keep it out of Git and do not
paste it into a command-line argument. Git-connected production builds use the repository-root
configuration after the branch is merged. Never commit or deploy your `data/` directory.

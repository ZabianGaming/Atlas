# Receipts Tab Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the separately built Receipts app a tab in Atlas, and limit Atlas's private routes to the owner.

**Architecture:** Atlas's Worker forwards `/receipts/*` through a service binding to a `receipts` Worker that has its own code, database and photos. Atlas adds an owner check for its own routes, a sixth phone tab and a desktop link. It ships as three releases, because each waits on something different.

**Tech Stack:** Cloudflare Workers (plain JavaScript, `jose`, `node:test`), static PWA, Rust (axum, Askama).

**Spec:** `docs/atlas-handoff.md` in [Receipt-Scanner](https://github.com/ZabianGaming/Receipt-Scanner) at `e319196` (local copy: `C:\Tools\Receipt Scanner`). It contains the tested patch that Tasks 1 and 2 apply.

## Checked on 2026-12-27 against `c7735dc`

| Check | Result |
|---|---|
| Handoff patch | Applies cleanly. All 13 phone tests pass |
| `OWNER_EMAIL` | **Not set.** Release A is blocked until it is |
| `receipts` Worker | **Does not exist yet.** Release B is blocked until it does |
| `/receipts/api/*` in Access | **Not protected yet.** It reaches the Worker without a sign-in redirect |
| Unknown addresses | Return 500, as the handoff says |
| Merge to `main` | A deployment appeared 36 seconds after the last push to `main`, so treat every merge as a production release |
| Six tabs | Today's equal widths cut off labels at 320 px. The CSS in Task 3 fits all six at 393, 375 and 320 px |

## Releases

| Release | Tasks | Branch | Ships when |
|---|---|---|---|
| A. Owner only | 1 | `feat/receipts-owner-check` | Owner step 1 is done |
| B. Forwarding | 2 | `feat/receipts-forwarding` | A is live, owner step 2 is done and the `receipts` Worker is deployed |
| C. Tab and link | 3, 4 | `feat/receipts-tab` | B is live, Receipts reaches M2 and its trial confirms the three open points in the handoff |

Create each branch from `main` after the previous release. To start B early, branch it from A, because both edit the same lines.

## Owner steps

**1. Before release A**
- [ ] In Cloudflare **Zero Trust → Access controls → Applications**, open the Atlas application. Check that **Allow** lists only your email.
- [ ] Check that **Service Auth** lists only the desktop Atlas token. Atlas treats any service token admitted there as the desktop.
- [ ] Leave **Cookie Path Attribute** off.
- [ ] In `C:\Tools\Atlas`, run `npx wrangler secret put OWNER_EMAIL --name atlas` and enter the email you use to sign in to Atlas.

**2. Before release B**
- [ ] Add the paths `receipts/api/*` and `receipts/sign-in` to the **same** Access application. Leave the rest of `/receipts/` unprotected.
- [ ] In a private browser window, check that `/receipts/api/test` on the Atlas address redirects to sign-in.

**3. For every release:** approve the merge to `main`.

## Global Constraints

- Follow `AGENTS.md`. Never commit `atlas.toml`, the owner's email, tokens or credentials. Both repos are public.
- **Never run `wrangler deploy` from a feature branch in this work.** It replaces production and would skip the release conditions above.
- Keep the Worker address, `ATLAS_ACCESS_*` and all IndexedDB data unchanged.
- Never create files under `phone/public/receipts/`, or add `/receipts/` to `SHELL` in `sw.js`.
- Leave `phone/public/_headers` unchanged.
- Don't read the body or add processing when forwarding. Both Workers share 10 ms of CPU per request.
- Out of scope: how notes, calendar and lists are stored or synced, Receipts data in Finance or Calendar, and anything inside `/receipts/`.

## Review Focus

- `OWNER_EMAIL` saved with capitals or extra spaces: the owner still gets in. (Task 1)
- A wrong email saved in `OWNER_EMAIL`: the phone is refused, but unsent notes stay on it and saving the correct value fixes it. (Task 1 release check)
- A Receipts upload, or an error Receipts returns itself: passed through unchanged and not replaced by Atlas's 503. (Task 2)
- An address that only starts like Receipts, such as `/receipts-old`: normal 404, not forwarded. (Task 2)
- The two phone pages showing different tabs: a test fails. (Task 3)

---

### Task 1: Owner-only access and missing pages (release A)

**Files:**
- Modify: `phone/access.mjs`, `phone/worker.mjs`, `wrangler.jsonc`, `docs/PHONE-NOTES.md`
- Test: `phone/worker.test.mjs`

**Interfaces:**
- Produces: `accessSettings(env) -> { issuer, audience, owner } | null`, `isDesktop(claims) -> boolean`, `isOwner(claims, owner) -> boolean`; test fixture `fixture(t) -> { call, env, desktop }` with `env.ASSETS`.

- [ ] **Step 1: Write the failing tests.** Apply the patch's step 1 test changes (fixture changes and "only the owner and the desktop token can use the private routes"). Add `ASSETS: { fetch: async () => new Response('Not found', { status: 404 }) }` to the fixture's `env`, then add:

```js
test('the owner setting ignores capitals and surrounding spaces', async t => {
  const { call, env } = await fixture(t);
  env.OWNER_EMAIL = '  OWNER@example.com ';
  assert.equal((await call('/api/notes')).status, 200);
});

test('unknown addresses are not found and the deployed Worker can serve them', async t => {
  const { call } = await fixture(t);
  assert.equal((await call('/no-such-page', { token: null })).status, 404);
  const config = JSON.parse(readFileSync(new URL('../wrangler.jsonc', import.meta.url), 'utf8'));
  assert.equal(config.assets.binding, 'ASSETS');
});
```

Keep `wrangler.jsonc` free of comments so it can be parsed.

- [ ] **Step 2:** Run `npm test`. Expected: the owner and `ASSETS` tests fail.
- [ ] **Step 3: Apply the patch's step 1 code:** all of `access.mjs`, plus the import and `desktop` / `isOwner` lines in `worker.mjs`. Add `"binding": "ASSETS"` to `assets` in `wrangler.jsonc`.
- [ ] **Step 4:** Run `npm test`. Expected: 14 pass, 0 fail.
- [ ] **Step 5: Check the real asset handling locally.** Run `npx wrangler dev`, then request `/no-such-page` (404), `/notes` (200) and `/api/notes` (503, because no Access settings exist locally). Stop the server.
- [ ] **Step 6: Document it.** In `docs/PHONE-NOTES.md`, add `OWNER_EMAIL` to the list of required settings: a Worker secret holding the only email allowed to use Atlas, private routes return 503 without it, and it must be set before deploying.
- [ ] **Step 7:** Commit as `Limit Atlas to its owner and return 404 for missing pages`, then push the branch.
- [ ] **Step 8: Release after approval.** First confirm that `npx wrangler secret list --name atlas` lists `OWNER_EMAIL`. If it doesn't, stop. Merge, push `main` and wait for the deployment. Then check:
  - `/no-such-page` returns 404 and `/api/notes` redirects to sign-in when signed out.
  - A desktop note edit reaches the phone, a phone edit reaches the desktop, and `%LOCALAPPDATA%\Atlas\atlas.log` has no new errors.
  - If only the phone is refused, the saved email is wrong. Run `secret put` again. No new release is needed.

### Task 2: Forward `/receipts/*` (release B)

**Files:**
- Modify: `phone/worker.mjs`, `wrangler.jsonc`, `docs/PHONE-NOTES.md`
- Test: `phone/worker.test.mjs`

**Interfaces:**
- Consumes: the Task 1 fixture.
- Produces: `receiptsResponse(request, receipts) -> Promise<Response>`, and the `RECEIPTS` service binding.

- [ ] **Step 1: Write the failing tests.** Apply the patch's "Receipts requests go to the Receipts Worker" test, then add:

```js
test('Receipts gets uploads unchanged and its own errors are kept', async t => {
  const { env } = await fixture(t);
  let received;
  env.RECEIPTS = { fetch: async request => {
    received = { method: request.method, type: request.headers.get('Content-Type'), body: await request.text() };
    return new Response('too large', { status: 413, headers: { 'X-Receipts': 'yes' } });
  } };
  const response = await worker.fetch(new Request('https://atlas.example/receipts/api/files', {
    method: 'PUT', headers: { 'Content-Type': 'image/jpeg' }, body: 'photo',
  }), env);
  assert.deepEqual(received, { method: 'PUT', type: 'image/jpeg', body: 'photo' });
  assert.equal(response.status, 413);
  assert.equal(response.headers.get('X-Receipts'), 'yes');
});

test('only the Receipts address is forwarded', async t => {
  const { call, env } = await fixture(t);
  env.RECEIPTS = { fetch: async () => assert.fail('forwarded') };
  assert.equal((await call('/receipts-old')).status, 404);
  const config = JSON.parse(readFileSync(new URL('../wrangler.jsonc', import.meta.url), 'utf8'));
  for (const path of ['/receipts', '/receipts/*']) assert.ok(config.assets.run_worker_first.includes(path));
  assert.deepEqual(config.services, [{ binding: 'RECEIPTS', service: 'receipts' }]);
});
```

- [ ] **Step 2:** Run `npm test`. Expected: the three new tests fail.
- [ ] **Step 3: Apply the patch's step 3 code** in `worker.mjs`, and the handoff's step 3 `assets` and `services` settings in `wrangler.jsonc`.
- [ ] **Step 4:** Run `npm test`. Expected: 17 pass, 0 fail.
- [ ] **Step 5: Document it.** In `docs/PHONE-NOTES.md`, add the two Receipts paths to the Access instructions. Explain the `RECEIPTS` binding, that the `receipts` Worker must exist before deploying, and that it checks sign-in itself.
- [ ] **Step 6:** Commit as `Forward Receipts requests to its own Worker`, then push the branch.
- [ ] **Step 7: Release after approval.** First confirm that `npx wrangler deployments list --name receipts` succeeds and owner step 2 is done. Merge, push `main` and wait for the deployment. Then check:
  - `/receipts?q=a` redirects to `/receipts/?q=a`, and `/receipts/` shows the Receipts page.
  - `/receipts/api/test` redirects to sign-in when signed out.
  - Notes and calendar still sync both ways.
- [ ] **Step 8:** Ask the Receipts project to run its trial. Release C needs its confirmation of page files, iPhone sign-in and CPU time.

### Task 3: Phone tab (release C)

**Files:**
- Modify: `phone/public/index.html`, `phone/public/notes.html`, `phone/public/notes.css`, `phone/public/sw.js`
- Test: `phone/worker.test.mjs`

- [ ] **Step 1: Write the failing test:**

```js
test('both phone pages show the same six tabs and Receipts keeps its own offline copy', () => {
  const file = name => readFileSync(new URL('./public/' + name, import.meta.url), 'utf8');
  const tabs = page => [...file(page).match(/<nav class="phone-nav"[\s\S]*?<\/nav>/)[0].matchAll(/<a href="([^"]+)" id="([^"]+)"/g)].map(tab => tab.slice(1, 3));
  assert.deepEqual(tabs('index.html'), [['/', 'today-link'], ['/?view=calendar', 'calendar-link'], ['/?view=lists', 'lists-link'],
    ['/?view=recurring', 'recurring-link'], ['/receipts/', 'receipts-link'], ['/notes', 'notes-link']]);
  assert.deepEqual(tabs('notes.html'), tabs('index.html'));
  assert.ok(!file('sw.js').includes('/receipts'));
});
```

- [ ] **Step 2:** Run `npm test`. Expected: this test fails.
- [ ] **Step 3:** Add the handoff's Receipts link between **Recurring** and **Notes** in both pages.
- [ ] **Step 4: Fit six tabs.** In `notes.css`, set `gap: 0` on `.phone-nav`. On `.phone-nav a`, replace `flex: 1 1 0` with `flex: 1 1 auto` and `min-width: 0` with `min-width: 2.75rem`. Keep the font size.
- [ ] **Step 5:** Raise the `CACHE` number in `sw.js` by one from its value on `main` at that time (`v25` today).
- [ ] **Step 6:** Run `npm test`. Expected: 18 pass, 0 fail.
- [ ] **Step 7: Check the layout** in Playwright WebKit at 393, 375 and 320 px on `/` and `/notes`. Every label must be on one line and narrower than its tab, every tab at least 44 × 44 px, and the page must not scroll sideways.
- [ ] **Step 8:** Commit as `Add the Receipts tab to the phone app`. Send the Receipts project the new tab markup and CSS, because it keeps a copy.

### Task 4: Desktop link and docs (release C)

**Files:**
- Modify: `src/config.rs`, `src/main.rs`, `src/server/mod.rs`, `src/server/views.rs`, `templates/partials/shell_nav.html`, `docs/ROADMAP.md`, `docs/PHONE-NOTES.md`
- Modify (`Shell::new` callers): `src/server/calendar.rs`, `checklists.rs`, `dashboard.rs`, `notes_page.rs`, `recurring.rs`
- Test: `src/config.rs`, `tests/http_infra.rs`

**Interfaces:**
- Produces:
  - `PhoneSyncConfig::receipts_url(&self) -> String`
  - `AppState.receipts_url: Option<Arc<str>>`, `None` from `AppState::new`
  - `AppState::with_receipts_url(self, url: Option<String>) -> Self`
  - `AppState::shell(&self, nav: &'static str, snap: &Snapshot) -> Shell`
  - `Shell.receipts_url: Option<Arc<str>>`

- [ ] **Step 1: Write the failing tests.**

```rust
// src/config.rs
#[test]
fn receipts_url_handles_a_trailing_slash() {
    for url in ["https://atlas.example.com", "https://atlas.example.com/"] {
        let config = PhoneSyncConfig { url: url.into(), access_credentials_file: None, key_file: None };
        assert_eq!(config.receipts_url(), "https://atlas.example.com/receipts/");
    }
}

// tests/http_infra.rs
#[tokio::test]
async fn receipts_link_needs_phone_sync_and_survives_menu_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let plain = state(dir.path());
    let linked = plain.clone().with_receipts_url(Some("https://atlas.example.com/receipts/".into()));
    let link = r#"<a href="https://atlas.example.com/receipts/" target="_blank" rel="noopener">"#;
    for page in ["/", "/lists", "/notes", "/calendar", "/recurring", "/fragments/shell?nav=notes"] {
        assert!(body_string(get(&linked, page).await).await.contains(link), "{page}");
        assert!(!body_string(get(&plain, page).await).await.contains("/receipts/"), "{page}");
    }
}
```

- [ ] **Step 2:** Run `cargo test receipts`. Expected: it doesn't compile, because the methods don't exist.
- [ ] **Step 3: Implement the interfaces.** `AppState::shell` calls `Shell::new` with `self.clock.today()` and fills in `receipts_url`. Replace all `Shell::new` calls in the handlers with `state.shell(nav, &snap)`, so no page can miss the link. In `main.rs`, set the address from `config.phone_sync` before that value is moved into `phone_sync::start`.
- [ ] **Step 4: Add the link** after **Recurring** in `shell_nav.html`, only when `shell.receipts_url` is set, using the `receipt` icon and the attributes in the test.
- [ ] **Step 5:** Run `cargo test`, `cargo clippy --all-targets -- -D warnings` and `npm test`. Expected: everything passes with no warnings.
- [ ] **Step 6: Update the docs.** In `docs/ROADMAP.md`, move Receipts from planned to available. In `docs/PHONE-NOTES.md`, describe the tab, the desktop link, and that Receipts' data lives only in the cloud, not in `data/`.
- [ ] **Step 7:** Commit as `Link to Receipts from desktop Atlas`, then push the branch.
- [ ] **Step 8: Release after approval,** once the Receipts project confirms M2 and its trial results. Just before merging, check that `CACHE` in `sw.js` is higher than on `main`, or installed phones won't get the tab. Merge, push `main` and run `powershell -ExecutionPolicy Bypass -File scripts\build-exe.ps1`. Then check the desktop link, and on the iPhone from the home screen icon:
  - All six tabs open without leaving the app for Safari.
  - Signing in after the session expires returns to the right tab.
  - Receipts opens in airplane mode.
  - Notes written before the update are still there.

## Undoing a release

- **A or B:** revert the commit on `main` with the owner's approval and let it redeploy. For an urgent fix, `npx wrangler rollback --name atlas` restores the previous version first. `OWNER_EMAIL` can stay set.
- **C:** revert, then raise `CACHE` to a number that has never been used. Rebuild `atlas.exe`.
- No release changes Atlas's database, photos or `data/`.

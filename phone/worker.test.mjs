import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import test from 'node:test';
import { exportJWK, generateKeyPair, SignJWT } from 'jose';
import worker from './worker.mjs';
import { fileIcon, splitPhotos } from './public/note-photos.mjs';
import { editedRevision, receivedNote } from './public/storage.mjs';

const issuer = 'https://atlas-test.cloudflareaccess.com';
const audience = 'a'.repeat(64);
const keyPair = await generateKeyPair('RS256', { extractable: true });
const jwk = { ...await exportJWK(keyPair.publicKey), kid: 'test-key', alg: 'RS256' };

function assertion({ aud = audience, iss = issuer, expiry = '1h', desktop = false, email = 'Owner@Example.com' } = {}) {
  return new SignJWT(desktop ? { sub: '', common_name: '1'.repeat(32) + '.access' } : { email })
    .setProtectedHeader({ alg: 'RS256', kid: jwk.kid })
    .setIssuer(iss)
    .setAudience(aud)
    .setExpirationTime(expiry)
    .sign(keyPair.privateKey);
}

async function fixture(t) {
  const sqlite = new DatabaseSync(':memory:');
  t.after(() => sqlite.close());
  sqlite.exec(readFileSync(new URL('./migrations/0001_notes.sql', import.meta.url), 'utf8'));
  sqlite.exec(readFileSync(new URL('./migrations/0002_calendar.sql', import.meta.url), 'utf8'));
  sqlite.exec(readFileSync(new URL('./migrations/0003_calendar_changes.sql', import.meta.url), 'utf8'));
  sqlite.exec(readFileSync(new URL('./migrations/0004_dashboard.sql', import.meta.url), 'utf8'));
  const workspace = sqlite.prepare('SELECT id FROM workspace').get().id;
  const photos = new Map();
  const env = {
    ATLAS_ACCESS_ISSUER: issuer,
    ATLAS_ACCESS_AUD: audience,
    OWNER_EMAIL: 'owner@example.com',
    ASSETS: { fetch: async () => new Response('Not found', { status: 404 }) },
    PHOTOS: {
      head: key => photos.get(key) ?? null,
      get: key => photos.get(key) ?? null,
      put(key, data, options) {
        assert.equal(options.onlyIf.etagDoesNotMatch, '*');
        photos.set(key, { body: data, size: data.length, httpMetadata: options.httpMetadata });
      },
    },
    NOTES: {
      prepare(sql) {
        const statement = sqlite.prepare(sql);
        const query = args => ({
          first: column => {
            const row = statement.get(...args);
            return column ? row?.[column] : row;
          },
          all: () => ({ results: statement.all(...args) }),
          run: () => statement.run(...args),
        });
        return { ...query([]), bind: (...args) => query(args) };
      },
    },
  };
  t.mock.method(globalThis, 'fetch', async input => {
    assert.equal(String(input instanceof Request ? input.url : input), issuer + '/cdn-cgi/access/certs');
    return Response.json({ keys: [jwk] });
  });
  const authorized = await assertion();
  const call = (path, { token = authorized, body, space = workspace, origin, extra = {}, photo, method } = {}) => worker.fetch(new Request(
    `https://atlas.test${path}`,
    {
      method: method ?? (body || photo ? 'PUT' : 'GET'),
      headers: {
        ...(token ? { 'Cf-Access-Jwt-Assertion': token } : {}),
        ...(origin ? { Origin: origin } : {}),
        'X-Atlas-Workspace': space,
        'Content-Type': 'application/json',
        ...(photo ? { 'Content-Length': String(photo.length) } : {}),
        ...extra,
      },
      body: photo ?? (body && JSON.stringify(body)),
    },
  ), env);
  return { call, env, desktop: await assertion({ desktop: true }) };
}

test('Dashboard snapshots are private and only desktop can publish them', async t => {
  const { call, desktop } = await fixture(t);
  const path = '/api/dashboard';
  const body = {
    lists: [{ title: 'Home', items: [{ text: 'Replace filter', done: false }] }],
    recurring: [{ title: 'Pay rent' }],
    quick_notes: [{ text: 'Call the contractor' }],
  };
  assert.equal((await call(path, { token: null })).status, 401);
  assert.equal((await call(path, { body })).status, 403);
  assert.equal((await call(path, { token: desktop, body, space: 'other' })).status, 409);
  assert.equal((await call(path, { token: desktop, body: { ...body, lists: [{ title: 'Invalid' }] } })).status, 422);
  assert.equal((await (await call(path)).json()).dashboard, null);
  assert.equal((await call(path, { token: desktop, body })).status, 204);
  const response = await call(path);
  assert.match(response.headers.get('Cache-Control'), /no-store/);
  const first = await response.json();
  assert.deepEqual(first.dashboard, body);
  assert.equal((await call(path, { token: desktop, body })).status, 204);
  assert.deepEqual(await (await call(path)).json(), first);
  assert.equal((await call('/sign-in?return=lists')).headers.get('Location'), '/?view=lists');
});

test('Calendar snapshots are private, workspace-scoped and idempotent', async t => {
  const { call, desktop } = await fixture(t);
  const path = '/api/calendar';
  const body = { timezone: 'America/New_York', from: '2026-12-20', through: '2027-01-31', series: [{
    id: 'c'.repeat(32), title: 'Friday', location: null, time: null, end_time: null, reminder_days: 7,
    repeat: 'Weekly', dates: ['2026-12-25', '2027-01-01'], completed: ['2026-12-25'],
  }] };
  assert.equal((await call(path, { token: null })).status, 401);
  assert.equal((await call(path, { body })).status, 403);
  assert.equal((await call(path, { token: desktop, body, space: 'other' })).status, 409);
  assert.equal((await call(path, { token: desktop, body, origin: 'https://example.com' })).status, 403);
  assert.equal((await call(path, { token: desktop, body: { ...body, timezone: 'Invalid/Zone' } })).status, 422);
  assert.equal((await (await call(path)).json()).calendar, null);
  assert.equal((await call(path, { token: desktop, body })).status, 204);
  const first = await (await call(path)).json();
  assert.deepEqual(first.calendar, body);
  assert.equal((await call(path, { token: desktop, body })).status, 204);
  assert.deepEqual(await (await call(path)).json(), first);
  assert.equal((await call('/sign-in?return=calendar')).headers.get('Location'), '/?view=calendar');
});

test('Calendar queues retries once and only desktop can acknowledge changes', async t => {
  const { call, desktop } = await fixture(t);
  const path = '/api/calendar/changes';
  const change = { id: 'a'.repeat(32), event_id: 'b'.repeat(32), kind: 'completion', day: '2026-12-25', done: true };
  const submit = (options = {}) => call(path, { method: 'POST', body: change, ...options });
  assert.equal((await submit()).status, 409);
  assert.equal((await call('/api/calendar', { token: desktop, body: {
    timezone: 'UTC', from: '2026-12-01', through: '2027-01-01', editable: true, series: [],
  } })).status, 204);
  assert.equal((await submit({ token: null })).status, 401);
  assert.equal((await submit({ origin: 'https://example.com' })).status, 403);
  assert.equal((await submit({ space: 'wrong' })).status, 409);
  assert.deepEqual(await (await submit()).json(), { status: 'pending' });
  assert.deepEqual(await (await submit()).json(), { status: 'pending' });
  assert.equal((await submit({ body: { ...change, done: false } })).status, 409);
  assert.deepEqual((await (await call(path, { token: desktop })).json()).changes, [change]);
  const receipt = { id: change.id, status: 'applied' };
  assert.equal((await call(path, { method: 'PUT', body: receipt })).status, 405);
  assert.equal((await call(path, { method: 'PUT', token: desktop, body: receipt })).status, 200);
  assert.deepEqual(await (await submit()).json(), { status: 'applied' });
  assert.deepEqual((await (await call(path, { token: desktop })).json()).changes, []);
});

test('Calendar gates and validates series creation and removal', async t => {
  const { call, desktop } = await fixture(t);
  const id = 'a'.repeat(32);
  const day = '2026-12-25';
  const body = { id, event_id: id, kind: 'create', title: 'Weekly', location: null, day,
    time: '09:00', end_time: null, remind_days: 2,
    rule: { start: day, interval: 1, pattern: { weekly: { days: 16 } }, end: { after: 3 } } };
  const publish = full_editor => call('/api/calendar', { token: desktop, body: {
    timezone: 'UTC', from: day, through: '2027-02-01', editable: true, full_editor, series: [],
  } });
  const submit = change => call('/api/calendar/changes', { method: 'POST', body: change });
  assert.equal((await publish(false)).status, 204);
  assert.equal((await submit(body)).status, 409);
  assert.equal((await publish(true)).status, 204);
  assert.equal((await submit({ ...body, rule: { ...body.rule, pattern: { weekly: { days: 0 } } } })).status, 422);
  assert.equal((await submit({ ...body, rule: { ...body.rule, end: { on: '2026-01-01' } } })).status, 422);
  assert.equal((await submit(body)).status, 200);
  assert.equal((await submit({ id: 'b'.repeat(32), event_id: id, kind: 'delete', base: 'invalid' })).status, 422);
  assert.equal((await submit({ id: 'b'.repeat(32), event_id: id, kind: 'delete', base: '1'.repeat(16) })).status, 200);
});

test('private photos require access and reject unsafe formats and cross-workspace writes', async t => {
  const { call } = await fixture(t);
  const path = '/api/photos/' + 'a'.repeat(32);
  const photo = new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10, 9]);
  assert.equal((await call(path, { photo, token: null })).status, 401);
  assert.equal((await call(path, { photo, space: 'other' })).status, 409);
  assert.equal((await call(path, { photo, origin: 'https://example.com' })).status, 403);
  assert.equal((await call(path, { photo, extra: { 'Content-Length': String(26 * 1024 * 1024) } })).status, 413);
  assert.equal((await call(path, { photo: new TextEncoder().encode('<svg/>') })).status, 415);
  assert.equal((await call(path, { photo, extra: { 'Content-Length': '8' } })).status, 415);
  assert.equal((await call(path)).status, 404);
  assert.equal((await call(path, { photo })).status, 204);
  assert.equal((await call(path, { photo: photo.slice(0, 8) })).status, 204);
  assert.equal((await call(path, { token: null })).status, 401);
  const response = await call(path);
  assert.equal(response.headers.get('Content-Type'), 'image/png');
  assert.equal(response.headers.get('Cache-Control'), 'private, no-store');
  assert.deepEqual(new Uint8Array(await response.arrayBuffer()), photo);
});

test('photo parsing retains the desktop wrapper and leaves example code intact', () => {
  const id = 'a'.repeat(32);
  const image = `![Test\\] photo](/notes/attachments/${id}/photo.png)`;
  const positioned = `<span class="note-photo-free-wrap note-photo-wrap-right" style="--note-photo-width:197px;--note-photo-x:360px;--note-photo-y:11px">${image}</span>`;
  const body = `${positioned}Jan 4: $45\n\n` + '`' + image + '`\n~~~md\n' + image + '\n~~~\n' + image;
  const parts = splitPhotos(body);
  assert.deepEqual(parts.filter(part => part.id), [
    { source: positioned, id, alt: 'Test] photo' }, { source: image, id, alt: 'Test] photo' },
  ]);
  assert.equal(parts.map(part => part.source ?? part.text).join(''), body);
});

test('attached files are icons with a safe name', () => {
  const id = 'b'.repeat(32);
  const source = `![Car Seat.pdf](/notes/attachments/${id}/Car%20Seat.pdf?icon)`;
  assert.deepEqual(splitPhotos(source).filter(part => part.id), [{ source, id, alt: 'Car Seat.pdf', file: 'Car Seat.pdf' }]);
  assert.match(fileIcon('Car Seat.pdf'), />PDF<.*>Car Seat</);
  assert.doesNotMatch(fileIcon('<script>&.a<b'), /<script/);
});

test('notes require authentication and a matching workspace for writes', async t => {
  const { call } = await fixture(t);
  const path = '/api/notes';
  assert.equal((await call(path, { token: null })).status, 401);
  assert.equal((await call(path, { token: null, extra: { Authorization: 'Bearer the-old-key' } })).status, 401);
  assert.equal((await call(path, { token: await assertion({ aud: 'wrong-app' }) })).status, 401);
  assert.equal((await call(path, { token: await assertion({ iss: 'https://wrong.cloudflareaccess.com' }) })).status, 401);
  assert.equal((await call(path, { token: await assertion({ expiry: '1 second ago' }) })).status, 401);
  const body = { title: 'Private note', body: '', folder: '', base: null };
  assert.equal((await call(path + '/0123456789abcdef', { token: null, body })).status, 401);
  assert.equal((await call(path + '/0123456789abcdef', { origin: 'https://example.test', body })).status, 403);
  assert.equal((await call(path + '/0123456789abcdef', { space: 'wrong', body })).status, 409);
  const page = await call(path);
  assert.equal(page.headers.get('cache-control'), 'private, no-store');
  assert.deepEqual((await page.json()).notes, []);
});

test('previous Calendar links redirect to the root while preserving the selected view', async () => {
  for (const path of ['/calendar', '/calendar.html', '/calendar/']) {
    const response = await worker.fetch(new Request('https://atlas.test' + path + '?view=calendar'), {});
    assert.equal(response.status, 302);
    assert.equal(response.headers.get('Location'), '/?view=calendar');
  }
});

test('sign-in sends an authenticated browser back to the app shell', async t => {
  const { call } = await fixture(t);
  assert.equal((await call('/sign-in', { token: null })).status, 401);
  const response = await call('/sign-in');
  assert.equal(response.status, 303);
  assert.equal(response.headers.get('location'), '/notes');
  assert.equal((await call('/sign-in?return=today')).headers.get('location'), '/');
  assert.equal(response.headers.get('cache-control'), 'no-store');
});

test('concurrent changes preserve both versions and retries keep one conflict copy', async t => {
  const { call, desktop } = await fixture(t);
  const path = '/api/notes/0123456789abcdef';
  const note = { title: 'Trip', body: 'Original', folder: 'Travel', base: null };
  const first = await (await call(path, { body: note })).json();
  assert.equal(first.note.revision, 1);
  const pc = await (await call(path, { body: { ...note, base: 1, body: 'Desktop edit' } })).json();
  assert.equal(pc.note.revision, 2);
  const draft = { body: { ...note, base: 1, body: 'Offline phone edit' } };
  const phone = await (await call(path, draft)).json();
  assert.equal(phone.note.body, 'Offline phone edit');
  assert.equal(phone.note.revision, 3);
  assert.equal(phone.conflict.body, 'Desktop edit');
  assert.equal(phone.conflict.conflict_of, first.note.id);
  assert.equal((await (await call(path, draft)).json()).note.revision, 3);
  assert.equal((await (await call('/api/notes')).json()).notes.length, 2);

  const stale = { token: desktop, body: { ...note, base: 2, body: 'Later desktop edit' } };
  const late = await (await call(path, stale)).json();
  assert.equal(late.note.body, 'Offline phone edit');
  assert.equal(late.conflict.body, 'Later desktop edit');
  assert.equal((await (await call(path, stale)).json()).conflict.id, late.conflict.id);
  assert.equal((await (await call('/api/notes')).json()).notes.length, 3);

  // A retry with more text after a lost response replaces this phone's own earlier save.
  const { title, folder } = note;
  const longer = { ...note, base: 1, body: 'Offline phone edit, continued', sent: { title, folder, body: 'Offline phone edit' } };
  const continued = await (await call(path, { body: longer })).json();
  assert.equal(continued.note.body, longer.body);
  assert.equal(continued.conflict, undefined);
});

test('typing through repeated syncs continues from the newest saved revision', () => {
  const type = (note, body, base) => ({ ...note, body, revision: editedRevision(note, base), draft: body });
  const cloud = (body, revision) => ({ id: 'n', title: '', folder: '', body, revision });
  // The editor opened at revision 1 and never learns about later ones.
  let note = type(cloud('a', 1), 'ab', 1);
  note = receivedNote(note, cloud('ab', 2), note);
  assert.equal(note.draft, undefined);
  assert.equal(receivedNote(note, cloud('ab', 2)), undefined);
  note = type(note, 'abc', 1);
  assert.equal(note.revision, 2);
  const submitted = note;
  note = type(note, 'abcd', 1);
  note = receivedNote(note, cloud('abc', 3), submitted);
  assert.deepEqual([note.body, note.revision, Boolean(note.draft)], ['abcd', 3, true]);
  assert.equal(receivedNote(note, cloud('Desktop edit', 4)), undefined);
  note = receivedNote(note, cloud('abcd', 4), note);
  assert.equal(type(note, 'abcde', 1).revision, 4);

  // A desktop edit downloaded behind the open editor is a real conflict, so the old base is sent.
  note = receivedNote(note, cloud('Desktop edit', 5));
  assert.equal(type(note, 'abcde', 1).revision, 1);
  // A note created on this phone has no base revision.
  let created = { ...cloud('x', null), draft: 'x' };
  created = receivedNote(created, cloud('x', 1), created);
  assert.equal(type(created, 'xy', null).revision, 1);
});

test('only the owner and the desktop token can use the private routes', async t => {
  const { call, env, desktop } = await fixture(t);
  const other = await assertion({ email: 'someone@example.com' });
  const unnamed = await assertion({ email: null });
  for (const path of ['/api/notes', '/api/calendar', '/api/dashboard', '/api/photos/' + 'a'.repeat(32), '/sign-in']) {
    assert.equal((await call(path, { token: other })).status, 403, path);
    assert.equal((await call(path, { token: unnamed })).status, 403, path);
  }
  assert.equal((await call('/api/notes')).status, 200);
  assert.equal((await call('/api/notes', { token: desktop })).status, 200);
  delete env.OWNER_EMAIL;
  assert.equal((await call('/api/notes')).status, 503);
});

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

test('a refused sign-in explains why and links back to Atlas', async t => {
  const { call } = await fixture(t);
  const response = await call('/sign-in', { token: await assertion({ email: 'someone@example.com' }) });
  assert.equal(response.status, 403);
  assert.match(response.headers.get('Content-Type'), /^text\/html/);
  assert.match(await response.text(), /cannot use Atlas[\s\S]*<a href="\/">/);
});

test('Receipts requests go to the Receipts Worker and its failures stay contained', async t => {
  const { call, env } = await fixture(t);
  assert.equal((await call('/receipts?q=a')).headers.get('Location'), '/receipts/?q=a');
  const unavailable = await call('/receipts/');
  assert.equal(unavailable.status, 503);
  assert.match(await unavailable.text(), /<a href="\/">/);
  const seen = [];
  env.RECEIPTS = { fetch: async request => { seen.push(request); return new Response('receipts'); } };
  assert.equal(await (await call('/receipts/api/list?q=a')).text(), 'receipts');
  assert.equal(new URL(seen[0].url).pathname, '/receipts/api/list');
  assert.ok(seen[0].headers.get('Cf-Access-Jwt-Assertion'));
  env.RECEIPTS = { fetch: async () => { throw new Error('down'); } };
  assert.equal((await call('/receipts/')).status, 503);
  assert.equal((await call('/api/notes')).status, 200);
});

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

test('both phone pages show the same six tabs and Receipts keeps its own offline copy', () => {
  const file = name => readFileSync(new URL('./public/' + name, import.meta.url), 'utf8');
  const tabs = page => [...file(page).match(/<nav class="phone-nav"[\s\S]*?<\/nav>/)[0].matchAll(/<a href="([^"]+)" id="([^"]+)"/g)].map(tab => tab.slice(1, 3));
  assert.deepEqual(tabs('index.html'), [['/', 'today-link'], ['/?view=calendar', 'calendar-link'], ['/?view=lists', 'lists-link'],
    ['/?view=recurring', 'recurring-link'], ['/receipts/', 'receipts-link'], ['/notes', 'notes-link']]);
  assert.deepEqual(tabs('notes.html'), tabs('index.html'));
  assert.ok(!file('sw.js').includes('/receipts'));
});

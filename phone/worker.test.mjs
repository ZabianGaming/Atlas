import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import test from 'node:test';
import worker from './worker.mjs';

function fixture(t) {
  const sqlite = new DatabaseSync(':memory:');
  t.after(() => sqlite.close());
  sqlite.exec(readFileSync(new URL('./migrations/0001_notes.sql', import.meta.url), 'utf8'));
  const workspace = sqlite.prepare('SELECT id FROM workspace').get().id;
  const env = {
    ATLAS_SYNC_KEY: 'local_test_key_0123456789_abcdef_abcdef',
    NOTES: {
      prepare(sql) {
        const statement = sqlite.prepare(sql);
        const query = args => ({
          first: column => {
            const row = statement.get(...args);
            return column ? row?.[column] : row;
          },
          all: () => ({ results: statement.all(...args) }),
        });
        return { ...query([]), bind: (...args) => query(args) };
      },
    },
  };
  const call = (path, { auth = true, body, space = workspace } = {}) => worker.fetch(new Request(
    `https://atlas.test/api/notes${path}`,
    {
      method: body ? 'PUT' : 'GET',
      headers: {
        ...(auth ? { Authorization: `Bearer ${env.ATLAS_SYNC_KEY}` } : {}),
        'X-Atlas-Workspace': space,
        'Content-Type': 'application/json',
      },
      body: body && JSON.stringify(body),
    },
  ), env);
  return { call };
}

test('notes require authentication and a matching workspace for writes', async t => {
  const { call } = fixture(t);
  assert.equal((await call('', { auth: false })).status, 401);
  const body = { title: 'Private note', body: '', folder: '', base: null };
  assert.equal((await call('/0123456789abcdef', { auth: false, body })).status, 401);
  assert.equal((await call('/0123456789abcdef', { space: 'wrong', body })).status, 409);
  const page = await call('');
  assert.equal(page.headers.get('cache-control'), 'private, no-store');
  assert.deepEqual((await page.json()).notes, []);
});

test('concurrent changes preserve both versions and retries keep one conflict copy', async t => {
  const { call } = fixture(t);
  const path = '/0123456789abcdef';
  const note = { title: 'Trip', body: 'Original', folder: 'Travel', base: null };
  const first = await (await call(path, { body: note })).json();
  assert.equal(first.note.revision, 1);
  const pc = await (await call(path, { body: { ...note, base: 1, body: 'Desktop edit' } })).json();
  assert.equal(pc.note.revision, 2);
  const draft = { body: { ...note, base: 1, body: 'Offline phone edit' } };
  const phone = await (await call(path, draft)).json();
  assert.equal(phone.note.body, 'Desktop edit');
  assert.equal(phone.conflict.body, 'Offline phone edit');
  assert.equal(phone.conflict.conflict_of, first.note.id);
  const retry = await (await call(path, draft)).json();
  assert.equal(retry.conflict.id, phone.conflict.id);
  assert.equal((await (await call('')).json()).notes.length, 2);
});

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import test from 'node:test';
import { exportJWK, generateKeyPair, SignJWT } from 'jose';
import worker from './worker.mjs';

const issuer = 'https://atlas-test.cloudflareaccess.com';
const audience = 'a'.repeat(64);
const keyPair = await generateKeyPair('RS256', { extractable: true });
const jwk = { ...await exportJWK(keyPair.publicKey), kid: 'test-key', alg: 'RS256' };

function assertion({ aud = audience, iss = issuer, expiry = '1h' } = {}) {
  return new SignJWT({})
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
  const workspace = sqlite.prepare('SELECT id FROM workspace').get().id;
  const env = {
    ATLAS_ACCESS_ISSUER: issuer,
    ATLAS_ACCESS_AUD: audience,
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
  t.mock.method(globalThis, 'fetch', async input => {
    assert.equal(String(input instanceof Request ? input.url : input), issuer + '/cdn-cgi/access/certs');
    return Response.json({ keys: [jwk] });
  });
  const authorized = await assertion();
  const call = (path, { token = authorized, body, space = workspace, origin, extra = {} } = {}) => worker.fetch(new Request(
    `https://atlas.test${path}`,
    {
      method: body ? 'PUT' : 'GET',
      headers: {
        ...(token ? { 'Cf-Access-Jwt-Assertion': token } : {}),
        ...(origin ? { Origin: origin } : {}),
        'X-Atlas-Workspace': space,
        'Content-Type': 'application/json',
        ...extra,
      },
      body: body && JSON.stringify(body),
    },
  ), env);
  return { call };
}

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

test('sign-in sends an authenticated browser back to the app shell', async t => {
  const { call } = await fixture(t);
  assert.equal((await call('/sign-in', { token: null })).status, 401);
  const response = await call('/sign-in');
  assert.equal(response.status, 303);
  assert.equal(response.headers.get('location'), '/');
  assert.equal(response.headers.get('cache-control'), 'no-store');
});

test('concurrent changes preserve both versions and retries keep one conflict copy', async t => {
  const { call } = await fixture(t);
  const path = '/api/notes/0123456789abcdef';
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
  assert.equal((await (await call('/api/notes')).json()).notes.length, 2);
});

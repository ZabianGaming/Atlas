import { accessSettings, accessClaims, isDesktop, isOwner } from './access.mjs';
import { photoResponse } from './photos.mjs';
import { calendarResponse, calendarChanges } from './calendar.mjs';
import { dashboardResponse } from './dashboard.mjs';

const ID = /^(?:[a-f0-9]{16}|[a-f0-9]{32})$/;
const encoder = new TextEncoder();
const BODY_LIMIT = 1600 * 1024;
const PAGE_SIZE = 12;

function json(data, status = 200) {
  return Response.json(data, {
    status,
    headers: { 'Cache-Control': 'private, no-store', 'X-Content-Type-Options': 'nosniff' },
  });
}

// The Home Screen app has no back button, so a page that replaces it needs a way back.
function notice(message, status) {
  return new Response(`<!doctype html><html lang="en"><meta charset="utf-8"><title>Atlas</title>
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<link rel="stylesheet" href="/notes.css">
<main class="page-header"><div><p>${message}</p><p><a href="/">Back to Atlas</a></p></div></main></html>`, {
    status,
    headers: {
      'Content-Type': 'text/html; charset=utf-8',
      'Cache-Control': 'no-store',
      'Content-Security-Policy': "default-src 'none'; style-src 'self'; font-src 'self'; frame-ancestors 'none'",
      'X-Content-Type-Options': 'nosniff',
    },
  });
}

async function readMutation(request) {
  const reader = request.body?.getReader();
  if (!reader) return null;
  const decoder = new TextDecoder('utf-8', { fatal: true });
  let payload = '';
  let bytes = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      bytes += value.byteLength;
      if (bytes > BODY_LIMIT) {
        await reader.cancel();
        return null;
      }
      payload += decoder.decode(value, { stream: true });
    }
    const note = JSON.parse(payload + decoder.decode());
    if (typeof note?.title !== 'string' || note.title.length > 240 || /[\r\n]/.test(note.title)
      || typeof note.body !== 'string' || encoder.encode(note.body).length > 256 * 1024
      || typeof note.folder !== 'string' || note.folder.length > 512 || /[\r\n]/.test(note.folder)
      || (note.base !== null && (!Number.isSafeInteger(note.base) || note.base < 1))) return null;
    return note;
  } catch {
    return null;
  }
}

async function insert(db, id, { title, body, folder }, conflictOf = null) {
  return db.prepare(`INSERT INTO notes (id, title, body, folder, revision, conflict_of)
    VALUES (?, ?, ?, ?, 1, ?) ON CONFLICT(id) DO NOTHING RETURNING *`)
    .bind(id, title, body, folder, conflictOf).first();
}

function find(db, id) {
  return db.prepare('SELECT * FROM notes WHERE id = ?').bind(id).first();
}

function sameText(left, right) {
  return left.title === right.title && left.body === right.body && left.folder === right.folder;
}

// The same copy can be requested again after a lost response without creating another note.
async function saveCopy(db, id, content, identity) {
  const digest = await crypto.subtle.digest('SHA-256', encoder.encode(JSON.stringify([
    id, identity, content.title, content.body, content.folder,
  ])));
  const copyId = Array.from(new Uint8Array(digest).slice(0, 16), b => b.toString(16).padStart(2, '0')).join('');
  const suffix = ' (sync conflict)';
  const title = (content.title || 'Untitled').slice(0, 240 - suffix.length) + suffix;
  return await insert(db, copyId, { ...content, title }, id) ?? await find(db, copyId);
}

function update(db, id, draft, revision) {
  return db.prepare(`UPDATE notes SET title = ?, body = ?, folder = ?, revision = revision + 1
      WHERE id = ? AND revision = ? RETURNING *`)
    .bind(draft.title, draft.body, draft.folder, id, revision).first();
}

// Text typed on the phone stays in the note. The version it replaces is kept as a copy, unless it is
// text this phone already sent in `sent` without receiving the response.
async function savePhone(db, id, draft) {
  for (let attempt = 0; attempt < 3; attempt++) {
    const current = await find(db, id);
    if (!current) break;
    if (sameText(current, draft)) return json({ note: current });
    const conflict = draft.sent && sameText(current, draft.sent) ? undefined : await saveCopy(db, id, current, current.revision);
    const note = await update(db, id, draft, current.revision);
    if (note) return json({ note, conflict });
  }
  return json({ error: 'The synced note is changing. Your draft was kept on this device.' }, 409);
}

async function save(db, id, draft, desktop) {
  let note = await find(db, id);
  if (note && sameText(note, draft)) return json({ note });
  const written = draft.base === null
    ? await insert(db, id, draft)
    : await update(db, id, draft, draft.base);
  if (written) return json({ note: written });
  if (!desktop) return savePhone(db, id, draft);

  note = await find(db, id);
  if (!note) return json({ error: 'The synced note is missing. Your draft was kept on this device.' }, 409);
  if (sameText(note, draft)) return json({ note });

  return json({ note, conflict: await saveCopy(db, id, draft, draft.base) });
}

// Receipts is a separate Worker that does its own sign-in checks. Pass the request through unchanged,
// and keep its failures away from the rest of Atlas.
async function receiptsResponse(request, receipts) {
  try {
    if (receipts) return await receipts.fetch(request);
  } catch (error) {
    console.error('Receipts Worker failed', error?.message);
  }
  return new Response('Receipts is unavailable right now. The rest of Atlas still works.', {
    status: 503,
    headers: { 'Content-Type': 'text/plain; charset=utf-8', 'Cache-Control': 'no-store', 'X-Content-Type-Options': 'nosniff' },
  });
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (['/calendar', '/calendar.html', '/calendar/'].includes(url.pathname)) {
      return new Response(null, { status: 302, headers: { Location: '/' + url.search } });
    }
    if (url.pathname === '/receipts') {
      return new Response(null, { status: 302, headers: { Location: '/receipts/' + url.search } });
    }
    if (url.pathname.startsWith('/receipts/')) return receiptsResponse(request, env.RECEIPTS);
    const signingIn = request.method === 'GET' && url.pathname === '/sign-in';
    if (!signingIn && !url.pathname.startsWith('/api/')) return env.ASSETS.fetch(request);
    const access = accessSettings(env);
    if (!access || !env.NOTES) {
      return json({ error: 'Cloud sync is not configured.' }, 503);
    }
    const claims = await accessClaims(request, access);
    if (!claims) return json({ error: 'Sign in to sync Atlas.' }, 401);
    const desktop = isDesktop(claims);
    if (!desktop && !isOwner(claims, access.owner)) {
      const message = 'This account cannot use Atlas.';
      return signingIn ? notice(message, 403) : json({ error: message }, 403);
    }
    if (signingIn) {
      const destination = url.searchParams.get('return');
      const location = ['calendar', 'lists', 'recurring'].includes(destination)
        ? '/?view=' + destination : destination === 'today' ? '/' : '/notes';
      return new Response(null, { status: 303, headers: { Location: location, 'Cache-Control': 'no-store' } });
    }
    const workspace = await env.NOTES.prepare('SELECT id FROM workspace WHERE singleton = 1').first('id');
    if (!workspace) return json({ error: 'Cloud sync database is not initialized.' }, 503);
    if (['/api/calendar', '/api/calendar/changes', '/api/dashboard'].includes(url.pathname)) {
      if (url.pathname === '/api/dashboard') return dashboardResponse(request, env.NOTES, workspace, json, desktop);
      if (url.pathname === '/api/calendar/changes') return calendarChanges(request, env.NOTES, workspace, json, desktop);
      return calendarResponse(request, env.NOTES, workspace, json, desktop);
    }
    const photo = url.pathname.match(/^\/api\/photos\/([a-f0-9]{32})$/);
    if (photo) return photoResponse(request, env.PHOTOS, workspace, photo[1]);
    if (request.method === 'GET' && url.pathname === '/api/notes') {
      const after = url.searchParams.get('after') ?? '';
      if (after && !ID.test(after)) return json({ error: 'Invalid page cursor.' }, 400);
      const { results: notes } = await env.NOTES.prepare('SELECT * FROM notes WHERE id > ? ORDER BY id LIMIT ?')
        .bind(after, PAGE_SIZE).all();
      return json({ workspace, notes, next: notes.length === PAGE_SIZE ? notes.at(-1).id : null });
    }
    const id = url.pathname.match(/^\/api\/notes\/([^/]+)$/)?.[1];
    if (request.method === 'PUT' && id && ID.test(id)) {
      const origin = request.headers.get('Origin');
      if ((origin !== null && origin !== url.origin) || request.headers.get('Sec-Fetch-Site') === 'cross-site') {
        return json({ error: 'Cross-site writes are refused.' }, 403);
      }
      if (request.headers.get('X-Atlas-Workspace') !== workspace) {
        return json({ error: 'The cloud workspace changed. Your draft was kept on this device.' }, 409);
      }
      if (!request.headers.get('Content-Type')?.startsWith('application/json')) return json({ error: 'JSON required.' }, 415);
      const mutation = await readMutation(request);
      if (!mutation) return json({ error: 'Invalid note or note exceeds the 256 KiB limit.' }, 422);
      return save(env.NOTES, id, mutation, desktop);
    }
    return json({ error: 'Not found.' }, 404);
  },
};

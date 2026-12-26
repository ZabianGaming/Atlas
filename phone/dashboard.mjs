import { readBody, rejectWrite } from './calendar.mjs';

export async function dashboardResponse(request, db, workspace, json, desktop) {
  if (request.method === 'GET') {
    const row = await db.prepare('SELECT snapshot, synced_at FROM dashboard_snapshot WHERE singleton = 1').first();
    return json({ workspace, dashboard: row ? JSON.parse(row.snapshot) : null, synced_at: row?.synced_at ?? null });
  }
  if (request.method !== 'PUT') return json({ error: 'Method not allowed.' }, 405);
  if (!desktop) return json({ error: 'Use the desktop credential to publish the dashboard.' }, 403);
  const rejection = rejectWrite(request, workspace, json);
  if (rejection) return rejection;
  const data = await readBody(request, 512 * 1024);
  if (!Array.isArray(data?.lists) || !Array.isArray(data.recurring) || !Array.isArray(data.quick_notes)
    || !data.lists.every(list => list && typeof list.title === 'string' && Array.isArray(list.items)
      && list.items.every(item => item && typeof item.text === 'string'))
    || !data.recurring.every(item => item && typeof item.title === 'string')
    || !data.quick_notes.every(note => note && typeof note.text === 'string')) {
    return json({ error: 'Invalid dashboard snapshot or size exceeds 512 KiB.' }, 422);
  }
  await db.prepare(`INSERT INTO dashboard_snapshot (singleton, snapshot, synced_at) VALUES (1, ?, ?)
    ON CONFLICT(singleton) DO UPDATE SET snapshot = excluded.snapshot, synced_at = excluded.synced_at
    WHERE dashboard_snapshot.snapshot <> excluded.snapshot`).bind(JSON.stringify(data), new Date().toISOString()).run();
  return new Response(null, { status: 204, headers: { 'Cache-Control': 'private, no-store' } });
}

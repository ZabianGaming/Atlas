const MAX_SNAPSHOT = 512 * 1024;
const date = value => typeof value === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(value)
  && new Date(value).toJSON()?.slice(0, 10) === value;
const time = value => value === null || (typeof value === 'string' && /^(?:[01]\d|2[0-3]):[0-5]\d$/.test(value));
const optionalText = value => value === null || typeof value === 'string';

function validSnapshot(data) {
  if (!data || typeof data.timezone !== 'string' || !date(data.from) || !date(data.through)
    || data.from > data.through || !Array.isArray(data.series)) return false;
  try {
    new Intl.DateTimeFormat('en', { timeZone: data.timezone });
  } catch {
    return false;
  }
  const ids = new Set();
  for (const entry of data.series) {
    if (!entry || typeof entry.id !== 'string' || !/^[a-f0-9]{32}$/.test(entry.id) || ids.has(entry.id)
      || typeof entry.title !== 'string' || !entry.title.trim()
      || !time(entry.time) || !time(entry.end_time)
      || !optionalText(entry.location) || !optionalText(entry.repeat)
      || !Number.isSafeInteger(entry.reminder_days) || entry.reminder_days < 0
      || !Array.isArray(entry.dates) || !entry.dates.length || !Array.isArray(entry.completed)) return false;
    if (!entry.dates.every((day, index) => date(day) && day >= data.from && day <= data.through
      && (!index || day > entry.dates[index - 1]))) return false;
    const dates = new Set(entry.dates);
    if (!entry.completed.every(day => dates.has(day))) return false;
    ids.add(entry.id);
  }
  return true;
}

async function readSnapshot(request) {
  const reader = request.body?.getReader();
  if (!reader) return null;
  const decoder = new TextDecoder('utf-8', { fatal: true });
  let text = '';
  let bytes = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      bytes += value.length;
      if (bytes > MAX_SNAPSHOT) {
        await reader.cancel();
        return null;
      }
      text += decoder.decode(value, { stream: true });
    }
    const value = JSON.parse(text + decoder.decode());
    return validSnapshot(value) ? JSON.stringify(value) : null;
  } catch {
    return null;
  }
}

export async function calendarResponse(request, db, workspace, json) {
  if (request.method === 'GET') {
    const row = await db.prepare('SELECT snapshot, synced_at FROM calendar_preview WHERE singleton = 1').first();
    return json({ workspace, calendar: row ? JSON.parse(row.snapshot) : null, synced_at: row?.synced_at ?? null });
  }
  if (request.method !== 'PUT') return json({ error: 'Method not allowed.' }, 405);
  const origin = request.headers.get('Origin');
  if ((origin && origin !== new URL(request.url).origin) || request.headers.get('Sec-Fetch-Site') === 'cross-site') {
    return json({ error: 'Cross-site writes are refused.' }, 403);
  }
  if (request.headers.get('X-Atlas-Workspace') !== workspace) {
    return json({ error: 'The cloud workspace changed.' }, 409);
  }
  const snapshot = await readSnapshot(request);
  if (!snapshot) return json({ error: 'Invalid Calendar snapshot or size exceeds 512 KiB.' }, 422);
  await db.prepare(`INSERT INTO calendar_preview (singleton, snapshot, synced_at) VALUES (1, ?, ?)
    ON CONFLICT(singleton) DO UPDATE SET snapshot = excluded.snapshot, synced_at = excluded.synced_at
    WHERE calendar_preview.snapshot <> excluded.snapshot`).bind(snapshot, new Date().toISOString()).run();
  return new Response(null, { status: 204, headers: { 'Cache-Control': 'private, no-store' } });
}

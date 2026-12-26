const MAX_SNAPSHOT = 512 * 1024;
const date = value => typeof value === 'string' && /^\d{4}-\d{2}-\d{2}$/.test(value)
  && new Date(value).toJSON()?.slice(0, 10) === value;
const time = value => value === null || (typeof value === 'string' && /^(?:[01]\d|2[0-3]):[0-5]\d$/.test(value));
const optionalText = value => value === null || typeof value === 'string';
const id = value => typeof value === 'string' && /^[a-f0-9]{32}$/.test(value);
const revision = value => typeof value === 'string' && /^[a-f0-9]{16}$/.test(value);
const integer = (value, min, max) => Number.isInteger(value) && value >= min && value <= max;
const weekdays = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];
const variant = value => value !== null && typeof value === 'object'
  && !Array.isArray(value) && Object.keys(value).length === 1;

function validMonthDay(value, maxDay = 31) {
  return variant(value) && (integer(value.day, 1, maxDay)
    || (integer(value.weekday?.ordinal, 1, 5) && weekdays.includes(value.weekday.day)));
}

function validRule(rule, day) {
  if (rule === null || rule === undefined) return true;
  if (rule.start !== day || !integer(rule.interval, 1, 4294967295)) return false;
  const { pattern, end } = rule;
  const yearly = pattern?.yearly;
  const month = yearly?.month;
  const validPattern = pattern === 'daily' || (variant(pattern) && (integer(pattern.weekly?.days, 1, 127)
    || validMonthDay(pattern.monthly?.on)
    || (integer(month, 1, 12) && validMonthDay(yearly.on, new Date(Date.UTC(2000, month, 0)).getUTCDate()))));
  return validPattern && (end === 'never' || (variant(end) && (integer(end.after, 1, 4294967295)
    || (date(end.on) && end.on >= day))));
}

function validSnapshot(data) {
  if (!data || typeof data.timezone !== 'string' || !date(data.from) || !date(data.through)
    || data.from > data.through || !Array.isArray(data.series)
    || (data.editable !== undefined && typeof data.editable !== 'boolean')) return false;
  try {
    new Intl.DateTimeFormat('en', { timeZone: data.timezone });
  } catch {
    return false;
  }
  const ids = new Set();
  for (const entry of data.series) {
    if (!entry || !id(entry.id) || ids.has(entry.id)
      || (data.editable && !revision(entry.revision))
      || (entry.delete_revision !== undefined && !revision(entry.delete_revision))
      || (entry.start_date !== undefined && (!date(entry.start_date) || !validRule(entry.rule, entry.start_date)))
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

export async function readBody(request, limit) {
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
      if (bytes > limit) {
        await reader.cancel();
        return null;
      }
      text += decoder.decode(value, { stream: true });
    }
    return JSON.parse(text + decoder.decode());
  } catch {
    return null;
  }
}

export function rejectWrite(request, workspace, json) {
  const origin = request.headers.get('Origin');
  if ((origin && origin !== new URL(request.url).origin) || request.headers.get('Sec-Fetch-Site') === 'cross-site') {
    return json({ error: 'Cross-site writes are refused.' }, 403);
  }
  if (request.headers.get('X-Atlas-Workspace') !== workspace) {
    return json({ error: 'The cloud workspace changed.' }, 409);
  }
}

export async function calendarResponse(request, db, workspace, json, desktop) {
  if (request.method === 'GET') {
    const row = await db.prepare('SELECT snapshot, synced_at FROM calendar_preview WHERE singleton = 1').first();
    return json({ workspace, calendar: row ? JSON.parse(row.snapshot) : null, synced_at: row?.synced_at ?? null });
  }
  if (request.method !== 'PUT') return json({ error: 'Method not allowed.' }, 405);
  if (!desktop) return json({ error: 'Use the desktop credential to publish Calendar.' }, 403);
  const rejection = rejectWrite(request, workspace, json);
  if (rejection) return rejection;
  const snapshot = await readBody(request, MAX_SNAPSHOT);
  if (!validSnapshot(snapshot)) return json({ error: 'Invalid Calendar snapshot or size exceeds 512 KiB.' }, 422);
  await db.prepare(`INSERT INTO calendar_preview (singleton, snapshot, synced_at) VALUES (1, ?, ?)
    ON CONFLICT(singleton) DO UPDATE SET snapshot = excluded.snapshot, synced_at = excluded.synced_at
    WHERE calendar_preview.snapshot <> excluded.snapshot`).bind(JSON.stringify(snapshot), new Date().toISOString()).run();
  return new Response(null, { status: 204, headers: { 'Cache-Control': 'private, no-store' } });
}

function validChange(change) {
  if (!change || !id(change.id) || !id(change.event_id)) return false;
  if (change.kind === 'completion') return date(change.day) && typeof change.done === 'boolean';
  if (change.kind === 'delete') return revision(change.base);
  if (change.kind === 'create' ? change.event_id !== change.id : change.kind !== 'edit' || !revision(change.base)) return false;
  const { title, location, day, time: start, end_time: end } = change;
  return typeof title === 'string' && !!title.trim() && title.length <= 240 && !/[|\r\n]/.test(title)
    && (location === null || (typeof location === 'string' && location.length <= 240 && !/[|\r\n]/.test(location)))
    && date(day) && time(start) && time(end) && (end === null || (start !== null && start < end))
    && (change.remind_days === undefined || integer(change.remind_days, 0, 4294967295))
    && validRule(change.rule, day);
}

export async function calendarChanges(request, db, workspace, json, desktop) {
  if (request.method === 'GET' && desktop) {
    const { results } = await db.prepare("SELECT payload FROM calendar_changes WHERE status = 'pending' ORDER BY rowid LIMIT 20").all();
    return json({ workspace, changes: results.map(row => JSON.parse(row.payload)) });
  }
  if ((request.method !== 'POST') && !(request.method === 'PUT' && desktop)) {
    return json({ error: 'Method not allowed.' }, 405);
  }
  const rejection = rejectWrite(request, workspace, json);
  if (rejection) return rejection;
  const data = await readBody(request, 8192);
  if (request.method === 'PUT') {
    if (!data || !id(data.id) || !['applied', 'conflict'].includes(data.status)) {
      return json({ error: 'Invalid Calendar receipt.' }, 422);
    }
    await db.prepare("UPDATE calendar_changes SET status = ? WHERE id = ? AND status = 'pending'")
      .bind(data.status, data.id).run();
    return json({ status: data.status });
  }
  if (!validChange(data)) return json({ error: 'Invalid Calendar change.' }, 422);
  const payload = JSON.stringify(data);
  const lookup = () => db.prepare('SELECT payload, status FROM calendar_changes WHERE id = ?').bind(data.id).first();
  let existing = await lookup();
  if (!existing) {
    const published = await db.prepare('SELECT snapshot FROM calendar_preview WHERE singleton = 1').first();
    if (!published || !JSON.parse(published.snapshot).editable) {
      return json({ error: 'Calendar is read-only.' }, 409);
    }
    if (['create', 'delete'].includes(data.kind) || (data.kind === 'edit' && data.rule)) {
      if (!JSON.parse(published.snapshot).full_editor) return json({ error: 'Update desktop Atlas to sync this change.' }, 409);
    }
    await db.prepare('INSERT INTO calendar_changes (id, payload) VALUES (?, ?) ON CONFLICT(id) DO NOTHING')
      .bind(data.id, payload).run();
    existing = await lookup();
  }
  if (existing.payload !== payload) return json({ error: 'Calendar change ID was already used.' }, 409);
  return json({ status: existing.status });
}

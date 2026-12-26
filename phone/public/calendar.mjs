import { openNotes, read, storeSetting } from './storage.mjs';

const element = id => document.getElementById(id);
const agendaView = new URLSearchParams(location.search).get('view') === 'calendar';
const status = element('calendar-status');
const picker = element('calendar-date');
const calendarKey = 'calendar-preview';
const dateLabel = new Intl.DateTimeFormat(undefined, { dateStyle: 'full', timeZone: 'UTC' });
const clock = new Intl.DateTimeFormat(undefined, { timeStyle: 'short', timeZone: 'UTC' });
let db;
let saved;
let refreshing = false;

element(agendaView ? 'calendar-link' : 'today-link').setAttribute('aria-current', 'page');
element('calendar-title').textContent = agendaView ? 'Calendar' : 'Today';

function dayIn(timeZone) {
  const values = new Intl.DateTimeFormat('en', {
    timeZone, year: 'numeric', month: '2-digit', day: '2-digit',
  }).formatToParts(new Date());
  const parts = Object.fromEntries(values.map(({ type, value }) => [type, value]));
  return `${parts.year}-${parts.month}-${parts.day}`;
}

function addDays(day, count) {
  const date = new Date(day + 'T00:00:00Z');
  date.setUTCDate(date.getUTCDate() + count);
  return date.toISOString().slice(0, 10);
}

function timeLabel(event) {
  if (!event.time) return 'All day';
  const format = time => clock.format(new Date('2000-01-01T' + time + ':00Z'));
  return event.end_time ? `${format(event.time)} – ${format(event.end_time)}` : format(event.time);
}

function showDetails(event, day) {
  element('event-title').textContent = event.title;
  element('event-when').textContent = `${dateLabel.format(new Date(day))} · ${timeLabel(event)}`;
  element('event-location').textContent = event.location ?? '';
  element('event-repeat').textContent = event.repeat ?? '';
  element('event-completed').hidden = !event.completed.includes(day);
  element('event-details').showModal();
}

function group(container, title, rows, emptyMessage, showDates = false) {
  const heading = document.createElement('h2');
  heading.textContent = title;
  container.append(heading);
  if (!rows.length) {
    const empty = document.createElement('p');
    empty.className = 'calendar-empty';
    empty.textContent = emptyMessage;
    container.append(empty);
    return;
  }
  const list = document.createElement('ul');
  list.className = 'calendar-list';
  for (const { event, day } of rows) {
    const item = document.createElement('li');
    const button = document.createElement('button');
    button.type = 'button';
    const name = document.createElement('span');
    name.textContent = event.title;
    const meta = document.createElement('span');
    meta.className = 'calendar-event-meta';
    meta.textContent = [
      showDates ? dateLabel.format(new Date(day)) : null, timeLabel(event), event.location,
      event.completed.includes(day) ? 'Completed' : null,
    ].filter(Boolean).join(' · ');
    button.append(name, meta);
    button.addEventListener('click', () => showDetails(event, day));
    item.append(button);
    list.append(item);
  }
  container.append(list);
}

function render() {
  const container = element('calendar-agenda');
  const calendar = saved?.calendar;
  container.replaceChildren();
  element('calendar-date-field').hidden = !calendar || !agendaView;
  if (!calendar) return;
  const today = dayIn(calendar.timezone);
  picker.min = calendar.from;
  picker.max = calendar.through;
  if (!picker.value || picker.value < picker.min || picker.value > picker.max) {
    picker.value = [calendar.from, today, calendar.through].sort()[1];
  }
  const day = agendaView ? picker.value : today;
  if (day < calendar.from || day > calendar.through) {
    const notice = document.createElement('p');
    notice.textContent = 'This date is outside the downloaded calendar.';
    container.append(notice);
    return;
  }
  const sortRows = (a, b) => a.day.localeCompare(b.day) || (a.event.time ?? '').localeCompare(b.event.time ?? '')
    || a.event.title.localeCompare(b.event.title);
  if (!agendaView) {
    const current = calendar.series.filter(event => event.dates.includes(today)).map(event => ({ event, day: today }));
    const due = calendar.series.flatMap(event => {
      const max = addDays(today, Math.min(event.reminder_days, 152));
      const next = event.dates.find(day => day > today && day <= max && !event.completed.includes(day));
      return next ? [{ event, day: next }] : [];
    });
    group(container, dateLabel.format(new Date(today)), current.sort(sortRows), 'No events today.');
    group(container, 'Due soon', due.sort(sortRows), 'No upcoming reminders in the downloaded calendar.', true);
    return;
  }
  const through = [addDays(day, 6), calendar.through].sort()[0];
  const rows = calendar.series.flatMap(event => event.dates
    .filter(date => date >= day && date <= through).map(day => ({ event, day }))).sort(sortRows);
  if (!rows.length) {
    group(container, dateLabel.format(new Date(day)), [], 'No events in this date range.');
    return;
  }
  for (const date of new Set(rows.map(row => row.day))) {
    group(container, dateLabel.format(new Date(date)), rows.filter(row => row.day === date), '');
  }
}

function showStatus(message) {
  const time = saved?.synced_at ? new Date(saved.synced_at).toLocaleString() : null;
  status.textContent = [message, time ? `Desktop snapshot ${time}` : null].filter(Boolean).join(' · ');
}

async function refresh() {
  if (!db || refreshing) return;
  if (!navigator.onLine) {
    showStatus(saved?.calendar ? 'Offline' : 'Connect to download your calendar.');
    return;
  }
  refreshing = true;
  element('calendar-refresh').disabled = true;
  try {
    const response = await fetch('/api/calendar', { cache: 'no-store', redirect: 'manual', signal: AbortSignal.timeout(20000) });
    const signIn = response.type === 'opaqueredirect' || response.status === 401 || response.status === 403;
    element('calendar-sign-in').hidden = !signIn;
    if (signIn) {
      showStatus('Calendar sign-in required');
      return;
    }
    if (!response.ok) throw new Error('Calendar refresh failed');
    const incoming = await response.json();
    const workspace = await read(db, 'settings', 'workspace');
    if ((workspace && incoming.workspace !== workspace) || (saved && incoming.workspace !== saved.workspace)) {
      showStatus('Calendar workspace changed');
      return;
    }
    if (!saved || saved.synced_at !== incoming.synced_at) {
      await storeSetting(db, calendarKey, incoming);
      saved = incoming;
      render();
    }
    showStatus(incoming.calendar ? '' : 'Calendar has not been published from desktop yet.');
  } catch {
    showStatus('Could not refresh Calendar');
  } finally {
    refreshing = false;
    element('calendar-refresh').disabled = false;
  }
}

async function start() {
  db = await openNotes();
  saved = await read(db, 'settings', calendarKey);
  render();
  picker.addEventListener('change', render);
  element('calendar-refresh').addEventListener('click', refresh);
  window.addEventListener('online', refresh);
  window.addEventListener('offline', () => showStatus('Offline'));
  window.addEventListener('pageshow', event => { if (event.persisted) void refresh(); });
  document.addEventListener('visibilitychange', () => { if (!document.hidden) void refresh(); });
  if ('serviceWorker' in navigator) void navigator.serviceWorker.register('/sw.js').catch(() => {});
  await refresh();
}

start().catch(() => showStatus('Could not open the saved Calendar on this device.'));

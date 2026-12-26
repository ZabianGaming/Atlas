import { openNotes, read, storeSetting } from './storage.mjs';

const view = new URLSearchParams(location.search).get('view');
const dedicated = view === 'lists' || view === 'recurring';
const title = view === 'lists' ? 'Lists' : 'Recurring';
const key = 'desktop-dashboard';
const element = id => document.getElementById(id);
const section = element('phone-dashboard');
const content = element('dashboard-content');
const status = element('dashboard-status');
let db;
let refreshing = false;
let saved;

function node(tag, text, className) {
  const element = document.createElement(tag);
  if (text) element.textContent = text;
  if (className) element.className = className;
  return element;
}

function row(text, details, className) {
  const item = node('li', text, className);
  if (details) item.append(node('div', details, 'dashboard-meta'));
  return item;
}

function showLists(lists) {
  if (!lists.length) content.append(node('p', 'No lists on desktop.', 'calendar-empty'));
  for (const list of lists) {
    const group = node('details', '', 'dashboard-group');
    const open = list.items.filter(item => !item.done && !item.archived);
    group.open = true;
    group.append(node('summary', list.title + ' (' + open.length + ' open)'));
    const items = node('ul');
    for (const item of list.items) {
      const details = [
        item.due ? 'Due ' + item.due : '', item.done_on ? 'Completed ' + item.done_on : '',
        item.archived ? 'Archived' : '',
      ].filter(Boolean).join(' · ');
      items.append(row(item.text, details, item.done ? 'dashboard-complete' : 'dashboard-incomplete'));
    }
    if (!list.items.length) items.append(row('No items in this list.'));
    group.append(items);
    content.append(group);
  }
}

function recurringDetails(item) {
  return [
    item.category, item.status ? item.status[0].toUpperCase() + item.status.slice(1) : '',
    item.due ? 'Due ' + item.due : '',
  ].filter(Boolean).join(' · ');
}

function showRecurring(items) {
  if (!items.length) content.append(node('p', 'No recurring items on desktop.', 'calendar-empty'));
  for (const item of items) {
    const group = node('details', '', 'dashboard-group');
    group.append(node('summary', item.title), node('p', recurringDetails(item), 'dashboard-meta'));
    const details = [
      item.schedule, item.last_done ? 'Completed ' + item.last_done : '',
      item.snooze_until ? 'Snoozed until ' + item.snooze_until : '',
      item.amount == null ? '' : 'Amount ' + item.amount,
    ].filter(Boolean).join(' · ');
    if (details) group.append(node('p', details));
    if (item.body) group.append(node('p', item.body, 'dashboard-body'));
    if (item.link) {
      try {
        const url = new URL(item.link);
        if (['https:', 'http:'].includes(url.protocol)) {
          const link = node('a', 'Open link');
          link.href = url.href;
          link.target = '_blank';
          link.rel = 'noopener noreferrer';
          group.append(link);
        }
      } catch { /* Older desktop links may not be full URLs. */ }
    }
    content.append(group);
  }
}

function showToday(dashboard) {
  const reminders = dashboard.recurring.filter(item => ['today', 'soon', 'late', 'overdue'].includes(item.status));
  const tasks = dashboard.lists.flatMap(list => list.items.filter(item => !item.done && !item.archived)
    .map(item => row(item.text, [list.title, item.due ? 'Due ' + item.due : ''].filter(Boolean).join(' · '))));
  const sections = [
    ['Recurring reminders', reminders.map(item => row(item.title, recurringDetails(item)))],
    ['Quick Tasks by Area', tasks],
    ['Quick Notes', dashboard.quick_notes.map(note => row(note.text, note.date))],
  ];
  let any = false;
  for (const [heading, entries] of sections) {
    if (!entries.length) continue;
    any = true;
    const list = node('ul', '', 'dashboard-items');
    list.append(...entries);
    content.append(node('h2', heading), list);
  }
  section.hidden = !any;
}

function render() {
  const dashboard = saved?.dashboard;
  section.hidden = !dedicated;
  content.replaceChildren();
  if (!dashboard) return;
  if (view === 'lists') showLists(dashboard.lists);
  else if (view === 'recurring') showRecurring(dashboard.recurring);
  else showToday(dashboard);
}

async function refresh() {
  if (refreshing || !navigator.onLine) return;
  refreshing = true;
  try {
    const response = await fetch('/api/dashboard', { cache: 'no-store', redirect: 'manual', signal: AbortSignal.timeout(20000) });
    if (response.type === 'opaqueredirect' || [401, 403].includes(response.status)) {
      if (dedicated) {
        const link = node('a', 'Sign in to refresh');
        link.href = '/sign-in?return=' + view;
        status.replaceChildren(link);
      }
      return;
    }
    if (!response.ok) throw new Error('Dashboard refresh failed.');
    const incoming = await response.json();
    const workspace = await read(db, 'settings', 'workspace');
    if ((workspace && workspace !== incoming.workspace) || (saved && saved.workspace !== incoming.workspace)) {
      status.textContent = 'Desktop workspace changed.';
      return;
    }
    if (!saved || saved.synced_at !== incoming.synced_at) {
      await storeSetting(db, key, incoming);
      saved = incoming;
      render();
    }
    status.textContent = incoming.dashboard ? '' : 'Waiting for desktop Atlas to publish.';
  } catch {
    if (dedicated) status.textContent = 'Could not refresh the desktop dashboard.';
  } finally {
    refreshing = false;
  }
}

async function start() {
  if (dedicated) {
    element('dashboard-title').textContent = title;
    element(view + '-link').setAttribute('aria-current', 'page');
    status.textContent = 'Opening desktop data…';
  } else {
    element('dashboard-title').hidden = true;
    section.removeAttribute('aria-labelledby');
  }
  if (dedicated) section.hidden = false;
  db = await openNotes();
  saved = await read(db, 'settings', key);
  render();
  if (dedicated && !navigator.onLine) {
    status.textContent = saved?.dashboard ? 'Last copy from desktop' : 'Connect to download the desktop dashboard.';
  }
  window.addEventListener('online', refresh);
  document.addEventListener('visibilitychange', () => { if (!document.hidden) void refresh(); });
  if (dedicated && 'serviceWorker' in navigator) void navigator.serviceWorker.register('/sw.js').catch(() => {});
  setInterval(() => { if (!document.hidden) void refresh(); }, 30000);
  await refresh();
}

if (view !== 'calendar') start().catch(() => {
  if (dedicated) status.textContent = 'Could not open the saved dashboard.';
});

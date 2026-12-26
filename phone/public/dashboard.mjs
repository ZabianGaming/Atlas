import { openNotes, read, storeSetting } from './storage.mjs';
import {
  addDays, dayIn, emptyCard, icon, iconFor, iconTile, link, node, relativeDay, sectionHeading, shortDay,
} from './ui.mjs';
import { showSynced, view } from './views.mjs';

const dedicated = view === 'lists' || view === 'recurring';
const key = 'desktop-dashboard';
const element = id => document.getElementById(id);
const content = element('dashboard-content');
const status = element('dashboard-status');
const tints = ['violet', 'blue', 'green', 'amber', 'red', 'teal'];
const money = new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD' });
const attention = ['today', 'soon', 'late', 'overdue'];
let db;
let refreshing = false;
let saved;
let category = 'All';

const listUrl = list => '/?view=lists&list=' + encodeURIComponent(list.id);
const isOpen = item => !item.done && !item.archived;
const byDue = (a, b) => (a.due ?? '9999').localeCompare(b.due ?? '9999');

function pill(text, tone) {
  const badge = node('span', 'pill', text);
  if (tone) badge.dataset.tone = tone;
  return badge;
}

function rows(items) {
  const list = node('ul', 'card rows');
  list.append(...items);
  return list;
}

function openTasks(lists) {
  return lists.flatMap(list => list.items.filter(isOpen).map(item => ({ list, item })))
    .sort((a, b) => byDue(a.item, b.item));
}

function taskRow({ list, item }) {
  const row = node('li');
  const anchor = link(listUrl(list), 'row task-row');
  const copy = node('span', 'row-copy');
  copy.append(node('span', 'row-title', item.text));
  if (item.due) copy.append(node('span', 'row-meta', `Due ${shortDay(item.due)} · ${relativeDay(item.due, dayIn())}`));
  anchor.append(copy, pill(list.title));
  row.append(anchor);
  return row;
}

function progress(list) {
  const current = list.items.filter(item => !item.archived);
  const done = current.filter(item => item.done).length;
  const bar = node('span', 'progress');
  const fill = node('span');
  fill.style.width = (current.length ? done * 100 / current.length : 0) + '%';
  bar.setAttribute('aria-hidden', 'true');
  bar.append(fill);
  return { bar, done, total: current.length };
}

const listTint = (list, index) => tints.includes(list.color) ? list.color : tints[index % 4];

function showLists(lists) {
  if (!lists.length) {
    content.append(emptyCard('No lists on desktop', 'list-bullets'));
    return;
  }
  const grid = node('div', 'list-grid');
  lists.forEach((list, index) => {
    const tint = listTint(list, index);
    const tile = link(listUrl(list), 'card list-tile');
    tile.dataset.tint = tint;
    const { bar, done, total } = progress(list);
    const open = total - done;
    const top = node('span', 'list-tile-top');
    top.append(iconTile(iconFor(list.title, 'list-checks').icon, tint), icon('chevron-right', 'chevron'));
    const count = `${open} ${open === 1 ? 'task' : 'tasks'}` + (done ? ` · ${done} done` : '');
    tile.append(top, node('strong', '', list.title), node('span', 'row-meta', count), bar);
    grid.append(tile);
  });
  content.append(grid);
  const tasks = openTasks(lists);
  if (tasks.length) {
    content.append(sectionHeading('Open Tasks', 'list-bullets', node('span', 'section-note', `${tasks.length} total`)),
      rows(tasks.slice(0, 8).map(taskRow)));
  }
}

function itemRow(item) {
  const open = isOpen(item);
  const row = node('li', open ? 'row item-row' : 'row item-row done');
  const copy = node('span', 'row-copy');
  copy.append(node('span', 'row-title', item.text));
  if (!open && item.done_on) copy.append(node('span', 'row-meta', 'Completed ' + shortDay(item.done_on)));
  row.append(icon(open ? 'circle' : 'circle-check-big', 'item-mark'), copy);
  if (open && item.due) {
    const today = dayIn();
    copy.append(node('span', 'row-meta', 'Due ' + shortDay(item.due)));
    row.append(pill(relativeDay(item.due, today), item.due < today ? 'red' : item.due === today ? 'amber' : ''));
  }
  return row;
}

function showList(lists, id) {
  const back = link('/?view=lists', 'back-link', 'Lists');
  back.prepend(icon('chevron-left'));
  content.append(back);
  const index = lists.findIndex(list => list.id === id);
  if (index < 0) {
    content.append(emptyCard('This list is no longer on desktop', 'list-bullets'));
    return;
  }
  const list = lists[index];
  element('page-title').textContent = list.title;
  const { bar, done, total } = progress(list);
  if (total) {
    const summary = node('div', 'list-progress');
    summary.dataset.tint = listTint(list, index);
    summary.append(node('span', 'row-meta', `${done} of ${total} done`), bar);
    content.append(summary);
  }
  const open = list.items.filter(isOpen).sort(byDue);
  content.append(open.length ? rows(open.map(itemRow)) : emptyCard('Nothing left to do', 'circle-check-big'));
  const completed = list.items.filter(item => !isOpen(item));
  if (completed.length) {
    const group = node('details', 'completed');
    group.dataset.key = 'completed';
    group.append(node('summary', '', `Completed (${completed.length})`), rows(completed.map(itemRow)));
    content.append(group);
  }
}

function scheduleLabel(schedule) {
  const monthly = schedule.match(/^monthly (\d+)$/);
  if (monthly) {
    const day = Number(monthly[1]);
    const suffix = day >= 11 && day <= 13 ? 'th' : ({ 1: 'st', 2: 'nd', 3: 'rd' }[day % 10] ?? 'th');
    return `Monthly · Due ${day}${suffix}`;
  }
  const text = schedule.replace(/ from \d{4}-\d{2}-\d{2}$/, '');
  return text.charAt(0).toUpperCase() + text.slice(1);
}

function recurringBadge(item) {
  if (item.status === 'done') {
    const badge = pill(item.last_done ? `Done (${shortDay(item.last_done)})` : 'Done', 'green');
    badge.prepend(icon('check'));
    return badge;
  }
  if (item.status === 'snoozed') return pill('Snoozed until ' + shortDay(item.snooze_until));
  if (!item.due) return '';
  const today = dayIn();
  return pill(relativeDay(item.due, today),
    item.due < today ? 'red' : item.due === today || attention.includes(item.status) ? 'amber' : '');
}

function recurringIcon(item) {
  const { icon: name, tint } = iconFor(item.title, 'refresh-cw', 'violet');
  return iconTile(name, tint);
}

function webLink(value) {
  try {
    const url = new URL(value);
    if (!['https:', 'http:'].includes(url.protocol)) return '';
    const anchor = link(url.href, '', 'Open link');
    anchor.target = '_blank';
    anchor.rel = 'noopener noreferrer';
    return anchor;
  } catch {
    return ''; // Older desktop links may not be full URLs.
  }
}

function recurringCard(item) {
  const card = node('details', 'card recurring-card');
  card.dataset.key = item.id;
  const summary = node('summary');
  const copy = node('span', 'row-copy');
  copy.append(node('span', 'row-title', item.title), node('span', 'row-meta', scheduleLabel(item.schedule)));
  if (item.amount != null) copy.append(node('span', 'amount', money.format(item.amount)));
  copy.append(recurringBadge(item));
  summary.append(recurringIcon(item), copy, icon('chevron-right', 'chevron'));
  const details = node('div', 'recurring-details');
  details.append(node('p', 'row-meta', [
    item.category, item.due ? 'Next due ' + shortDay(item.due) : '',
    item.last_done ? 'Last done ' + shortDay(item.last_done) : '',
  ].filter(Boolean).join(' · ')));
  if (item.body?.trim()) details.append(node('p', 'recurring-body', item.body.trim()));
  if (item.link) details.append(webLink(item.link));
  card.append(summary, details);
  return card;
}

function categoryChips(categories) {
  const chips = node('div', 'chips');
  chips.setAttribute('role', 'group');
  chips.setAttribute('aria-label', 'Filter by category');
  for (const name of categories) {
    const chip = node('button', 'chip', name);
    chip.type = 'button';
    chip.setAttribute('aria-pressed', String(name === category));
    chip.addEventListener('click', () => {
      category = name;
      render();
      content.querySelector('.chip[aria-pressed="true"]').focus({ preventScroll: true });
    });
    chips.append(chip);
  }
  return chips;
}

function showRecurring(items) {
  if (!items.length) {
    content.append(emptyCard('No recurring items on desktop', 'refresh-cw'));
    return;
  }
  const categories = ['All', ...new Set(items.map(item => item.category).filter(Boolean))];
  if (!categories.includes(category)) category = 'All';
  if (categories.length > 2) content.append(categoryChips(categories));
  const shown = items.filter(item => category === 'All' || item.category === category).sort(byDue);
  const stack = group => {
    const cards = node('div', 'stack');
    cards.append(...group.map(recurringCard));
    return cards;
  };
  const checks = shown.filter(item => item.kind === 'verify');
  content.append(stack(shown.filter(item => item.kind !== 'verify')));
  if (checks.length) content.append(sectionHeading('Verification Tasks', 'shield-check'), stack(checks));
}

function dueRow(item) {
  const row = node('li');
  const anchor = link('/?view=recurring', 'row');
  const copy = node('span', 'row-copy');
  copy.append(node('span', 'row-title', item.title), node('span', 'row-meta',
    ['Due ' + shortDay(item.due), item.amount == null ? '' : money.format(item.amount)].filter(Boolean).join(' · ')));
  anchor.append(recurringIcon(item), copy, recurringBadge(item));
  row.append(anchor);
  return row;
}

function noteRow(note) {
  const row = node('li', 'row');
  const copy = node('span', 'row-copy');
  copy.append(node('span', 'row-title', note.text), node('span', 'row-meta', shortDay(note.date)));
  row.append(copy);
  return row;
}

function showToday({ lists, recurring, quick_notes: quickNotes }) {
  const tasks = openTasks(lists);
  element('stat-tasks').textContent = tasks.length;
  element('stat-recurring').textContent = recurring.length;
  element('today-tasks').replaceChildren(
    sectionHeading('Focus Tasks', 'target', link('/?view=lists', 'section-link', 'View all')),
    tasks.length ? rows(tasks.slice(0, 4).map(taskRow)) : emptyCard('No open tasks', 'circle-check-big'));

  // Show everything that needs attention, and fill up to three rows from the next 30 days.
  const horizon = addDays(dayIn(), 30);
  const due = recurring.filter(item => item.due && !['done', 'snoozed'].includes(item.status)).sort(byDue)
    .filter((item, index) => (index < 3 && item.due <= horizon) || attention.includes(item.status) || item.due <= dayIn());
  element('today-due').replaceChildren(...(due.length ? [
    sectionHeading('Due Soon', 'alarm-clock', link('/?view=recurring', 'section-link', 'View all')), rows(due.map(dueRow)),
  ] : []));
  element('today-notes').replaceChildren(...(quickNotes.length ? [
    sectionHeading('Quick Notes', 'square-pen'), rows(quickNotes.map(noteRow)),
  ] : []));
}

function render() {
  const dashboard = saved?.dashboard;
  if (dedicated) showSynced(saved?.synced_at);
  if (!dashboard) return;
  if (view === 'today') {
    showToday(dashboard);
    return;
  }
  const opened = new Set([...content.querySelectorAll('details[open]')].map(group => group.dataset.key));
  content.replaceChildren();
  const list = new URLSearchParams(location.search).get('list');
  if (view === 'recurring') showRecurring(dashboard.recurring);
  else if (list !== null) showList(dashboard.lists, list);
  else showLists(dashboard.lists);
  for (const group of content.querySelectorAll('details')) group.open = opened.has(group.dataset.key);
}

async function refresh() {
  if (refreshing) return;
  if (!navigator.onLine) {
    if (dedicated) status.textContent = saved?.dashboard ? 'Offline' : 'Connect to download your desktop data.';
    return;
  }
  refreshing = true;
  if (dedicated) element('refresh').disabled = true;
  try {
    const response = await fetch('/api/dashboard', { cache: 'no-store', redirect: 'manual', signal: AbortSignal.timeout(20000) });
    const signIn = response.type === 'opaqueredirect' || [401, 403].includes(response.status);
    // Calendar owns the sign-in link on Today.
    if (dedicated) element('calendar-sign-in').hidden = !signIn;
    if (signIn) {
      if (dedicated) status.textContent = 'Sign-in required to refresh';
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
    if (dedicated) element('refresh').disabled = false;
  }
}

async function start() {
  db = await openNotes();
  saved = await read(db, 'settings', key);
  render();
  if (view === 'today') element('stat-notes').textContent = (await read(db, 'notes')).length;
  element('refresh').addEventListener('click', refresh);
  window.addEventListener('online', refresh);
  window.addEventListener('offline', refresh);
  document.addEventListener('visibilitychange', () => { if (!document.hidden) void refresh(); });
  if (dedicated && 'serviceWorker' in navigator) void navigator.serviceWorker.register('/sw.js').catch(() => {});
  setInterval(() => { if (!document.hidden) void refresh(); }, 30000);
  await refresh();
}

if (view !== 'calendar') start().catch(() => {
  status.textContent = 'Could not open the saved dashboard.';
});

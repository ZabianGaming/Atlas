import { openNotes, read, removeSetting, storeSetting } from './storage.mjs';
import { loadRecurrence, readRecurrence, startRecurrenceForm } from './calendar-recurrence.mjs';
import { addDays, dateTile, dayIn, emptyCard, link, longDay, node, relativeDay, sectionHeading } from './ui.mjs';
import { showSynced, view } from './views.mjs';

const element = id => document.getElementById(id);
const agendaView = view === 'calendar';
const dashboardView = ['lists', 'recurring'].includes(view);
const status = element('calendar-status');
const monthGrid = element('calendar-days');
const monthLabel = new Intl.DateTimeFormat(undefined, { month: 'long', year: 'numeric', timeZone: 'UTC' });
const calendarKey = 'calendar-preview';
const dateLabel = new Intl.DateTimeFormat(undefined, { dateStyle: 'full', timeZone: 'UTC' });
const clock = new Intl.DateTimeFormat(undefined, { timeStyle: 'short', timeZone: 'UTC' });
let db;
let saved;
let refreshing = false;
let outbox = [];
let activeEvent;
let selectedDay;
let saving = false;
let recurring = [];
const details = element('event-details');
const editDialog = element('calendar-edit-dialog');
const deleteDialog = element('calendar-delete-dialog');
const changeKey = id => 'calendar-change-' + id;


function timeLabel(event) {
  if (!event.time) return 'All day';
  const format = time => clock.format(new Date('2000-01-01T' + time + ':00Z'));
  return event.end_time ? `${format(event.time)} – ${format(event.end_time)}` : format(event.time);
}

function showDetails(event, day) {
  activeEvent = { event, day };
  element('event-title').textContent = event.title;
  element('event-when').textContent = `${dateLabel.format(new Date(day))} · ${timeLabel(event)}`;
  element('event-location').textContent = event.location ?? '';
  element('event-repeat').textContent = event.repeat ?? '';
  element('event-completed').hidden = !event.completed.includes(day);
  renderEventActions();
  details.showModal();
}

function renderEventActions() {
  if (!activeEvent) return;
  const { event, day } = activeEvent;
  const busy = outbox.some(row => row.change.event_id === event.id && row.status !== 'conflict');
  const canEdit = saved?.calendar?.editable && event.revision;
  const edit = element('event-edit');
  edit.hidden = !canEdit || (Boolean(event.repeat) && !saved.calendar.full_editor);
  edit.disabled = busy || saving;
  const remove = element('event-delete');
  remove.hidden = !saved?.calendar?.full_editor || !event.delete_revision;
  remove.disabled = busy || saving;
  remove.textContent = event.repeat ? 'Delete series' : 'Delete event';
  const toggle = element('event-toggle');
  toggle.hidden = !canEdit;
  toggle.disabled = busy || saving;
  toggle.textContent = event.completed.includes(day) ? 'Reopen' : 'Mark complete';
  element('event-change-status').textContent = busy ? 'Change waiting for desktop Atlas.' : '';
}

async function readOutbox() {
  return (await read(db, 'settings')).filter(row => row?.type === 'calendar-change' && row.workspace === saved?.workspace);
}

function renderOutbox() {
  const list = element('calendar-pending');
  list.replaceChildren();
  element('calendar-outbox').hidden = !outbox.length;
  for (const row of outbox) {
    const item = document.createElement('li');
    const text = document.createElement('span');
    const { change } = row;
    const action = change.kind === 'create' ? `New event: ${change.title}` : change.kind === 'edit' ? change.title
      : `${change.kind === 'delete' ? 'Delete' : change.done ? 'Complete' : 'Reopen'} ${row.title}`;
    text.textContent = [action, change.day, row.status === 'conflict' ? 'Conflict with desktop' : 'Waiting for desktop'].filter(Boolean).join(' · ');
    item.append(text);
    if (row.status === 'conflict') {
      const dismiss = document.createElement('button');
      dismiss.type = 'button';
      dismiss.className = 'plain';
      dismiss.textContent = 'Discard';
      dismiss.setAttribute('aria-label', `Discard ${action}`);
      dismiss.addEventListener('click', async () => {
        if (!window.confirm('Discard this saved Calendar change?')) return;
        try {
          await removeSetting(db, changeKey(change.id));
          outbox = await readOutbox();
          renderOutbox();
        } catch {
          showStatus('Could not discard the saved change');
        }
      });
      item.append(dismiss);
    }
    list.append(item);
  }
  renderEventActions();
}

async function enqueue(change) {
  if (saving || !saved?.calendar?.editable) return false;
  const event = activeEvent?.event;
  if (event && outbox.some(row => row.change.event_id === event.id && row.status !== 'conflict')) return false;
  saving = true;
  renderEventActions();
  try {
    const id = crypto.randomUUID().replaceAll('-', '');
    const row = { type: 'calendar-change', workspace: saved.workspace, title: event?.title ?? change.title,
      status: 'pending', change: { id, event_id: event?.id ?? id, ...change } };
    await storeSetting(db, changeKey(id), row);
    outbox = [...outbox, row];
    return true;
  } finally {
    saving = false;
    renderOutbox();
  }
}

function openEventEditor(creating = false) {
  if (creating) activeEvent = null;
  const event = activeEvent?.event;
  const day = event?.start_date ?? activeEvent?.day ?? (agendaView ? selectedDay : dayIn(saved.calendar.timezone));
  element('calendar-edit-title').textContent = creating ? 'New event' : event.repeat ? 'Edit series' : 'Edit event';
  element('edit-event-title').value = event?.title ?? '';
  element('edit-event-date').value = day;
  element('edit-event-start').value = event?.time ?? '';
  element('edit-event-end').value = event?.end_time ?? '';
  element('edit-event-location').value = event?.location ?? '';
  element('edit-event-remind').value = event?.remind_days ?? 1;
  element('event-repeat-toggle').disabled = !saved.calendar.full_editor;
  loadRecurrence(event?.rule, day);
  element('calendar-edit-error').textContent = '';
  if (details.open) details.close();
  editDialog.showModal();
}

async function saveEvent(event) {
  event.preventDefault();
  const title = element('edit-event-title').value.trim();
  const location = element('edit-event-location').value.trim() || null;
  const start = element('edit-event-start').value || null;
  const end = element('edit-event-end').value || null;
  const error = element('calendar-edit-error');
  if (!title || /\|/.test(title) || (location && /\|/.test(location))) {
    error.textContent = 'Enter a title and leave vertical bars out of the title and location.';
    return;
  }
  if (end && (!start || end <= start)) {
    error.textContent = 'End time must be after the start time on the same day.';
    return;
  }
  const day = element('edit-event-date').value;
  let rule;
  try {
    rule = readRecurrence(day);
  } catch (problem) {
    error.textContent = problem.message;
    return;
  }
  const change = activeEvent ? { kind: 'edit', base: activeEvent.event.revision } : { kind: 'create' };
  try {
    if (await enqueue({ ...change, day, title, location, time: start, end_time: end,
      rule, ...(saved.calendar.full_editor ? { remind_days: element('edit-event-remind').valueAsNumber } : {}) })) {
      editDialog.close();
      void refresh();
    }
  } catch {
    error.textContent = 'Could not save this change on your device.';
  }
}

function openDeleteDialog() {
  const { event } = activeEvent;
  element('calendar-delete-title').textContent = event.repeat ? 'Delete series?' : 'Delete event?';
  element('calendar-delete-message').textContent = event.repeat
    ? `Delete all occurrences of “${event.title}”?` : `Delete “${event.title}”?`;
  element('calendar-delete-error').textContent = '';
  details.close();
  deleteDialog.showModal();
}

async function deleteEvent() {
  try {
    if (await enqueue({ kind: 'delete', base: activeEvent.event.delete_revision })) {
      deleteDialog.close();
      void refresh();
    }
  } catch {
    element('calendar-delete-error').textContent = 'Could not save this change on your device.';
  }
}

async function toggleEvent() {
  const { event, day } = activeEvent;
  try {
    if (await enqueue({ kind: 'completion', day, done: !event.completed.includes(day) })) {
      details.close();
      void refresh();
    }
  } catch {
    element('event-change-status').textContent = 'Could not save this change on your device.';
  }
}

async function sendChanges(workspace) {
  const applied = [];
  for (const row of await readOutbox()) {
    if (row.status === 'conflict') continue;
    const response = await fetch('/api/calendar/changes', {
      method: 'POST', cache: 'no-store', redirect: 'manual', signal: AbortSignal.timeout(20000),
      headers: { 'Content-Type': 'application/json', 'X-Atlas-Workspace': workspace },
      body: JSON.stringify(row.change),
    });
    if (response.type === 'opaqueredirect' || [401, 403].includes(response.status)) {
      element('calendar-sign-in').hidden = false;
      throw new Error('Calendar sign-in required');
    }
    if (!response.ok) throw new Error('Calendar changes could not be sent');
    const receipt = await response.json();
    if (receipt.status === 'applied') applied.push(row.change.id);
    if (receipt.status === 'conflict') await storeSetting(db, changeKey(row.change.id), { ...row, status: 'conflict' });
  }
  return applied;
}

function exportChanges() {
  const download = document.createElement('a');
  const url = URL.createObjectURL(new Blob([JSON.stringify(outbox, null, 2)], { type: 'application/json' }));
  download.href = url;
  download.download = 'atlas-calendar-changes.json';
  download.click();
  setTimeout(() => URL.revokeObjectURL(url), 30000);
}

const sortRows = (a, b) => a.day.localeCompare(b.day) || (a.event?.time ?? '').localeCompare(b.event?.time ?? '')
  || (a.event ?? a.item).title.localeCompare((b.event ?? b.item).title);

function eventRow({ event, day }, dated, today) {
  const row = document.createElement('li');
  const button = node('button', 'row');
  button.type = 'button';
  const copy = node('span', 'row-copy');
  const details = [timeLabel(event), event.location, event.completed.includes(day) ? 'Completed' : null];
  if (dated) {
    button.append(dateTile(day));
    details.push(relativeDay(day, today));
  } else {
    button.classList.add('event-row');
  }
  copy.append(node('span', 'row-title', event.title), node('span', 'row-meta', details.filter(Boolean).join(' · ')));
  button.append(copy);
  button.addEventListener('click', () => showDetails(event, day));
  row.append(button);
  return row;
}

function recurringRow({ item, day }, today) {
  const row = document.createElement('li');
  const anchor = link('/?view=recurring', 'row');
  const copy = node('span', 'row-copy');
  copy.append(node('span', 'row-title', item.title), node('span', 'row-meta', 'Recurring · ' + relativeDay(day, today)));
  anchor.append(dateTile(day), copy);
  row.append(anchor);
  return row;
}

function eventCard(rows) {
  const list = node('ul', 'card rows');
  list.append(...rows);
  return list;
}

// The next open occurrence of each series, up to its reminder window or the given number of days.
function upcomingEvents(calendar, today, days, reminders) {
  return calendar.series.flatMap(event => {
    const last = addDays(today, reminders ? Math.max(days, Math.min(event.reminder_days, 152)) : days);
    const day = event.dates.find(date => date > today && date <= last && !event.completed.includes(date));
    return day ? [{ event, day }] : [];
  });
}

function monthStart(day, offset = 0) {
  const start = new Date(day.slice(0, 7) + '-01T00:00:00Z');
  start.setUTCMonth(start.getUTCMonth() + offset);
  return start.toISOString().slice(0, 10);
}

function selectCalendarDay(day, focus = false) {
  const { from, through } = saved.calendar;
  if (day < from || day > through) return;
  selectedDay = day;
  render();
  element('content-scroll').scrollTop = 0;
  if (focus) monthGrid.querySelector('[aria-pressed="true"]')?.focus({ preventScroll: true });
}

function adjacentMonthDay(offset) {
  if (element(offset < 0 ? 'calendar-prev' : 'calendar-next').disabled) return null;
  const first = monthStart(selectedDay, offset);
  const last = addDays(monthStart(first, 1), -1);
  const sameDay = addDays(first, Number(selectedDay.slice(8)) - 1);
  const { from, through } = saved.calendar;
  return [from, [sameDay, last, through].sort()[0]].sort()[1];
}

function moveMonth(offset) {
  const day = adjacentMonthDay(offset);
  if (day) selectCalendarDay(day);
}

function bindMonthSwipes() {
  const viewport = element('calendar-month-viewport');
  const preview = element('calendar-month-preview');
  const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
  const translate = pixels => 'translateY(' + pixels + 'px)';
  let gesture;
  let settling = false;
  let suppressTap = false;

  function draw(travel) {
    const offset = travel < 0 ? 1 : -1;
    if (gesture.offset !== offset) {
      gesture.offset = offset;
      gesture.destination = adjacentMonthDay(offset);
      if (!reducedMotion.matches && gesture.destination) {
        const calendar = saved.calendar;
        preview.replaceChildren(monthCells(calendar, dayIn(calendar.timezone), gesture.destination));
      }
      preview.hidden = !gesture.destination || reducedMotion.matches;
      gesture.slide = offset < 0 && !preview.hidden ? preview.offsetHeight : gesture.height;
    }
    if (reducedMotion.matches) return;
    const distance = gesture.destination ? travel : travel * .2;
    gesture.position = Math.max(-gesture.slide, Math.min(gesture.slide, distance));
    monthGrid.style.transform = translate(gesture.position);
    preview.style.transform = translate(gesture.position + offset * gesture.slide);
  }

  async function finish(commit) {
    const { destination, slide, offset, position } = gesture;
    gesture = undefined;
    settling = true;
    const move = commit && destination;
    const animations = [];
    if (!reducedMotion.matches && position !== 0) {
      const end = move ? -offset * slide : 0;
      const timing = { duration: 200, easing: 'cubic-bezier(.2,.7,.3,1)', fill: 'forwards' };
      animations.push(monthGrid.animate([{ transform: translate(position) }, { transform: translate(end) }], timing));
      if (!preview.hidden) {
        animations.push(preview.animate([
          { transform: translate(position + offset * slide) },
          { transform: translate(end + offset * slide) },
        ], timing));
      }
      await Promise.allSettled(animations.map(animation => animation.finished));
    }
    monthGrid.style.removeProperty('transform');
    preview.style.removeProperty('transform');
    preview.hidden = true;
    preview.replaceChildren();
    for (const animation of animations) animation.cancel();
    if (move) selectCalendarDay(destination);
    settling = false;
  }

  viewport.addEventListener('pointerdown', event => {
    if (settling) return;
    suppressTap = false;
    if (event.pointerType !== 'touch' || !event.isPrimary) return;
    gesture = {
      x: event.clientX, y: event.clientY, id: event.pointerId,
      height: monthGrid.offsetHeight, position: 0, dragging: false,
    };
  });
  viewport.addEventListener('pointermove', event => {
    if (gesture?.id !== event.pointerId) return;
    const vertical = event.clientY - gesture.y;
    const horizontal = event.clientX - gesture.x;
    if (!gesture.dragging) {
      if (Math.abs(vertical) < 8 || Math.abs(vertical) < Math.abs(horizontal) * 1.5) return;
      gesture.dragging = true;
      suppressTap = true;
      viewport.setPointerCapture(event.pointerId);
    }
    draw(vertical);
  });
  viewport.addEventListener('pointercancel', event => {
    if (gesture?.id === event.pointerId) void finish(false);
  });
  viewport.addEventListener('pointerup', event => {
    if (gesture?.id !== event.pointerId) return;
    const vertical = event.clientY - gesture.y;
    const horizontal = event.clientX - gesture.x;
    const commit = Math.abs(vertical) >= 45 && Math.abs(vertical) >= Math.abs(horizontal) * 1.5;
    if (commit) {
      suppressTap = true;
      draw(vertical);
    }
    void finish(commit);
  });
  viewport.addEventListener('click', event => {
    if ((suppressTap || settling) && event.detail !== 0) event.stopPropagation();
  }, { capture: true });
}

function monthCells(calendar, today, selection) {
  const first = monthStart(selection);
  const next = monthStart(first, 1);
  const last = addDays(next, -1);
  const firstWeekday = new Date(first).getUTCDay();
  const daysInMonth = Number(last.slice(8));
  const cellCount = Math.ceil((firstWeekday + daysInMonth) / 7) * 7;
  const counts = new Map();
  for (const event of calendar.series) {
    for (const day of event.dates) {
      if (day >= first && day <= last) counts.set(day, (counts.get(day) ?? 0) + 1);
    }
  }

  const cells = document.createDocumentFragment();
  for (let index = 0; index < cellCount; index++) {
    const number = index - firstWeekday + 1;
    if (number < 1 || number > daysInMonth) {
      const spacer = document.createElement('span');
      spacer.setAttribute('aria-hidden', 'true');
      cells.append(spacer);
      continue;
    }
    const day = addDays(first, number - 1);
    const count = counts.get(day) ?? 0;
    const button = document.createElement('button');
    const label = document.createElement('span');
    const marker = document.createElement('span');
    button.type = 'button';
    button.className = 'calendar-day';
    button.disabled = day < calendar.from || day > calendar.through;
    button.tabIndex = day === selection ? 0 : -1;
    button.setAttribute('aria-pressed', String(day === selection));
    button.setAttribute('aria-controls', 'calendar-agenda');
    const description = dateLabel.format(new Date(day));
    const events = count ? ', ' + count + (count === 1 ? ' event' : ' events') : '';
    button.setAttribute('aria-label', description + events);
    if (day === today) button.setAttribute('aria-current', 'date');
    label.className = 'calendar-day-number';
    label.textContent = number;
    marker.className = 'calendar-day-marker';
    marker.setAttribute('aria-hidden', 'true');
    marker.toggleAttribute('data-events', count > 0);
    marker.toggleAttribute('data-multiple', count > 1);
    button.append(label, marker);
    button.addEventListener('click', event => selectCalendarDay(day, event.detail === 0));
    button.addEventListener('keydown', event => {
      const offset = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 }[event.key];
      if (offset === undefined) return;
      event.preventDefault();
      selectCalendarDay(addDays(day, offset), true);
    });
    cells.append(button);
  }
  return cells;
}

function renderMonth(calendar, today) {
  const first = monthStart(selectedDay);
  const next = monthStart(first, 1);
  element('calendar-month-title').textContent = monthLabel.format(new Date(first));
  element('calendar-prev').disabled = first <= calendar.from;
  element('calendar-next').disabled = next > calendar.through;
  element('calendar-today').hidden = today === selectedDay || today < calendar.from || today > calendar.through;
  const hadFocus = monthGrid.contains(document.activeElement) && document.activeElement.matches(':focus-visible');
  monthGrid.replaceChildren(monthCells(calendar, today, selectedDay));
  if (hadFocus) monthGrid.querySelector('[aria-pressed="true"]')?.focus({ preventScroll: true });
}

function renderToday(calendar) {
  const today = dayIn(calendar.timezone);
  const available = today >= calendar.from && today <= calendar.through;
  const current = calendar.series.filter(event => event.dates.includes(today))
    .map(event => ({ event, day: today })).sort(sortRows);
  element('page-date').textContent = longDay(today);
  element('stat-events').textContent = available ? current.length : '–';
  const events = element('today-events');
  events.replaceChildren();
  if (!available) events.append(emptyCard('Today is outside the downloaded calendar.', 'calendar-days'));
  else if (current.length) {
    events.append(sectionHeading("Today's Events", 'calendar-days'), eventCard(current.map(row => eventRow(row, false, today))));
  }
  const upcoming = upcomingEvents(calendar, today, 7, true).sort(sortRows);
  const more = link('/?view=calendar', 'section-link', 'Calendar');
  element('today-upcoming').replaceChildren(sectionHeading('Upcoming', 'calendar-days', more),
    upcoming.length ? eventCard(upcoming.map(row => eventRow(row, true, today)))
      : emptyCard('No events in the next 7 days', 'calendar-days'));
}

function render() {
  const container = element('calendar-agenda');
  const calendar = saved?.calendar;
  element('calendar-new').hidden = !calendar?.full_editor;
  element('calendar-month').hidden = !calendar || !agendaView;
  container.replaceChildren();
  if (!calendar) return;
  if (!agendaView) {
    renderToday(calendar);
    return;
  }
  const today = dayIn(calendar.timezone);
  if (!selectedDay || selectedDay < calendar.from || selectedDay > calendar.through) {
    selectedDay = [calendar.from, today, calendar.through].sort()[1];
  }
  renderMonth(calendar, today);
  const rows = calendar.series.filter(event => event.dates.includes(selectedDay))
    .map(event => ({ event, day: selectedDay })).sort(sortRows);
  container.append(sectionHeading(longDay(selectedDay)), rows.length
    ? eventCard(rows.map(row => eventRow(row, false, today)))
    : emptyCard(selectedDay === today ? 'No events today' : 'No events on this day', 'calendar-days'));
  const horizon = addDays(today, 30);
  const due = recurring.filter(item => item.due && item.due > today && item.due <= horizon)
    .map(item => ({ item, day: item.due }));
  const upcoming = [...upcomingEvents(calendar, today, 30, false), ...due].sort(sortRows);
  if (upcoming.length) {
    container.append(sectionHeading('Upcoming', 'calendar-days', node('span', 'section-note', 'Next 30 days')),
      eventCard(upcoming.map(row => row.event ? eventRow(row, true, today) : recurringRow(row, today))));
  }
}

function showStatus(message) {
  status.textContent = message;
  showSynced(saved?.synced_at);
}

async function refresh() {
  if (!db || refreshing) return;
  if (!navigator.onLine) {
    showStatus(saved?.calendar ? 'Offline' : 'Connect to download your calendar.');
    return;
  }
  refreshing = true;
  element('refresh').disabled = true;
  try {
    const snapshot = () => fetch('/api/calendar', { cache: 'no-store', redirect: 'manual', signal: AbortSignal.timeout(20000) });
    const response = await snapshot();
    const signIn = response.type === 'opaqueredirect' || response.status === 401 || response.status === 403;
    element('calendar-sign-in').hidden = !signIn;
    if (signIn) {
      showStatus('Calendar sign-in required');
      return;
    }
    if (!response.ok) throw new Error('Calendar refresh failed');
    let incoming = await response.json();
    const workspace = await read(db, 'settings', 'workspace');
    if ((workspace && incoming.workspace !== workspace) || (saved && incoming.workspace !== saved.workspace)) {
      showStatus('Calendar workspace changed');
      return;
    }
    if (!saved || saved.synced_at !== incoming.synced_at || saved.workspace !== incoming.workspace) {
      await storeSetting(db, calendarKey, incoming);
      saved = incoming;
      render();
    }
    if (incoming.calendar?.editable) {
      const applied = await sendChanges(incoming.workspace);
      if (applied.length) {
        // The desktop only acknowledges an applied change after publishing its refreshed snapshot.
        const latest = await snapshot();
        if (!latest.ok) throw new Error('Could not refresh Calendar after sync');
        incoming = await latest.json();
        if (incoming.workspace !== saved.workspace || !incoming.calendar) throw new Error('Calendar workspace changed');
        await storeSetting(db, calendarKey, incoming);
        saved = incoming;
        for (const id of applied) await removeSetting(db, changeKey(id));
        render();
      }
    }
    showStatus(incoming.calendar ? '' : 'Calendar has not been published from desktop yet.');
  } catch (error) {
    showStatus(error.name === 'Error' ? error.message : 'Could not refresh Calendar');
  } finally {
    outbox = await readOutbox().catch(() => outbox);
    renderOutbox();
    refreshing = false;
    element('refresh').disabled = false;
  }
}

async function start() {
  db = await openNotes();
  saved = await read(db, 'settings', calendarKey);
  recurring = (await read(db, 'settings', 'desktop-dashboard'))?.dashboard?.recurring ?? [];
  outbox = await readOutbox();
  render();
  showSynced(saved?.synced_at);
  renderOutbox();
  startRecurrenceForm();
  element('event-edit').addEventListener('click', () => openEventEditor());
  element('calendar-new').addEventListener('click', () => openEventEditor(true));
  element('event-delete').addEventListener('click', openDeleteDialog);
  element('calendar-delete-confirm').addEventListener('click', deleteEvent);
  element('event-toggle').addEventListener('click', toggleEvent);
  element('calendar-edit-form').addEventListener('submit', saveEvent);
  element('calendar-edit-cancel').addEventListener('click', () => editDialog.close());
  element('calendar-export').addEventListener('click', exportChanges);
  if (agendaView) bindMonthSwipes();
  element('calendar-prev').addEventListener('click', () => moveMonth(-1));
  element('calendar-next').addEventListener('click', () => moveMonth(1));
  element('calendar-today').addEventListener('click', () => selectCalendarDay(dayIn(saved.calendar.timezone)));
  element('refresh').addEventListener('click', refresh);
  window.addEventListener('online', refresh);
  window.addEventListener('offline', () => showStatus('Offline'));
  window.addEventListener('pageshow', event => { if (event.persisted) void refresh(); });
  document.addEventListener('visibilitychange', () => { if (!document.hidden) void refresh(); });
  setInterval(() => { if (!document.hidden && navigator.onLine) void refresh(); }, 30000);
  if ('serviceWorker' in navigator) void navigator.serviceWorker.register('/sw.js').catch(() => {});
  await refresh();
}

if (!dashboardView) start().catch(() => showStatus('Could not open the saved Calendar on this device.'));

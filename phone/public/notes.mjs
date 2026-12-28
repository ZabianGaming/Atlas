import { editNote, openNotes, read, removeMissing, removeSetting, savePage, saveResponse, storeSetting } from './storage.mjs';
import { showFormatBar } from './format-bar.mjs';
import { openFormatted } from './note-format.mjs';
import { splitPhotos } from './note-photos.mjs';
import { iconFor, iconTile, node } from './ui.mjs';

const element = id => document.getElementById(id);
const title = element('title');
const body = element('body');
let db;
let selected;
let section = null;
let filter = 'all';
let pinned = [];
let recent = [];
let libraryVersion = 0;
let editorRevision = null;
let editorVersion = 0;
let workspace;
let syncing = false;
let pendingWrite = Promise.resolve();
let saveFailed = false;
const sent = new Map();
let timer;
let editorFolder = '';
let formatted;
let route = history.state?.atlasNotes ?? { index: 0, section: null, query: '', scroll: 0 };
let routeRestore = 0;
let keyboardBack = false;

function pushRoute(destination) {
  route = { ...route, section, filter, query: element('search').value, scroll: element('library-scroll').scrollTop };
  history.replaceState({ atlasNotes: route }, '');
  route = { ...destination, index: route.index + 1 };
  history.pushState({ atlasNotes: route }, '');
}

function status(message, error = false) {
  for (const id of ['status', 'settings-status']) {
    const output = element(id);
    if (output.textContent !== message) output.textContent = message;
    output.toggleAttribute('data-error', error);
  }
  const dock = document.querySelector('.dock');
  const notice = error || !element('sign-in').hidden;
  dock.toggleAttribute('data-notice', notice);
  dock.toggleAttribute('data-quiet', !notice && ['Synced', 'Syncing notes…'].includes(message));
}

function requireSignIn(required) {
  for (const link of document.querySelectorAll('[data-sign-in]')) link.hidden = !required;
}

function sizeEditor() {
  element('body-sizing').textContent = body.value + '\n ';
}

function schedule() {
  clearTimeout(timer);
  timer = setTimeout(() => void sync(), 1200);
}

function folderLabel(folder) {
  return folder.replace(/^\.general\/?/, '').replaceAll('/', ' / ') || 'Overview';
}

function showSections(records, searching) {
  const list = element('sections');
  const counts = new Map([['', 0]]);
  for (const { folder } of records) counts.set(folder, (counts.get(folder) ?? 0) + 1);
  if (section !== null && !counts.has(section)) section = null;
  const options = [null, ...[...counts.keys()].sort()];
  if (list.children.length !== options.length || options.some((folder, i) => list.children[i].dataset.section !== (folder ?? '/'))) {
    const focused = list.contains(document.activeElement) ? document.activeElement.dataset.section : null;
    const buttons = options.map(folder => {
      const button = element('section-row').content.firstElementChild.cloneNode(true);
      button.dataset.section = folder ?? '/';
      button.querySelector('.section-name').textContent = folder === null ? 'All notes' : folderLabel(folder);
      button.addEventListener('click', () => {
        if (folder !== section || element('search').value) {
          pushRoute({ section: folder, query: '', scroll: 0 });
        }
        section = folder;
        filter = 'all';
        element('search').value = '';
        element('section-picker').close();
        element('library-scroll').scrollTop = 0;
        void showLibrary();
      });
      return button;
    });
    list.replaceChildren(...buttons);
    buttons.find(button => button.dataset.section === focused)?.focus({ preventScroll: true });
  }
  for (const [i, button] of [...list.children].entries()) {
    const folder = options[i];
    button.setAttribute('aria-current', String(folder === section));
    button.querySelector('.section-count').textContent = folder === null ? records.length : counts.get(folder);
  }
  const chip = element('open-sections');
  chip.textContent = section === null ? 'Sections' : folderLabel(section);
  chip.setAttribute('aria-pressed', String(!searching && section !== null));
  for (const button of document.querySelectorAll('[data-filter]')) {
    button.setAttribute('aria-pressed', String(!searching && section === null && button.dataset.filter === filter));
  }
}

function groupHeading(text, count) {
  const item = node('li', 'section-heading');
  item.append(node('h2', '', text), node('span', 'section-note', `${count} ${count === 1 ? 'note' : 'notes'}`));
  return item;
}

function noteSnippet(note) {
  const line = splitPhotos(note.body).map(part => part.text ?? '\n').join('').split(/\r?\n/).map(text => text.trim())
    .find(text => text && !/^(?:#{1,6}\s|[!`|])/.test(text));
  // Keep credentials out of the list. Opening the note shows its text.
  if (line && /\b(?:secrets?|passwords?|passcodes?|tokens?|api keys?)\b/i.test(note.title)) return '••••••••••••';
  const text = line?.replace(/^(?:[-*+]|\d+[.)])\s+(?:\[[ x]\]\s*)?|^>\s*/i, '').replace(/<\/?(?:u|sub|sup|span)\b[^>]*>|\*\*|~~/g, '')
    .replaceAll('&emsp;', ' ').replace(/\[([^\]]+)\]\([^)\s]+\)/g, '$1').replace(/\\([!-/:-@[-`{-~])/g, '$1');
  return text?.slice(0, 160) ?? '';
}

// Pins and recent notes are preferences for this phone. They stay out of the synced note.
function savePreference(key, value) {
  storeSetting(db, key, value).catch(() => status('Could not save this preference on your phone.', true));
}

function showPin() {
  const on = pinned.includes(selected);
  const button = element('pin');
  button.setAttribute('aria-pressed', String(on));
  button.title = on ? 'Unpin note' : 'Pin note';
}

function togglePin() {
  pinned = pinned.includes(selected) ? pinned.filter(id => id !== selected) : [...pinned, selected];
  savePreference('pinned-notes', pinned);
  showPin();
}

async function showLibrary() {
  const version = ++libraryVersion;
  const records = await read(db, 'notes');
  if (version !== libraryVersion) return;
  const search = element('search').value.trim().toLocaleLowerCase();
  const list = element('notes');
  const focusedPage = list.contains(document.activeElement) ? document.activeElement.dataset.page : null;
  element('export').disabled = !saveFailed && !records.some(note => note.draft);
  showSections(records, Boolean(search));
  const rows = document.createDocumentFragment();
  let focus;
  function addNotes(notes) {
    for (const note of notes) {
      const item = element('page-row').content.cloneNode(true);
      const button = item.querySelector('button');
      const title = note.title || 'Untitled';
      const folder = folderLabel(note.folder);
      const { icon, tint } = iconFor(title, 'file-text', 'neutral');
      button.dataset.page = note.id;
      button.prepend(iconTile(icon, tint));
      item.querySelector('.page-title').textContent = title;
      const preview = item.querySelector('.page-snippet');
      preview.textContent = noteSnippet(note);
      preview.hidden = !preview.textContent;
      item.querySelector('.page-pending').hidden = !note.draft;
      item.querySelector('.page-section').textContent = (section === null || search) && folder !== 'Overview' ? folder : '';
      button.addEventListener('click', event => {
        pushRoute({ section, filter, query: element('search').value, note: note.id });
        void showNote(note.id, true, event.detail === 0);
      });
      if (note.id === focusedPage) focus = button;
      rows.append(item);
    }
  }
  records.sort((a, b) => a.title.localeCompare(b.title));
  const listed = ids => ids.map(id => records.find(note => note.id === id)).filter(Boolean);
  let shown;
  let heading;
  let hint;
  if (search) {
    shown = records.filter(note => [note.title, note.body, note.folder].some(value => value.toLocaleLowerCase().includes(search)));
    heading = 'Search Results';
    hint = 'No notes match your search.';
  } else if (section !== null) {
    shown = records.filter(note => note.folder === section);
    heading = folderLabel(section);
    hint = 'No notes in this section yet.';
  } else if (filter === 'pinned') {
    shown = listed(pinned);
    heading = 'Pinned';
    hint = 'Open a note and tap the pin to keep it here.';
  } else if (filter === 'recent') {
    shown = listed(recent);
    heading = 'Recent';
    hint = 'Notes you open on this phone appear here.';
  } else {
    const pins = listed(pinned);
    if (pins.length) {
      rows.append(groupHeading('Pinned', pins.length));
      addNotes(pins);
    }
    shown = records.filter(note => !pins.includes(note));
    heading = pins.length ? 'Other Notes' : 'All Notes';
    hint = pins.length ? '' : 'No notes on this device yet.';
  }
  if (shown.length || hint) rows.append(groupHeading(heading, shown.length));
  addNotes(shown);
  if (!shown.length && hint) rows.append(node('li', 'card empty-card', hint));
  list.replaceChildren(rows);
  list.setAttribute('aria-busy', 'false');
  focus?.focus({ preventScroll: true });
}

function closeFormatted() {
  formatted?.close();
  formatted = undefined;
  showFormatBar();
}

function openEditor(note) {
  closeFormatted();
  selected = note.id;
  editorRevision = note.revision;
  editorFolder = note.folder;
  title.value = note.title;
  body.value = note.body;
  formatted = openFormatted(element('formatted'), note.body, value => {
    if (value === body.value) return;
    body.value = value;
    saveEdit();
  });
  element('formatted').hidden = !formatted;
  element('plain-writing').hidden = Boolean(formatted);
  showFormatBar(formatted);
  if (formatted) void formatted.refresh(workspace);
  else sizeEditor();
  element('folder').textContent = folderLabel(note.folder);
  element('conflict').hidden = !note.conflict_of;
  element('editor').hidden = false;
  element('library').hidden = true;
  element('workspace').setAttribute('data-editing', '');
  showPin();
}

async function showNote(id, focusPage = false, fromKeyboard = false) {
  const version = focusPage ? ++editorVersion : editorVersion;
  await pendingWrite;
  if (saveFailed) return;
  const note = await read(db, 'notes', id);
  if (!note || version !== editorVersion || (!focusPage && selected !== id)) return false;
  openEditor(note);
  if (focusPage) {
    recent = [id, ...recent.filter(other => other !== id)].slice(0, 12);
    savePreference('recent-notes', recent);
    element('page').scrollTop = 0;
    element(fromKeyboard ? 'back' : 'editor').focus({ preventScroll: true });
  }
  return true;
}

async function restoreRoute(destination) {
  const fromKeyboard = keyboardBack;
  keyboardBack = false;
  const restore = ++routeRestore;
  if (destination.index === route.index) return;
  const version = ++editorVersion;
  await pendingWrite;
  if (restore !== routeRestore) return;
  if (saveFailed || version !== editorVersion) {
    history.go(route.index - destination.index);
    return;
  }
  const previous = selected;
  route = destination;
  for (const dialog of document.querySelectorAll('dialog[open]')) dialog.close();
  section = route.section;
  filter = route.filter ?? 'all';
  element('search').value = route.query;
  if (route.note && await showNote(route.note, true)) return;
  if (restore !== routeRestore) return;
  selected = undefined;
  closeFormatted();
  element('editor').hidden = true;
  element('library').hidden = false;
  element('workspace').removeAttribute('data-editing');
  await showLibrary();
  if (restore !== routeRestore) return;
  element('library-scroll').scrollTop = route.scroll ?? 0;
  const focus = fromKeyboard
    ? [...element('notes').querySelectorAll('button')].find(button => button.dataset.page === previous) ?? element('open-sections')
    : element('library-title');
  focus.focus({ preventScroll: true });
}

function saveEdit() {
  const id = selected;
  if (!id) return;
  editorVersion += 1;
  if (!formatted) sizeEditor();
  const base = editorRevision;
  const patch = { title: title.value, body: body.value, folder: editorFolder };
  const write = pendingWrite.then(() => editNote(db, id, patch, base));
  pendingWrite = write.then(() => {
    saveFailed = false;
    element('export').disabled = false;
    status('Saved here · Waiting to sync');
    schedule();
  }).catch(() => {
    saveFailed = true;
    element('export').disabled = false;
    status('Could not save on this device. Open Sync settings to export your draft.', true);
  });
}

class SignInRequired extends Error {}

async function api(path, mutation) {
  const response = await fetch(path, {
    method: mutation ? 'PUT' : 'GET',
    cache: 'no-store',
    credentials: 'same-origin',
    redirect: 'manual',
    headers: {
      Accept: 'application/json',
      ...(mutation ? { 'Content-Type': 'application/json', 'X-Atlas-Workspace': workspace } : {}),
    },
    body: mutation ? JSON.stringify(mutation) : undefined,
    signal: AbortSignal.timeout(20000),
  });
  if (response.type === 'opaqueredirect' || response.status === 401 || response.status === 403) {
    throw new SignInRequired();
  }
  if (!response.headers.get('content-type')?.includes('application/json')) throw new Error('Cloud sync is unavailable.');
  const result = await response.json();
  if (!response.ok) throw new Error(result.error || 'Cloud sync is unavailable.');
  return result;
}

async function syncNotes() {
  const first = await api('/api/notes');
  requireSignIn(false);
  if (workspace && first.workspace !== workspace) throw new Error('The cloud workspace changed. Export pending notes before switching.');
  workspace = first.workspace;
  await storeSetting(db, 'workspace', workspace);

  let hadConflict = false;
  let rejectedDraft = false;
  for (const note of await read(db, 'notes')) {
    if (!note.draft) continue;
    const { title, body, folder, revision: base } = note;
    if (new TextEncoder().encode(body).length > 256 * 1024) {
      rejectedDraft = true;
      continue;
    }
    const mutation = { title, body, folder, base, sent: sent.get(note.id) };
    sent.set(note.id, { title, body, folder });
    const result = await api(`/api/notes/${note.id}`, mutation);
    await saveResponse(db, result, note);
    hadConflict ||= Boolean(result.conflict);
  }

  let after = null;
  const stored = new Set([selected]);
  do {
    const page = await api('/api/notes' + (after ? `?after=${after}` : ''));
    if (page.workspace !== workspace) throw new Error('The cloud workspace changed during sync.');
    await savePage(db, page.notes);
    for (const note of page.notes) stored.add(note.id);
    after = page.next;
  } while (after);
  await removeMissing(db, stored);

  await pendingWrite;
  const version = editorVersion;
  const records = await read(db, 'notes');
  const editing = records.find(note => note.id === selected);
  // Keep the current editor intact. Applying a remote change underneath the cursor
  // would let the next keystroke overwrite it without showing the user both versions.
  // Skip this while the cursor is in the note, or if anything was typed since the read above.
  if (editing && !editing.draft && !saveFailed && version === editorVersion) {
    if (editing.title === title.value && editing.body === body.value) editorRevision = editing.revision;
    else if (!element('editor').contains(document.activeElement)) await showNote(editing.id);
  }
  void formatted?.refresh(workspace);
  await showLibrary();
  if (saveFailed) return;
  if (rejectedDraft) {
    status('A note exceeds the 256 KiB sync limit. Its draft is saved here.', true);
  } else if (records.some(note => note.draft)) {
    status('Saved here · Waiting to sync');
    schedule();
  } else {
    status(hadConflict ? 'Synced · The other version was kept as a separate note' : 'Synced');
  }
}

async function sync() {
  if (syncing || !db) return;
  if (saveFailed) return;
  if (!navigator.onLine) {
    status('Offline · Notes save here');
    return;
  }
  syncing = true;
  element('sync').disabled = true;
  try {
    await pendingWrite;
    status('Syncing notes…');
    if (navigator.locks) await navigator.locks.request('atlas-notes-sync', syncNotes);
    else await syncNotes();
  } catch (error) {
    if (error instanceof SignInRequired) {
      requireSignIn(true);
      status('Local notes available');
    } else {
      status(error instanceof TypeError || error.name === 'TimeoutError'
        ? 'Could not reach Atlas. Local notes are still available.' : error.message, true);
    }
  } finally {
    syncing = false;
    element('sync').disabled = false;
  }
}

async function reportOfflineStorage() {
  const output = element('offline-storage');
  try {
    const protectedStorage = await navigator.storage?.persisted?.() || await navigator.storage?.persist?.();
    output.textContent = protectedStorage ? 'Offline storage protected' : 'Offline storage is best effort on this device.';
  } catch {
    output.textContent = 'Could not confirm offline storage protection.';
  }
}

async function exportDrafts() {
  await pendingWrite;
  const notes = (await read(db, 'notes')).filter(note => note.draft);
  if (saveFailed && selected) {
    notes.push({ id: selected, title: title.value, body: body.value, recoveredFromEditor: true });
  }
  const url = URL.createObjectURL(new Blob([JSON.stringify(notes, null, 2)], { type: 'application/json' }));
  const link = document.createElement('a');
  link.href = url;
  link.download = 'atlas-unsynced-notes.json';
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 30000);
}

async function start() {
  db = await openNotes();
  await removeSetting(db, 'key');
  workspace = await read(db, 'settings', 'workspace');
  history.scrollRestoration = 'manual';
  history.replaceState({ atlasNotes: route }, '');
  section = route.section;
  filter = route.filter ?? 'all';
  element('search').value = route.query;
  pinned = await read(db, 'settings', 'pinned-notes') ?? [];
  recent = await read(db, 'settings', 'recent-notes') ?? [];
  await showLibrary();
  window.addEventListener('popstate', event => {
    if (event.state?.atlasNotes) void restoreRoute(event.state.atlasNotes);
  });
  if (route.note) await showNote(route.note, true);
  else element('library-scroll').scrollTop = route.scroll ?? 0;
  element('new').disabled = false;
  element('open-sections').disabled = false;
  title.addEventListener('input', saveEdit);
  title.addEventListener('keydown', event => {
    if (event.key !== 'Enter' || event.isComposing) return;
    event.preventDefault();
    (formatted ?? body).focus();
  });
  body.addEventListener('input', saveEdit);
  element('search').addEventListener('input', () => {
    element('library-scroll').scrollTop = 0;
    void showLibrary();
  });
  element('sync').addEventListener('click', () => void sync());
  element('export').addEventListener('click', () => void exportDrafts());
  element('new').addEventListener('click', () => {
    const id = crypto.randomUUID().replaceAll('-', '');
    pushRoute({ section, filter, query: element('search').value, note: id });
    openEditor({ id, title: '', body: '', folder: section ?? '', revision: null });
    element('page').scrollTop = 0;
    // Focus in the tap handler so iOS can open the software keyboard.
    title.focus({ preventScroll: true });
    saveEdit();
  });
  element('pin').addEventListener('click', togglePin);
  for (const button of document.querySelectorAll('[data-filter]')) {
    button.addEventListener('click', () => {
      filter = button.dataset.filter;
      section = null;
      element('search').value = '';
      element('library-scroll').scrollTop = 0;
      void showLibrary();
    });
  }
  element('back').addEventListener('click', event => {
    keyboardBack = event.detail === 0;
    history.back();
  });
  for (const link of document.querySelectorAll('[data-sign-in]')) {
    link.addEventListener('click', async event => {
      event.preventDefault();
      await pendingWrite;
      if (saveFailed) return;
      if (navigator.onLine) window.location.assign(link.href);
      else status('Connect to the internet to sign in. Local notes are still available.');
    });
  }
  window.addEventListener('online', schedule);
  window.addEventListener('offline', () => { if (!saveFailed) status('Offline · Notes save here'); });
  document.addEventListener('visibilitychange', () => { if (!document.hidden) schedule(); });
  setInterval(() => { if (!document.hidden && navigator.onLine) void sync(); }, 30000);
  void reportOfflineStorage();
  if ('serviceWorker' in navigator) {
    navigator.serviceWorker.register('/sw.js').catch(() => {
      element('offline-storage').textContent = 'Offline launch is unavailable. Reopen Atlas online to retry setup.';
    });
  }
  void sync();
}

element('open-sections').addEventListener('click', () => element('section-picker').showModal());
for (const button of document.querySelectorAll('[data-settings]')) {
  button.addEventListener('click', () => element('settings').showModal());
}
for (const button of document.querySelectorAll('[data-close]')) {
  button.addEventListener('click', () => button.closest('dialog').close());
}

start().catch(() => {
  const list = element('notes');
  list.removeAttribute('aria-busy');
  list.replaceChildren();
  status('Atlas could not open its local notes storage on this device.', true);
});

import { editNote, openNotes, read, removeSetting, savePage, saveResponse, storeSetting } from './storage.mjs';

const element = id => document.getElementById(id);
const title = element('title');
const body = element('body');
let db;
let selected;
let section = null;
let libraryVersion = 0;
let editorRevision = null;
let editorVersion = 0;
let workspace;
let syncing = false;
let pendingWrite = Promise.resolve();
let saveFailed = false;
let timer;

function status(message, error = false) {
  const output = element('status');
  output.textContent = message;
  output.toggleAttribute('data-error', error);
}

function schedule() {
  clearTimeout(timer);
  timer = setTimeout(() => void sync(), 1200);
}

function folderLabel(folder) {
  return folder.replace(/^\.general\/?/, '').replaceAll('/', ' / ') || 'Overview';
}

function showSections(records, searching) {
  const tabs = element('sections');
  const folders = [...new Set(records.map(note => note.folder))].sort();
  if (!folders.includes('')) folders.unshift('');
  if (section !== null && !folders.includes(section)) section = null;
  const options = [null, ...folders];
  if (tabs.children.length !== options.length || options.some((folder, i) => tabs.children[i].dataset.section !== (folder ?? '/'))) {
    const buttons = options.map(folder => {
      const button = document.createElement('button');
      button.type = 'button';
      button.dataset.section = folder ?? '/';
      button.textContent = folder === null ? 'All pages' : folderLabel(folder);
      button.addEventListener('click', () => {
        section = folder;
        element('search').value = '';
        void showLibrary();
      });
      return button;
    });
    tabs.replaceChildren(...buttons);
  }
  for (const [i, button] of [...tabs.children].entries()) {
    button.setAttribute('aria-pressed', String(!searching && options[i] === section));
  }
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
  for (const note of records.sort((a, b) => a.title.localeCompare(b.title))) {
    if (search && ![note.title, note.body, note.folder].some(value => value.toLocaleLowerCase().includes(search))) continue;
    if (!search && section !== null && note.folder !== section) continue;
    const item = element('page-row').content.cloneNode(true);
    const button = item.querySelector('button');
    button.dataset.page = note.id;
    if (note.id === selected) button.setAttribute('aria-current', 'page');
    item.querySelector('.page-title').textContent = note.title || 'Untitled';
    const snippet = note.body.split(/\r?\n/).map(line => line.trim())
      .find(line => line && !/^(?:#{1,6}\s|[!`|])/.test(line));
    const preview = item.querySelector('.page-snippet');
    preview.textContent = snippet?.slice(0, 160) ?? '';
    preview.hidden = !snippet;
    const meta = item.querySelector('.metadata');
    meta.textContent = [
      (section === null || search) && note.folder ? folderLabel(note.folder) : '',
      note.draft ? 'Waiting to sync' : '',
    ].filter(Boolean).join(' · ');
    meta.hidden = !meta.textContent;
    button.addEventListener('click', () => void showNote(note.id, true));
    if (note.id === focusedPage) focus = button;
    rows.append(item);
  }
  if (!rows.children.length) {
    const hint = document.createElement('li');
    hint.className = 'empty';
    hint.textContent = search ? 'No pages match your search.'
      : section === null ? 'No pages on this iPhone yet.' : 'No pages in this section yet.';
    rows.append(hint);
  }
  list.replaceChildren(rows);
  focus?.focus({ preventScroll: true });
}

async function showNote(id, focusPage = false) {
  const version = editorVersion;
  await pendingWrite;
  if (saveFailed) return;
  const note = await read(db, 'notes', id);
  if (!note || version !== editorVersion) return;
  selected = id;
  editorRevision = note.revision;
  title.value = note.title;
  body.value = note.body;
  element('folder').textContent = folderLabel(note.folder);
  element('conflict').hidden = !note.conflict_of;
  element('editor').hidden = false;
  element('workspace').setAttribute('data-editing', '');
  if (focusPage) {
    window.scrollTo(0, 0);
    element('back').focus({ preventScroll: true });
  }
  await showLibrary();
}

function saveEdit() {
  const id = selected;
  if (!id) return;
  editorVersion += 1;
  const base = editorRevision;
  const patch = { title: title.value, body: body.value };
  const write = pendingWrite.then(() => editNote(db, id, patch, base));
  pendingWrite = write.then(() => {
    saveFailed = false;
    element('export').disabled = false;
    status('Saved on this iPhone · Waiting to sync');
    schedule();
  }).catch(() => {
    saveFailed = true;
    element('export').disabled = false;
    status('Could not save on this iPhone. Export this draft before leaving.', true);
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
  element('sign-in').hidden = true;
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
    const result = await api(`/api/notes/${note.id}`, { title, body, folder, base });
    await saveResponse(db, result, note);
    hadConflict ||= Boolean(result.conflict);
  }

  let after = null;
  do {
    const page = await api('/api/notes' + (after ? `?after=${after}` : ''));
    if (page.workspace !== workspace) throw new Error('The cloud workspace changed during sync.');
    await savePage(db, page.notes);
    after = page.next;
  } while (after);

  await pendingWrite;
  const records = await read(db, 'notes');
  const editing = records.find(note => note.id === selected);
  // Keep the current editor intact. Applying a remote change underneath the cursor
  // would let the next keystroke overwrite it without showing the user both versions.
  if (editing && !editing.draft && !saveFailed) {
    if (editing.title !== title.value || editing.body !== body.value) await showNote(editing.id);
    else editorRevision = editing.revision;
  }
  await showLibrary();
  if (saveFailed) return;
  if (rejectedDraft) {
    status('A note exceeds the 256 KiB sync limit. The draft is still saved on this iPhone.', true);
  } else if (records.some(note => note.draft)) {
    status('Saved on this iPhone · Waiting to sync');
    schedule();
  } else {
    status(hadConflict ? 'Synced · Both versions were kept as separate notes' : 'Synced');
  }
}

async function sync() {
  if (syncing || !db) return;
  if (saveFailed) return;
  if (!navigator.onLine) {
    status('Offline · Changes will sync when Atlas is open and connected');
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
      element('sign-in').hidden = false;
      status('Sign in to sync. Local notes are still available.');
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
  const settings = element('settings');
  element('new').disabled = false;
  await showLibrary();
  title.addEventListener('input', saveEdit);
  body.addEventListener('input', saveEdit);
  element('search').addEventListener('input', () => void showLibrary());
  element('sync').addEventListener('click', () => void sync());
  element('open-settings').addEventListener('click', () => settings.showModal());
  element('close-settings').addEventListener('click', () => settings.close());
  element('export').addEventListener('click', () => void exportDrafts());
  element('new').addEventListener('click', async () => {
    const id = crypto.randomUUID().replaceAll('-', '');
    try {
      await editNote(db, id, { folder: section ?? '' });
      await showNote(id);
      element('export').disabled = false;
      title.focus();
      schedule();
    } catch {
      status('Could not create a note on this iPhone.', true);
    }
  });
  element('back').addEventListener('click', async () => {
    await pendingWrite;
    if (saveFailed) return;
    const previous = selected;
    selected = undefined;
    element('editor').hidden = true;
    element('workspace').removeAttribute('data-editing');
    await showLibrary();
    ([...element('notes').querySelectorAll('button')].find(button => button.dataset.page === previous) ?? element('search')).focus();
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
  window.addEventListener('offline', () => { if (!saveFailed) status('Offline · Notes save on this iPhone'); });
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

start().catch(() => status('Atlas could not open its local notes storage on this device.', true));

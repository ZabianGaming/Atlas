export function openNotes() {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open('atlas-phone-notes', 1);
    request.onupgradeneeded = () => {
      request.result.createObjectStore('notes', { keyPath: 'id' });
      request.result.createObjectStore('settings');
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

export function read(db, store, key) {
  return new Promise((resolve, reject) => {
    const transaction = db.transaction(store);
    const records = transaction.objectStore(store);
    const request = key === undefined ? records.getAll() : records.get(key);
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

function write(db, store, action) {
  return new Promise((resolve, reject) => {
    const transaction = db.transaction(store, 'readwrite', { durability: 'strict' });
    action(transaction.objectStore(store));
    transaction.oncomplete = resolve;
    transaction.onabort = () => reject(transaction.error);
  });
}

export const storeSetting = (db, key, value) => write(db, 'settings', store => store.put(value, key));
export const removeSetting = (db, key) => write(db, 'settings', store => store.delete(key));

// `since` is the first revision in a run of saves made only by this phone. An editor opened
// anywhere in that run already contains the latest text, so its edits extend the newest revision.
export function editedRevision(note, base) {
  if (note.draft) return note.revision;
  const own = note.since !== undefined && (base ?? 0) >= note.since && (base ?? 0) <= note.revision;
  return own ? note.revision : base;
}

const sameText = (left, right) => left.title === right.title && left.body === right.body && left.folder === right.folder;

// Decide what to keep when a cloud note arrives. Returns nothing when the saved note stays as it is.
export function receivedNote(current, incoming, submitted) {
  if (!current) return incoming;
  if (submitted && sameText(submitted, incoming)) {
    if (current.revision !== submitted.revision) return;
    const since = current.since ?? submitted.revision ?? 0;
    if (current.draft === submitted.draft) return { ...incoming, since };
    // More text was typed while the request was in flight. It still needs to be sent.
    return { ...current, revision: incoming.revision, since };
  }
  // Text waiting on this phone is never replaced. The next sync sends it.
  if (current.draft || current.revision >= incoming.revision) return;
  return incoming;
}

export function editNote(db, id, patch, base = null) {
  return write(db, 'notes', store => {
    const request = store.get(id);
    request.onsuccess = () => {
      const note = request.result ?? { id, title: '', body: '', folder: '', revision: null };
      store.put({ ...note, ...patch, revision: editedRevision(note, base), draft: crypto.randomUUID() });
    };
  });
}

function accept(store, incoming, submitted) {
  const request = store.get(incoming.id);
  request.onsuccess = () => {
    const note = receivedNote(request.result, incoming, submitted);
    if (note) store.put(note);
  };
}

export function saveResponse(db, { note, conflict }, submitted) {
  return write(db, 'notes', store => {
    accept(store, note, submitted);
    if (conflict) accept(store, conflict);
  });
}

export function savePage(db, notes) {
  return write(db, 'notes', store => {
    for (const note of notes) accept(store, note);
  });
}

// Drop notes that were synced before and have since been removed from the cloud. Unsent text stays.
export function removeMissing(db, stored) {
  return write(db, 'notes', store => {
    const request = store.getAll();
    request.onsuccess = () => {
      for (const note of request.result) {
        if (!note.draft && note.revision && !stored.has(note.id)) store.delete(note.id);
      }
    };
  });
}

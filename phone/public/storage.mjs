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

export function editNote(db, id, patch, base = null) {
  return write(db, 'notes', store => {
    const request = store.get(id);
    request.onsuccess = () => {
      const note = request.result ?? { id, title: '', body: '', folder: '', revision: null };
      store.put({ ...note, ...patch, revision: note.draft ? note.revision : base, draft: crypto.randomUUID() });
    };
  });
}

function accept(store, incoming, submitted, forked) {
  const request = store.get(incoming.id);
  request.onsuccess = () => {
    const current = request.result;
    if (!current || (current.revision ?? 0) <= incoming.revision) {
      if (!current?.draft || current.draft === submitted?.draft) {
        store.put(incoming);
      } else if (submitted && !forked && current.revision === submitted.revision) {
        // Another edit was saved while the request was flying. It still needs to be sent.
        store.put({ ...current, revision: incoming.revision });
      }
    }
  };
}

export function saveResponse(db, { note, conflict }, submitted) {
  return write(db, 'notes', store => {
    accept(store, note, submitted, Boolean(conflict));
    if (conflict) accept(store, conflict);
  });
}

export function savePage(db, notes) {
  return write(db, 'notes', store => {
    for (const note of notes) accept(store, note);
  });
}

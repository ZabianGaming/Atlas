var __defProp = Object.defineProperty;
var __name = (target, value) => __defProp(target, "name", { value, configurable: true });

// worker.mjs
import { timingSafeEqual } from "node:crypto";
var ID = /^(?:[a-f0-9]{16}|[a-f0-9]{32})$/;
var encoder = new TextEncoder();
var BODY_LIMIT = 1600 * 1024;
var PAGE_SIZE = 12;
function json(data, status = 200) {
  return Response.json(data, {
    status,
    headers: { "Cache-Control": "private, no-store", "X-Content-Type-Options": "nosniff" }
  });
}
__name(json, "json");
function authenticated(request, key) {
  const value = request.headers.get("Authorization");
  if (!value?.startsWith("Bearer ")) return false;
  const candidate = encoder.encode(value.slice(7));
  const secret = encoder.encode(key);
  return candidate.length === secret.length && timingSafeEqual(candidate, secret);
}
__name(authenticated, "authenticated");
async function readMutation(request) {
  const reader = request.body?.getReader();
  if (!reader) return null;
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let payload = "";
  let bytes = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      bytes += value.byteLength;
      if (bytes > BODY_LIMIT) {
        await reader.cancel();
        return null;
      }
      payload += decoder.decode(value, { stream: true });
    }
    const note = JSON.parse(payload + decoder.decode());
    if (typeof note?.title !== "string" || note.title.length > 240 || /[\r\n]/.test(note.title) || typeof note.body !== "string" || encoder.encode(note.body).length > 256 * 1024 || typeof note.folder !== "string" || note.folder.length > 512 || /[\r\n]/.test(note.folder) || note.base !== null && (!Number.isSafeInteger(note.base) || note.base < 1)) return null;
    return note;
  } catch {
    return null;
  }
}
__name(readMutation, "readMutation");
async function insert(db, id, { title, body, folder }, conflictOf = null) {
  return db.prepare(`INSERT INTO notes (id, title, body, folder, revision, conflict_of)
    VALUES (?, ?, ?, ?, 1, ?) ON CONFLICT(id) DO NOTHING RETURNING *`).bind(id, title, body, folder, conflictOf).first();
}
__name(insert, "insert");
function find(db, id) {
  return db.prepare("SELECT * FROM notes WHERE id = ?").bind(id).first();
}
__name(find, "find");
function sameText(left, right) {
  return left.title === right.title && left.body === right.body && left.folder === right.folder;
}
__name(sameText, "sameText");
async function save(db, id, draft) {
  let note = await find(db, id);
  if (note && sameText(note, draft)) return json({ note });
  const written = draft.base === null ? await insert(db, id, draft) : await db.prepare(`UPDATE notes SET title = ?, body = ?, folder = ?, revision = revision + 1
        WHERE id = ? AND revision = ? RETURNING *`).bind(draft.title, draft.body, draft.folder, id, draft.base).first();
  if (written) return json({ note: written });
  note = await find(db, id);
  if (!note) return json({ error: "The synced note is missing. Your draft was kept on this device." }, 409);
  if (sameText(note, draft)) return json({ note });
  const digest = await crypto.subtle.digest("SHA-256", encoder.encode(JSON.stringify([
    id,
    draft.base,
    draft.title,
    draft.body,
    draft.folder
  ])));
  const copyId = Array.from(new Uint8Array(digest).slice(0, 16), (b) => b.toString(16).padStart(2, "0")).join("");
  const suffix = " (sync conflict)";
  const title = (draft.title || "Untitled").slice(0, 240 - suffix.length) + suffix;
  const conflict = await insert(db, copyId, { ...draft, title }, id) ?? await find(db, copyId);
  return json({ note, conflict });
}
__name(save, "save");
var worker_default = {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (!url.pathname.startsWith("/api/")) return env.ASSETS.fetch(request);
    if (typeof env.ATLAS_SYNC_KEY !== "string" || !/^[A-Za-z0-9_-]{32,128}$/.test(env.ATLAS_SYNC_KEY) || !env.NOTES) {
      return json({ error: "Cloud sync is not configured." }, 503);
    }
    if (!authenticated(request, env.ATLAS_SYNC_KEY)) return json({ error: "Check your sync key." }, 401);
    const workspace = await env.NOTES.prepare("SELECT id FROM workspace WHERE singleton = 1").first("id");
    if (!workspace) return json({ error: "Cloud sync database is not initialized." }, 503);
    if (request.method === "GET" && url.pathname === "/api/notes") {
      const after = url.searchParams.get("after") ?? "";
      if (after && !ID.test(after)) return json({ error: "Invalid page cursor." }, 400);
      const { results: notes } = await env.NOTES.prepare("SELECT * FROM notes WHERE id > ? ORDER BY id LIMIT ?").bind(after, PAGE_SIZE).all();
      return json({ workspace, notes, next: notes.length === PAGE_SIZE ? notes.at(-1).id : null });
    }
    const id = url.pathname.match(/^\/api\/notes\/([^/]+)$/)?.[1];
    if (request.method === "PUT" && id && ID.test(id)) {
      if (request.headers.get("X-Atlas-Workspace") !== workspace) {
        return json({ error: "The cloud workspace changed. Your draft was kept on this device." }, 409);
      }
      if (!request.headers.get("Content-Type")?.startsWith("application/json")) return json({ error: "JSON required." }, 415);
      const mutation = await readMutation(request);
      if (!mutation) return json({ error: "Invalid note or note exceeds the 256 KiB limit." }, 422);
      return save(env.NOTES, id, mutation);
    }
    return json({ error: "Not found." }, 404);
  }
};
export {
  worker_default as default
};
//# sourceMappingURL=worker.js.map

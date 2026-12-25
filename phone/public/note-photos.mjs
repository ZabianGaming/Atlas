const image = String.raw`!\[((?:\\[^\n]|[^\]\\\n])*)\]\(/notes/attachments/([a-f0-9]{32})/([^/\s)]+)\)`;
const wrapper = String.raw`<span class="note-photo-(?:inline|wrap|margin|free(?:-wrap)?)(?: note-photo-wrap-(?:left|right))?"(?: style="[^"<>]*")?>`;
const markup = new RegExp(`${wrapper}${image}</span>|${image}`, 'g');

function codeRanges(body) {
  const ranges = [];
  const fence = /^ {0,3}(`{3,}|~{3,})(.*)$/gm;
  let open;
  for (const match of body.matchAll(fence)) {
    if (!open) {
      open = match;
    } else if (match[1][0] === open[1][0] && match[1].length >= open[1].length && !match[2].trim()) {
      ranges.push([open.index, match.index + match[0].length]);
      open = null;
    }
  }
  if (open) ranges.push([open.index, body.length]);
  return ranges;
}

export function splitPhotos(body) {
  if (!body.includes('/notes/attachments/')) return [{ text: body }];
  const ranges = codeRanges(body);
  const parts = [];
  let end = 0;
  let range = 0;
  for (const match of body.matchAll(markup)) {
    while (ranges[range]?.[1] <= match.index) range += 1;
    if (ranges[range]?.[0] <= match.index || body[match.index - 1] === '\\') continue;
    const lineStart = body.lastIndexOf('\n', match.index - 1) + 1;
    // Atlas serializes inline code with backticks. Leave image syntax inside it alone.
    const ticks = body.slice(lineStart, match.index).match(/(?<!\\)`+/g) ?? [];
    if (ticks.length % 2) continue;
    const alt = (match[1] ?? match[4]).replace(/\\(.)/g, '$1');
    parts.push({ text: body.slice(end, match.index) });
    parts.push({ source: match[0], id: match[2] ?? match[5], alt: alt || 'Note photo' });
    end = match.index + match[0].length;
  }
  parts.push({ text: body.slice(end) });
  return parts;
}

const types = new Set(['image/png', 'image/jpeg', 'image/gif', 'image/webp']);

async function openCache(workspace) {
  try {
    return await caches.open(`atlas-note-photos-${workspace}`);
  } catch {
    // Photos can still be displayed online if the browser denies local storage.
  }
}

async function loadPhoto(id, workspace, cache, signal) {
  const path = '/api/photos/' + id;
  const cached = await cache?.match(path).catch(() => undefined);
  if (cached) return cached.blob();
  if (!navigator.onLine || signal.aborted) return;
  const timeout = AbortSignal.timeout(20000);
  const request = new AbortController();
  const abort = () => request.abort();
  signal.addEventListener('abort', abort, { once: true });
  timeout.addEventListener('abort', abort, { once: true });
  try {
    const response = await fetch(path, {
      cache: 'no-store', credentials: 'same-origin', redirect: 'manual', signal: request.signal,
      headers: { 'X-Atlas-Workspace': workspace },
    });
    if (!response.ok || !types.has(response.headers.get('Content-Type'))) return;
    const blob = await response.blob();
    if (blob.size > 0 && blob.size <= 25 * 1024 * 1024) {
      await cache?.put(path, new Response(blob)).catch(() => {});
      return blob;
    }
  } finally {
    signal.removeEventListener('abort', abort);
    timeout.removeEventListener('abort', abort);
  }
}

export function editWithPhotos(container, parts, onInput) {
  const photos = [];
  const lifetime = new AbortController();
  const urls = new Set();
  let refreshing = false;
  for (const part of parts) {
    if (part.id) {
      const figure = document.createElement('figure');
      figure.className = 'note-photo';
      const label = document.createElement('figcaption');
      label.textContent = part.alt;
      const status = document.createElement('p');
      status.textContent = 'Photo unavailable';
      figure.append(label, status);
      container.append(figure);
      photos.push({ part, figure, status });
      continue;
    }
    if (!part.text.trim() && part !== parts.at(-1)) continue;
    const block = document.createElement('div');
    block.className = 'writing photo-writing';
    const mirror = document.createElement('div');
    mirror.setAttribute('aria-hidden', 'true');
    const input = document.createElement('textarea');
    input.setAttribute('aria-label', 'Note text');
    input.spellcheck = true;
    input.placeholder = 'Add text…';
    input.value = part.text;
    const resize = () => { mirror.textContent = input.value + ' '; };
    resize();
    input.addEventListener('input', () => {
      part.text = input.value;
      resize();
      onInput(parts.map(item => item.source ?? item.text).join(''));
    });
    block.append(mirror, input);
    container.append(block);
  }

  return {
    async refresh(workspace) {
      if (refreshing || !workspace || lifetime.signal.aborted) return;
      refreshing = true;
      try {
        const cache = await openCache(workspace);
        for (const photo of photos) {
          if (lifetime.signal.aborted) break;
          if (photo.loaded) continue;
          photo.status.textContent = navigator.onLine ? 'Loading photo…' : 'Photo unavailable offline';
          const blob = await loadPhoto(photo.part.id, workspace, cache, lifetime.signal).catch(() => undefined);
          if (!blob || lifetime.signal.aborted) {
            photo.status.textContent = navigator.onLine ? 'Photo unavailable' : 'Photo unavailable offline';
            continue;
          }
          const url = URL.createObjectURL(blob);
          urls.add(url);
          const img = document.createElement('img');
          img.alt = photo.part.alt;
          img.src = url;
          const ready = await img.decode().then(() => true, () => false);
          if (lifetime.signal.aborted) break;
          if (ready) {
            photo.figure.replaceChildren(img);
            photo.loaded = true;
          } else {
            photo.status.textContent = 'Photo could not be opened';
            urls.delete(url);
            URL.revokeObjectURL(url);
          }
        }
      } finally {
        refreshing = false;
      }
    },
    close() {
      lifetime.abort();
      for (const url of urls) URL.revokeObjectURL(url);
      container.replaceChildren();
    },
  };
}

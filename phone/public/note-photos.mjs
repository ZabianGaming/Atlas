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

function fileName(encoded) {
  try {
    return decodeURIComponent(encoded);
  } catch {
    return encoded;
  }
}

const fileColors = [
  [/^pdf$/, '#c8394f'], [/^(docx?|odt|rtf|txt|md)$/, '#3b6fc9'], [/^(xlsx?|ods|csv)$/, '#2b8a57'], [/^(pptx?|odp)$/, '#c4632a'],
  [/^(zip|7z|rar|gz|tar)$/, '#94721d'], [/^(mp3|wav|m4a|flac|mp4|mov|mkv|avi|webm)$/, '#8a4fc4'], [/^(html?|url|eml|msg)$/, '#1f8389'],
];
const lineLength = 14;

function fileLabel(name) {
  const lines = [''];
  for (const word of name.split(/\s+/).filter(Boolean)) {
    let rest = [...word];
    while (rest.length) {
      const used = [...lines.at(-1)].length;
      if (used && used + 1 + rest.length <= lineLength) {
        lines[lines.length - 1] += ' ' + rest.join('');
        rest = [];
      } else if (!used) {
        lines[lines.length - 1] = rest.splice(0, lineLength).join('');
      } else lines.push('');
    }
  }
  return lines.length > 2 ? [lines[0], [...lines[1]].slice(0, lineLength - 1).join('').trimEnd() + '…'] : lines;
}

/** The picture that stands for an attached file, as drawn by the desktop in `src/notes/file_icon.rs`. */
export function fileIcon(name) {
  const escape = text => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
  const [, stem = name, extension = ''] = name.match(/^(.+)\.([^.]{1,5})$/su) ?? [];
  const color = fileColors.find(([types]) => types.test(extension.toLowerCase()))?.[1] ?? '#59618a';
  const text = fileLabel(stem).map((line, i) => `<text x="48" y="${64 + 15 * i}" font-size="12" fill="#eceefb">${escape(line)}</text>`).join('');
  return `<svg xmlns="http://www.w3.org/2000/svg" width="96" height="86" viewBox="0 0 96 86" text-anchor="middle" font-family="Inter,'Segoe UI',system-ui,sans-serif">`
    + '<path d="M33 3h20l12 12v31a3 3 0 0 1-3 3H33a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3Z" fill="#eceefb"/><path d="M53 3v9a3 3 0 0 0 3 3h9Z" fill="#a2aac9"/>'
    + `<rect x="25" y="25" width="45" height="16" rx="3" fill="${color}"/><text x="47.5" y="37" font-size="11" font-weight="700" fill="#fff">${escape(extension.toUpperCase()) || 'FILE'}</text>${text}</svg>`;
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
    const name = match[3] ?? match[6];
    // A file that isn't a photo is shown as an icon. The file itself stays on the desktop.
    parts.push({ source: match[0], id: match[2] ?? match[5], alt: alt || 'Note photo', ...(name.endsWith('?icon') ? { file: fileName(name.slice(0, -5)) } : {}) });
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

// Loads the photo for each image with a `data-photo` ID, and draws an icon for each with a `data-file` name. Until then the image shows its description.
export function showPhotos(images) {
  const lifetime = new AbortController();
  const urls = new Set();
  const show = (image, blob) => {
    const url = URL.createObjectURL(blob);
    urls.add(url);
    image.src = url;
  };
  for (const image of images) if (image.dataset.file) show(image, new Blob([fileIcon(image.dataset.file)], { type: 'image/svg+xml' }));
  let refreshing = false;
  return {
    async refresh(workspace) {
      if (refreshing || !workspace || lifetime.signal.aborted) return;
      refreshing = true;
      try {
        const cache = await openCache(workspace);
        for (const image of images) {
          if (lifetime.signal.aborted) break;
          if (image.src) continue;
          const blob = await loadPhoto(image.dataset.photo, workspace, cache, lifetime.signal).catch(() => undefined);
          if (!blob || lifetime.signal.aborted) continue;
          show(image, blob);
        }
      } finally {
        refreshing = false;
      }
    },
    close() {
      lifetime.abort();
      for (const url of urls) URL.revokeObjectURL(url);
    },
  };
}

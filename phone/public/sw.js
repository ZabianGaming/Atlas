const CACHE = 'atlas-phone-shell-v24';
const SHELL = ['/', '/notes', '/calendar.mjs', '/dashboard.mjs', '/calendar-recurrence.mjs', '/pinned-dock.mjs', '/ui.mjs', '/views.mjs', '/hero.svg', '/notes.css', '/notes.mjs', '/note-photos.mjs', '/note-format.mjs', '/format-bar.mjs', '/vendor/marked.esm.js', '/vendor/turndown.js', '/vendor/turndown-plugin-gfm.js', '/storage.mjs', '/manifest.webmanifest', '/atlas.png', '/icons.svg', '/Inter-Variable.woff2'];

self.addEventListener('install', event => {
  event.waitUntil(caches.open(CACHE).then(cache => cache.addAll(SHELL.map(path => new Request(path, { cache: 'reload' })))));
});

self.addEventListener('activate', event => {
  event.waitUntil((async () => {
    for (const key of await caches.keys()) {
      if (key.startsWith('atlas-phone-shell-') && key !== CACHE) await caches.delete(key);
    }
    await self.clients.claim();
  })());
});

self.addEventListener('fetch', event => {
  const url = new URL(event.request.url);
  if (url.origin !== self.location.origin || event.request.method !== 'GET') return;
  let path = url.pathname;
  if (event.request.mode === 'navigate') {
    if (path === '/index.html') path = '/';
    if (path === '/notes.html' || path === '/notes/') path = '/notes';
    if (['/calendar', '/calendar.html', '/calendar/'].includes(path)) path = '/';
  }
  if (!SHELL.includes(path)) return;
  event.respondWith(caches.open(CACHE).then(async cache => await cache.match(path) ?? fetch(event.request)));
});

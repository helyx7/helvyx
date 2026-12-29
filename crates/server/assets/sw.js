// Helvyx service worker.
//
// Goal: the app shell opens offline and from the home screen. API responses
// are never cached — stale grades, dates or documents would be worse than an
// error. Bump CACHE when the shell changes, with PWA_CACHE_VERSION in dashboard.js (a test compares them).

const CACHE = 'helvyx-shell-v48';
const SHELL = [
  '/',
  '/app.css',
  '/app.js',
  '/fonts/gugi.woff2',
  '/fonts/figtree.woff2',
  '/fonts/syne.woff2',
  '/fonts/archivo.woff2',
  '/fonts/martianmono.woff2',
  '/art/retro-hero-noir.svg',
  '/art/retro-hero-blanc.svg',
  '/art/retro-small-noir.svg',
  '/art/retro-small-blanc.svg',
  '/art/chrome-h.webp',
  '/art/chrome-star.webp',
  '/art/chrome-0.webp',
  '/art/chrome-1.webp',
  '/art/chrome-2.webp',
  '/art/chrome-3.webp',
  '/art/chrome-4.webp',
  '/art/chrome-5.webp',
  '/art/chrome-6.webp',
  '/art/chrome-7.webp',
  '/art/chrome-8.webp',
  '/art/chrome-9.webp',
  '/manifest.webmanifest',
  '/icon-192.png',
  '/icon-512.png',
  '/icon-maskable-512.png',
  '/apple-touch-180.png',
  '/favicon.svg',
  '/favicon-32.png',
];

self.addEventListener('install', (event) => {
  // The browser drops a keepalive request that still waits on this worker when its page reloads, and a last decision
  // is lost. So /api/ skips the worker where the browser can (Chromium 123+); the app also re-sends what was lost.
  event.addRoutes?.({ condition: { urlPattern: '/api/*' }, source: 'network' });
  event.waitUntil(
    caches
      .open(CACHE)
      .then((cache) => cache.addAll(SHELL))
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) => Promise.all(keys.filter((k) => k !== CACHE).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  );
});

self.addEventListener('fetch', (event) => {
  const request = event.request;
  const url = new URL(request.url);

  if (request.method !== 'GET' || url.origin !== self.location.origin) return;
  if (url.pathname.startsWith('/api/') || url.pathname.startsWith('/cal/')) return;
  if (url.pathname === '/healthz') return;

  // Shell code is network first, so a deploy reaches an installed app without a cache-name bump.
  // Only ok responses are cached; a 5xx or an offline network falls back to the last good copy.
  if (url.pathname === '/app.js' || url.pathname === '/app.css') {
    event.respondWith(
      fetch(request)
        .then((response) => {
          if (!response.ok) return caches.match(request).then((cached) => cached || response);
          const copy = response.clone();
          caches.open(CACHE).then((cache) => cache.put(request, copy));
          return response;
        })
        .catch(() => caches.match(request).then((cached) => cached || Response.error())),
    );
    return;
  }

  if (request.mode === 'navigate') {
    event.respondWith(
      fetch(request)
        .then((response) => {
          if (!response.ok) {
            return caches.match('/').then((cached) => cached || response);
          }
          const copy = response.clone();
          caches.open(CACHE).then((cache) => cache.put('/', copy));
          return response;
        })
        .catch(() => caches.match('/').then((cached) => cached || Response.error())),
    );
    return;
  }

  event.respondWith(
    caches.match(request).then(
      (hit) =>
        hit ||
        fetch(request).then((response) => {
          if (response.ok) {
            const copy = response.clone();
            caches.open(CACHE).then((cache) => cache.put(request, copy));
          }
          return response;
        }),
    ),
  );
});

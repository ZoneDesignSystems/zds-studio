// Lets the engine use several processor cores. For that a page must say that it
// keeps apart from others, with two headers that GitHub Pages cannot send. This
// adds them to the page and its workers, and leaves all else to the browser.
// It stores nothing, so visitors always get the newest version.
addEventListener('install', () => skipWaiting());
addEventListener('activate', (event) => event.waitUntil(clients.claim()));
addEventListener('fetch', (event) => {
  const { request } = event;
  const page = request.mode === 'navigate' && new URL(request.url).pathname === new URL(registration.scope).pathname;
  if (!page && request.destination !== 'worker') return;
  event.respondWith(fetch(request).then((answer) => {
    if (answer.type === 'opaque' || answer.type === 'opaqueredirect') return answer;
    const headers = new Headers(answer.headers);
    headers.set('Cross-Origin-Opener-Policy', 'same-origin');
    headers.set('Cross-Origin-Embedder-Policy', 'require-corp');
    return new Response(answer.body, { status: answer.status, statusText: answer.statusText, headers });
  }));
});

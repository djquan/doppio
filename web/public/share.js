// Part of the service worker. The system hands over what a person shared as a form. A page cannot
// read that, so links go on in the address and files wait in a cache until the page took them.
const SHARED = 'doppio-shared';

self.addEventListener('fetch', (event) => {
  const { method, url } = event.request;
  if (method === 'POST' && new URL(url).pathname === '/share') event.respondWith(take(event.request));
});

async function take(request) {
  const to = new URL('/', self.location.origin);
  const form = await request.formData();
  for (const name of ['title', 'text', 'url']) if (form.get(name)) to.searchParams.set(name, form.get(name));
  const files = form.getAll('file').filter((file) => typeof file !== 'string' && file.size > 0);
  if (files.length) {
    to.search = '?files';
    await caches.delete(SHARED);
    try {
      const cache = await caches.open(SHARED);
      await Promise.all(files.map((file, i) => cache.put(`/shared/${i}`, new Response(file, { headers: { 'x-name': encodeURIComponent(file.name) } }))));
    } catch {
      await caches.delete(SHARED);
    }
  }
  return Response.redirect(to, 303);
}

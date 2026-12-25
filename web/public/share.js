// Part of the service worker. The system hands over what a person shared as a form. A page cannot
// read that, so links go on in the address and files wait in a cache until the page took them.
const SHARED = 'doppio-shared-';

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
    const id = `${Date.now()}-${crypto.randomUUID()}`;
    const name = SHARED + id;
    to.search = '';
    to.searchParams.set('files', id);
    try {
      await pruneAbandonedShares().catch(() => {});
      const cache = await caches.open(name);
      await Promise.all(files.map((file, i) => cache.put(`/shared/${i}`, new Response(file, { headers: { 'x-name': encodeURIComponent(file.name) } }))));
    } catch {
      await caches.delete(name).catch(() => {});
    }
  }
  return Response.redirect(to, 303);
}

// Closing the tab can bypass the dialog. Give shares a day to finish opening or reloading.
async function pruneAbandonedShares() {
  const before = Date.now() - 86_400_000;
  const old = (await caches.keys()).filter((name) => name.startsWith(SHARED) && Number.parseInt(name.slice(SHARED.length), 10) < before);
  if (!old.length) return;
  const tabs = await self.clients.matchAll({ type: 'window', includeUncontrolled: true });
  const open = new Set(tabs.map((tab) => SHARED + new URL(tab.url).searchParams.get('files')));
  await Promise.all(old.filter((name) => !open.has(name)).map((name) => caches.delete(name)));
}

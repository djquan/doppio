import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import { expect, signInThroughTheUi, test } from './support/test.ts';

test('the inbox count waits for the whole library on a first download', async ({ page, doppio }) => {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  for (const title of ['North', 'South', 'West']) {
    await api.put(`/documents/${uuidv7()}`, {
      url: `https://example.org/${title}`,
      html: `<article><h1>${title}</h1><p>From this morning.</p></article>`,
      title,
      at: Date.now(),
    });
  }

  // Use small pages so the real server can pause halfway through a small library.
  const halfway = Promise.withResolvers<void>();
  const resume = Promise.withResolvers<void>();
  await page.route('**/api/v1/sync?*', async (route) => {
    const url = new URL(route.request().url());
    url.searchParams.set('limit', '2');
    if (url.searchParams.get('cursor') !== '0') {
      halfway.resolve();
      await resume.promise;
    }
    await route.continue({ url: url.href });
  });
  await signInThroughTheUi(page, doppio, user.username);
  const inbox = page.getByRole('link', { name: /^Inbox\b/ });
  try {
    await halfway.promise;
    await expect(page.getByText('Loading your library.')).toBeVisible();
    // Give the debounced document queries time to reach the screen.
    await page.waitForTimeout(250);
    await expect(inbox).toHaveAccessibleName('Inbox');
  } finally {
    resume.resolve();
  }
  await expect(inbox).toHaveAccessibleName('Inbox 3 unseen');
  await expect(page.getByRole('link', { name: /\bWest\b/ })).toBeVisible();
});

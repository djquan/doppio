import type { Page } from '@playwright/test';
import type { RunningServer } from './support/server.ts';
import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import { expect, signInThroughTheUi, test } from './support/test.ts';

async function pauseFirstDownload(page: Page, doppio: RunningServer) {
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
    if (!page.isClosed()) await route.continue({ url: url.href });
  });
  await signInThroughTheUi(page, doppio, user.username);
  await halfway.promise;
  return resume.resolve;
}

test('the inbox count waits for the whole library on a first download', async ({ page, doppio }) => {
  const resume = await pauseFirstDownload(page, doppio);
  const inbox = page.getByRole('link', { name: /^Inbox\b/ });
  try {
    await expect(page.getByText('Loading your library.')).toBeVisible();
    // Give the debounced document queries time to reach the screen.
    await page.waitForTimeout(250);
    await expect(inbox).toHaveAccessibleName('Inbox');
  } finally {
    resume();
  }
  await expect(inbox).toHaveAccessibleName('Inbox 3 unseen');
  await expect(page.getByRole('link', { name: /\bWest\b/ })).toBeVisible();
});

test('another tab finishes the first download promptly when the first tab closes', async ({ page, context, doppio }) => {
  const resume = await pauseFirstDownload(page, doppio);
  const other = await context.newPage();
  try {
    await other.goto(doppio.url);
    await expect(other.getByText('Loading your library.')).toBeVisible();
    await expect(other.getByRole('link', { name: /^Inbox\b/ })).toHaveAccessibleName('Inbox');
    await page.close();
  } finally {
    resume();
  }
  await expect(other.getByRole('link', { name: 'Inbox 3 unseen' })).toBeVisible();
  await expect(other.getByRole('link', { name: /\bWest\b/ })).toBeVisible();
});

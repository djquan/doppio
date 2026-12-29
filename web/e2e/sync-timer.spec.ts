import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import { expect, signInThroughTheUi, test } from './support/test.ts';

test('a sync on focus covers the pending edit and the next edit still syncs on its own', async ({ page, doppio }) => {
  const owner = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, owner);
  const path = `/documents/${uuidv7()}`;
  const html = `<article><h1>One change</h1>${'<p>The morning train arrived just before sunrise.</p>'.repeat(25)}</article>`;
  await api.put(path, { url: 'https://example.org/morning', title: 'One change', html, at: Date.now() });
  await signInThroughTheUi(page, doppio, owner.username);
  const row = page.locator('.list .row');
  await expect(row).toContainText('One change');
  const mark = async (label: string) => {
    await row.getByRole('button', { name: 'More actions' }).click();
    await page.getByRole('dialog').getByRole('button', { name: label, exact: true }).click();
  };

  let edits = 0;
  let pulls = 0;
  page.on('request', (request) => {
    const url = new URL(request.url());
    if (url.pathname === '/api/v1/documents/seen') edits++;
    if (url.pathname === '/api/v1/sync' && edits) pulls++;
  });
  await page.evaluate(() => {
    const article = document.querySelector('.row.unseen')!;
    const observer = new MutationObserver(() => {
      if (article.classList.contains('unseen')) return;
      observer.disconnect();
      window.dispatchEvent(new Event('focus'));
    });
    observer.observe(article, { attributes: true, attributeFilter: ['class'] });
  });
  await mark('Mark as seen');
  await expect.poll(() => pulls).toBeGreaterThan(0);
  expect((await api.get(path)).seen).toBe(true);
  // Give the deferred sync enough time to run if the immediate one left it scheduled.
  await page.waitForTimeout(750);
  expect(pulls).toBe(1);
  await mark('Mark as unseen');
  await expect.poll(() => edits).toBe(2);
  await expect.poll(() => pulls).toBe(2);
  expect((await api.get(path)).seen).toBe(false);
});

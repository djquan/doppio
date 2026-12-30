import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import { expect, installApp, outboxCount, signInThroughTheUi, test } from './support/test.ts';

test('an offline editor survives a renderer crash before blur or pagehide', async ({ page, context, doppio }) => {
  const account = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, account);
  const id = uuidv7();
  const doc = uuidv7();
  const quote = 'The tide turned early.';
  const note = 'Return before sunset. 🌅';
  await api.put(`/documents/${doc}`, {
    title: 'A shore walk', url: 'https://example.test/shore', html: `<article><p>${quote}</p></article>`, at: Date.now(),
  });
  await api.put(`/highlights/${id}`, { document_id: doc, quote, at: Date.now() });
  await signInThroughTheUi(page, doppio, account.username);
  await installApp(page);
  const address = `${doppio.url}/#/read/${doc}`;
  await page.goto(address);
  await page.locator(`mark[data-hid="${id}"]`).first().click();
  await context.setOffline(true);
  const editor = page.getByRole('dialog', { name: 'Edit highlight' });
  const field = editor.getByLabel('Note');
  await field.fill(note);
  await expect(field).toBeFocused();
  const renderer = await context.newCDPSession(page);
  const crashed = page.waitForEvent('crash');
  void renderer.send('Page.crash').catch(() => {});
  await crashed;
  await page.close();

  const restarted = await context.newPage();
  await restarted.goto(address);
  await expect.poll(() => outboxCount(restarted, 'patchHighlight')).toBe(1);
  await restarted.locator(`mark[data-hid="${id}"]`).first().click();
  await expect(restarted.getByRole('dialog').getByLabel('Note')).toHaveValue(note);
  await context.setOffline(false);
  await restarted.evaluate(() => dispatchEvent(new Event('online')));
  await expect.poll(() => outboxCount(restarted)).toBe(0);
  const marks: { id: string; note: string }[] = (await api.get('/highlights')).highlights;
  expect(marks.map((mark) => [mark.id, mark.note])).toEqual([[id, note]]);
});

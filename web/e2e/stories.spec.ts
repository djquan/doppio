import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import { startOrigin } from './support/origin.ts';
import { bodiesStored, expect, installApp, signInThroughTheUi, test } from './support/test.ts';

test('matching headlines stay together offline with separate copies, group undo and reader navigation', async ({ page, context, doppio }) => {
  const origin = await startOrigin();
  const account = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, account);
  const title = 'How the new train service will change the north coast';
  const articles = [['Harbor', title], ['Times', 'The fisheries reopen'], ['Star', title]];
  const ids: string[] = [];
  try {
    for (const [i, [name, heading]] of articles.entries()) {
      const path = '/' + name + '.xml';
      const body = `<p>The report from ${name}.</p><p>${'The coast remains quiet just before the arrival of the train. '.repeat(18)}</p>`;
      origin.publishFeed(path, `<rss version="2.0"><channel><title>${name}</title><link>${origin.url}/</link>
        <item><title>${heading}</title><link>${origin.url}/${name}/1</link><guid>${name}-story</guid>
        <pubDate>Mon, 21 Dec 2026 ${12 - i}:00:00 GMT</pubDate><description><![CDATA[${body}]]></description></item>
      </channel></rss>`);
      const id = uuidv7();
      ids.push(id);
      await api.put('/subscriptions/' + id, { feed_url: origin.url + path });
    }
  } finally {
    await origin.stop();
  }
  await signInThroughTheUi(page, doppio, account.username);
  await page.goto(doppio.url + '/#/feed');
  const rows = page.getByRole('main').getByRole('listitem');
  await expect(rows).toHaveCount(3);
  await expect(rows.nth(0)).toContainText('Harbor');
  await expect(rows.nth(1)).toContainText('Star');
  await expect(rows.nth(1)).toContainText('2 of 2 feeds');
  await expect(rows.nth(2)).toContainText('Times');
  await installApp(page);
  await expect.poll(() => bodiesStored(page)).toBe(3);
  await context.setOffline(true);
  await page.reload();
  await rows.first().getByRole('button', { name: 'More actions' }).click();
  await page.getByRole('button', { name: 'Mark both matches as seen' }).click();
  await expect(rows).toHaveCount(1);
  await expect(rows.first()).toContainText('Times');
  await page.getByRole('button', { name: 'Undo' }).click();
  await expect(rows).toHaveCount(3);
  await expect(rows.nth(1)).toContainText('Star');
  await page.goto(doppio.url + '/#/feed/' + ids[0]);
  await expect(rows).toHaveCount(1);
  await expect(rows.first()).not.toContainText('2 feeds');
  await page.goto(doppio.url + '/#/feed');
  await expect(rows).toHaveCount(3);
  await rows.first().getByRole('link').click();
  await expect(page.locator('.body')).toContainText('The report from Harbor.');
  await page.reload();
  await expect(page.locator('.body')).toContainText('The report from Harbor.');
  await page.keyboard.press('j');
  await expect(page.locator('.body')).toContainText('The report from Star.');
  await page.keyboard.press('j');
  await expect(page.locator('.body')).toContainText('The report from Times.');
});

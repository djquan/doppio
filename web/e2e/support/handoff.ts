import { chromium, type Page } from '@playwright/test';
import { launchOptions } from '../../playwright.config.ts';
import { saveFiles, scan } from './files.ts';
import { bodiesStored, expect, installApp, outboxCount, signInThroughTheUi } from './test.ts';

const title = 'A long article';

async function moveTo(page: Page, paragraph: number) {
  const marker = page.locator('.body p').filter({ hasText: `Paragraph ${paragraph} of` });
  await marker.evaluate(async (p) => {
    await document.fonts.ready;
    scrollBy(0, p.getBoundingClientRect().top - innerHeight / 3 + 12);
  });
}

async function savedMove(page: Page, id: string, paragraph: number) {
  const saved = page.waitForResponse((r) => r.url().endsWith('/documents/' + id) && r.request().method() === 'PATCH'
    && !!r.request().postData()?.includes('"reading_position"') && r.ok());
  await Promise.all([moveTo(page, paragraph), saved]);
  await expect.poll(() => outboxCount(page)).toBe(0);
}

/** Desktop half of the opt-in Android handoff test. The Android test owns the temporary server. */
export async function desktopReader(url: string, password: string, readScan = false) {
  const browser = await chromium.launch(launchOptions);
  try {
    const page = await browser.newPage({ viewport: { width: 1366, height: 768 } });
    const errors: string[] = [];
    page.on('pageerror', (e) => errors.push(e.message));
    page.setDefaultTimeout(10_000);
    await signInThroughTheUi(page, { url }, 'dan', password);
    await installApp(page);
    if (readScan) {
      await saveFiles(page, scan(100));
      await page.getByRole('link', { name: /scan/ }).first().click();
      const third = page.getByLabel('Page 3 of 100', { exact: true });
      const saved = page.waitForResponse((r) => r.request().method() === 'PATCH' && !!r.request().postData()?.includes('"progress"') && r.ok());
      await third.evaluate((el) => scrollBy(0, el.getBoundingClientRect().top - 100));
      await saved;
      await page.goto(url + '/#/inbox');
      return {
        close: () => browser.close(),
        async resume() {
          const next = await browser.newPage({ viewport: { width: 1150, height: 710 } });
          next.on('pageerror', (e) => errors.push(e.message));
          await signInThroughTheUi(next, { url }, 'dan', password);
          await next.getByRole('link', { name: /scan/ }).first().click();
          await expect(next.getByLabel('Page 2 of 100', { exact: true })).toBeInViewport();
          await expect(next.getByLabel('Page 3 of 100', { exact: true })).not.toBeInViewport();
          expect(errors).toEqual([]);
        },
      };
    }
    await page.getByRole('link', { name: new RegExp(title) }).first().click();
    await page.waitForURL('**/#/read/*');
    const id = page.url().split('/').pop()!;
    await expect.poll(() => bodiesStored(page, id)).toBe(1);
    await savedMove(page, id, 42);
    await page.context().setOffline(true);
    await page.locator('.body mark').first().click();
    const editor = page.getByRole('dialog', { name: 'Edit highlight' });
    await editor.locator('textarea').fill('Written on desktop 🖋️');
    await editor.getByRole('button', { name: 'Done' }).click();
    await page.goto(url + '/#/review');
    await page.getByLabel('Show again').selectOption({ label: 'In 7 days' });
    await page.getByRole('button', { name: 'Finish', exact: true }).click();
    await expect(page.getByText(/Next scheduled review on/)).toBeVisible();
    await page.goto(url + '/#/search');
    await page.reload();
    await expect(page.getByRole('region', { name: 'Continue reading' })).toBeVisible();
    await expect.poll(() => outboxCount(page, 'patchHighlight')).toBe(2);
    expect(errors).toEqual([]);
    return {
      close: () => browser.close(),
      async resume() {
        await page.context().setOffline(false);
        await page.goto(url + '/#/highlights');
        await expect.poll(() => outboxCount(page)).toBe(0);
        const note = page.locator('li .note');
        await expect(note).toContainText('Written on the phone');
        await expect(note).toContainText('Written on desktop 🖋️');
        await page.goto(url + '/#/search');
        await page.context().setOffline(true);
        await page.reload();
        const resume = page.getByRole('region', { name: 'Continue reading' });
        await resume.getByRole('link', { name: new RegExp(title) }).click();
        const passage = page.locator('.body p').filter({ hasText: 'Paragraph 82 of' });
        await expect.poll(() => passage.evaluate(async (p) => {
          await document.fonts.ready;
          return Math.abs(p.getBoundingClientRect().top - innerHeight / 3);
        })).toBeLessThan(110);
        expect(await outboxCount(page)).toBe(0);
        await page.context().setOffline(false);
        await savedMove(page, id, 18);
        expect(errors).toEqual([]);
      },
    };
  } catch (error) {
    await browser.close();
    throw error;
  }
}

import { expect, signInThroughTheUi, test } from './support/test.ts';

test.skip(({ isMobile }) => !isMobile, 'only a phone has a notch');

test('in landscape the list and the reader keep clear of the notch on both sides', async ({ page, fx }) => {
  await page.setViewportSize({ width: 844, height: 390 });
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('Emulation.setSafeAreaInsetsOverride', { insets: { left: 59, right: 59, bottom: 21 } });
  await signInThroughTheUi(page, fx, 'dan');
  const link = page.getByRole('link', { name: 'The case for slow software that works offline' });
  expect((await link.boundingBox())!.x).toBeGreaterThanOrEqual(59);
  await link.click();
  await expect(page.locator('.body p').first()).toBeVisible();
  for (const part of ['.top > :first-child', '.top > :last-child', '.title h1', '.body p', '.bar > :first-child', '.bar > :last-child']) {
    const box = (await page.locator(part).first().boundingBox())!;
    expect(box.x, part).toBeGreaterThanOrEqual(59);
    expect(box.x + box.width, part).toBeLessThanOrEqual(844 - 59);
  }
});

import { mkdirSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { setupAdmin } from '../support/api.ts';
import { startExtension, type Popup } from '../support/extension.ts';
import { expect, test } from '../support/test.ts';

const out = `screenshots-review/${process.env.OUT ?? 'extension'}`;
const title = 'The quiet comeback of the moka pot';
const prose = '<p>A long paragraph about coffee, with a comma, that is long enough to be kept by the reader when it looks for prose.</p>'.repeat(5);

for (const scheme of ['light', 'dark'] as const)
  test(`the extension, ${scheme}`, async ({ doppio }) => {
    mkdirSync(out, { recursive: true });
    const site = createServer((req, res) => {
      const body = req.url === '/empty' ? '<canvas></canvas>' : `<article><h1>${title}</h1>${prose}</article>`;
      res.writeHead(200, { 'content-type': 'text/html' }).end(`<title>${title}</title>${body}`);
    });
    await new Promise<void>((ok) => site.listen(0, '127.0.0.1', ok));
    const at = `http://localhost:${(site.address() as AddressInfo).port}`;
    const who = await setupAdmin(doppio.url, doppio.setupToken);
    const ext = await startExtension(doppio.url);
    const shoot = async (popup: Popup, name: string, wait: string) => {
      await popup.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: scheme }] });
      await expect.poll(popup.text).toContain(wait);
      const { data } = await popup.call('Page.captureScreenshot', { format: 'png' });
      writeFileSync(`${out}/popup-${name}-${scheme}.png`, Buffer.from(data, 'base64'));
      await popup.close();
    };
    const page = await ext.context.newPage();
    await page.goto(at);
    await shoot(await ext.pressOn(page), 'connect', 'Connect to your Doppio');

    const options = await ext.context.newPage();
    await options.setViewportSize({ width: 900, height: 640 });
    await options.emulateMedia({ colorScheme: scheme });
    await options.goto(ext.options);
    await options.getByLabel('Address of your Doppio').fill(doppio.url);
    await options.getByLabel('API token').fill(who.token);
    await options.screenshot({ path: `${out}/options-connect-${scheme}.png` });
    await options.getByRole('button', { name: 'Connect' }).click();
    await expect(options.getByRole('heading', { name: 'Connected as dan' })).toBeVisible();
    await options.screenshot({ path: `${out}/options-connected-${scheme}.png` });
    await options.close();

    await shoot(await ext.pressOn(page), 'saved', 'Saved');
    await shoot(await ext.pressOn(page), 'again', 'Already in Doppio');
    await page.goto(`${at}/empty`);
    await shoot(await ext.pressOn(page), 'link', 'Only the link');
    await doppio.stop();
    await shoot(await ext.pressOn(page), 'unreachable', 'does not answer');
    await ext.stop();
    site.closeAllConnections();
    site.close();
  });

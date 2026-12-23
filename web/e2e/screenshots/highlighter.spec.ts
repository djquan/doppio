import { mkdirSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { setupAdmin } from '../support/api.ts';
import { connected, startExtension } from '../support/extension.ts';
import { highlighterOn } from '../support/highlighter.ts';
import { startLine } from '../support/line.ts';
import { expect, test } from '../support/test.ts';

const out = `screenshots-review/${process.env.OUT ?? 'highlighter'}`;
const title = 'The quiet comeback of the moka pot';
const article = `<article><h1>${title}</h1>
<p>For years it sat at the back of the cupboard, behind the machine with the <a href="#">capsules</a>, and waited. Now it is back on the stove, because it does one thing, makes a small amount of strong coffee, and never asks for an update.</p>
<p>The trick is to start with hot water and a low flame, and to take it off as soon as it starts to gurgle. What comes after that is bitter, and no amount of sugar will hide it.</p>
<p>A good one costs less than two bags of beans, and the only part that wears out is a rubber ring that every hardware shop still sells.</p></article>`;
/** A page that follows the browser into the dark, and one that knows nothing of it. */
const styles = { follows: 'color-scheme: light dark', ignores: 'background: #fff; color: #222' };

for (const scheme of ['light', 'dark'] as const)
  for (const [kind, style] of Object.entries(styles))
    test(`highlighting on a page that ${kind} the theme, ${scheme}`, async ({ doppio }) => {
      mkdirSync(out, { recursive: true });
      const site = createServer((_req, res) => void res.writeHead(200, { 'content-type': 'text/html' }).end(`<!doctype html><title>${title}</title><style>html { ${style} }</style><body style="max-width: 620px; margin: 40px auto; font: 19px/1.6 Georgia, serif">${article}`));
      await new Promise<void>((ok) => site.listen(0, '127.0.0.1', ok));
      const dan = await setupAdmin(doppio.url, doppio.setupToken);
      const line = await startLine(doppio.url);
      const ext = await startExtension(line.url);
      await connected(ext, line.url, dan);
      const page = await ext.context.newPage();
      await page.setViewportSize({ width: 900, height: 640 });
      await page.emulateMedia({ colorScheme: scheme });
      await page.goto(`http://localhost:${(site.address() as AddressInfo).port}`);
      const popup = await ext.pressOn(page);
      await expect.poll(popup.text).toContain('Select text on the page to highlight it.');
      await popup.close();
      const on = await highlighterOn(page);
      const shoot = async (name: string) => {
        await page.waitForTimeout(300);
        await page.screenshot({ path: `${out}/${name}-${kind}-${scheme}.png` });
      };
      for (const [ink, words] of [['yellow', 'behind the machine with the'], ['green', 'never asks for an update'], ['blue', 'as soon as it starts to gurgle']] as const) {
        await on.select(words);
        if (ink === 'green') await shoot('bar');
        await on.press('button', `Highlight ${ink}`);
      }
      await shoot('painted');
      await on.clickOn('never asks for an update');
      await on.press('textbox', 'Note');
      await page.keyboard.type('Unlike everything else in the kitchen');
      await shoot('editor');
      await page.emulateMedia({ forcedColors: 'active' });
      await shoot('forced-colors');
      await page.emulateMedia({ forcedColors: 'none' });
      await page.keyboard.press('Escape');
      line.state = 'down';
      await on.select('a rubber ring that every hardware shop');
      await on.press('button', 'Highlight pink');
      await on.see('button', 'Try again');
      await shoot('failure');
      await page.setViewportSize({ width: 320, height: 480 });
      await on.clickOn('rubber ring');
      await shoot('small');
      await ext.stop();
      await line.stop();
      site.closeAllConnections();
      site.close();
    });

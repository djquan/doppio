import { readFile } from 'node:fs/promises';
import type { Page } from '@playwright/test';
import { uuidv7 } from '../src/lib/uuid.ts';
import { authed, setupAdmin } from './support/api.ts';
import type { Fixture } from './support/fixture.ts';
import { expect, installApp, outboxCount, signInThroughTheUi, test } from './support/test.ts';

const row = (fx: Fixture) => [...fx.library.sim.highlights.values()][0]!;
const editor = (page: Page) => page.getByRole('dialog', { name: 'Edit highlight' });
const noteField = (page: Page) => editor(page).getByRole('textbox', { name: 'Note' });

/** Another device writes this note, and this one hears of it. */
async function changeElsewhere(page: Page, fx: Fixture, note: string) {
  const h = row(fx);
  h.value = { ...h.value, note };
  h.rev = ++fx.library.sim.rev;
  h.clocks.note = Date.now();
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect.poll(() => storedNote(page, h.value.id)).toBe(note);
}

const storedNote = (page: Page, id: string) =>
  page.evaluate(async (id) => {
    const { name } = (await indexedDB.databases()).find((d) => d.name!.startsWith('doppio-'))!;
    return new Promise<string>((ok) => {
      const open = indexedDB.open(name!);
      open.onsuccess = () => {
        const h = open.result.transaction('highlights').objectStore('highlights').get(id);
        h.onsuccess = () => (open.result.close(), ok(h.result?.note));
      };
    });
  }, id);

const heldDrafts = (page: Page) => page.evaluate(() => Object.keys(localStorage).filter((k) => k.startsWith('doppio.draft.')));
const notSaved = (page: Page) => page.getByRole('status').filter({ hasText: 'The note was not saved' });
const TOO_LONG = 'a'.repeat(20_001);

async function openEditor(page: Page, fx: Fixture, note = 'first thought') {
  const h = row(fx);
  h.value = { ...h.value, note };
  h.rev = ++fx.library.sim.rev;
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/#/read/${h.value.document_id}`);
  await page.locator(`mark[data-hid="${h.value.id}"]`).first().click();
  await expect(noteField(page)).toHaveValue(note);
}

test('closing the editor without typing keeps a newer note from another device', async ({ page, fx }) => {
  await openEditor(page, fx);
  await changeElsewhere(page, fx, 'a longer thought from the laptop');
  await expect(noteField(page)).toHaveValue('a longer thought from the laptop');
  await editor(page).getByRole('button', { name: 'Done' }).click();
  await expect(editor(page)).toHaveCount(0);
  await page.waitForTimeout(600);
  expect(row(fx).value.note).toBe('a longer thought from the laptop');
});

test('a note changed here and on another device keeps both texts and says so', async ({ page, fx }) => {
  await openEditor(page, fx);
  await noteField(page).fill('typed on the phone');
  await changeElsewhere(page, fx, 'typed on the laptop');
  await expect(noteField(page)).toHaveValue('typed on the phone');
  await editor(page).getByRole('button', { name: 'Done' }).click();
  await expect(page.getByRole('status').filter({ hasText: 'also changed on another device. Both texts are kept' })).toBeVisible();
  await expect.poll(() => row(fx).value.note).toBe('typed on the laptop\n\ntyped on the phone');
});

test('a half typed note survives a reload', async ({ page, fx }) => {
  await openEditor(page, fx);
  await noteField(page).fill('half typed');
  await page.reload();
  await expect.poll(() => row(fx).value.note).toBe('half typed');
});

test('a half typed note survives closing the tab', async ({ page, context, fx }) => {
  await openEditor(page, fx);
  await noteField(page).fill('typed and then closed');
  await page.close({ runBeforeUnload: true });
  const again = await context.newPage();
  await again.goto(fx.url);
  await expect.poll(() => row(fx).value.note).toBe('typed and then closed');
});

async function savedPassage(page: Page, doppio: { url: string; setupToken: string }) {
  const user = await setupAdmin(doppio.url, doppio.setupToken);
  const api = authed(doppio.url, user);
  const doc = uuidv7();
  const id = uuidv7();
  const quote = 'The river turned east.';
  await api.put(`/documents/${doc}`, {
    title: 'River walk', url: 'https://example.test/walk', html: `<article><p>${quote}</p></article>`, at: Date.now(),
  });
  await api.put(`/highlights/${id}`, { document_id: doc, quote, at: Date.now() });
  await signInThroughTheUi(page, doppio, user.username);
  await expect(page.getByRole('link', { name: /River walk/ }).first()).toBeVisible();
  return { api, id, user };
}

test('leaving a busy offline editor and reloading keeps the unsent note exactly once', async ({ page, context, doppio }) => {
  const { api, id } = await savedPassage(page, doppio);
  await installApp(page);
  await page.getByRole('link', { name: /River walk/ }).first().click();
  await page.locator(`mark[data-hid="${id}"]`).first().click();
  await context.setOffline(true);
  // Hold the next replica write behind a real transaction until navigation tears down this page.
  await page.evaluate(async () => {
    const { name } = (await indexedDB.databases()).find((d) => d.name?.startsWith('doppio-'))!;
    await new Promise<void>((resolve, reject) => {
      const open = indexedDB.open(name!);
      open.onerror = () => reject(open.error);
      open.onsuccess = () => {
        const tx = open.result.transaction('outbox', 'readwrite');
        const until = performance.now() + 15_000;
        function read() {
          tx.objectStore('outbox').count().onsuccess = () => {
            resolve();
            if (performance.now() < until) read();
          };
        }
        read();
        open.result.close();
      };
    });
  });
  const note = 'On the last train 🧭';
  await noteField(page).fill(note);
  await editor(page).getByRole('button', { name: 'Done' }).click();
  await page.goto(doppio.url + '/#/search');
  await expect(editor(page)).toHaveCount(0);
  await page.reload();
  await expect.poll(() => storedNote(page, id)).toBe(note);
  expect(await outboxCount(page, 'patchHighlight')).toBe(1);
  expect(await heldDrafts(page)).toEqual([]);
  await context.setOffline(false);
  await expect.poll(() => outboxCount(page)).toBe(0);
  const { highlights } = await api.get('/highlights');
  expect(highlights).toHaveLength(1);
  expect(highlights[0].note).toBe(note);
});

test('closing an unchanged editor in another tab cannot clear a waiting note', async ({ page, context, doppio }) => {
  const { id } = await savedPassage(page, doppio);
  const other = await context.newPage();
  await other.goto(doppio.url);
  for (const tab of [other, page]) {
    await tab.getByRole('link', { name: /River walk/ }).first().click();
    await tab.locator(`mark[data-hid="${id}"]`).first().click();
    await expect(noteField(tab)).toHaveValue('');
  }
  await noteField(page).fill(TOO_LONG);
  await page.goBack();
  await expect(notSaved(page)).toBeVisible();
  await editor(other).getByRole('button', { name: 'Done' }).click();
  await expect(editor(other)).toHaveCount(0);
  await page.goForward();
  await page.locator(`mark[data-hid="${id}"]`).first().click();
  expect((await noteField(page).inputValue()).length).toBe(TOO_LONG.length);
});

test('copying a rejected note preserves the draft that replaced it', async ({ page, context, doppio }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  const { api, id } = await savedPassage(page, doppio);
  const newer = 'revised ' + TOO_LONG;
  const copies = notSaved(page).getByRole('button', { name: 'Copy the note' });
  for (const [index, text] of [TOO_LONG, newer].entries()) {
    await page.getByRole('link', { name: /River walk/ }).first().click();
    await page.locator(`mark[data-hid="${id}"]`).first().click();
    await noteField(page).fill(text);
    await page.goBack();
    await expect(copies).toHaveCount(index + 1);
  }
  await copies.first().click();
  await expect.poll(() => page.evaluate(async () => (await navigator.clipboard.readText()).length)).toBe(TOO_LONG.length);
  await page.reload();
  await page.getByRole('link', { name: /River walk/ }).first().click();
  await page.locator(`mark[data-hid="${id}"]`).first().click();
  expect((await noteField(page).inputValue()).startsWith('revised ')).toBe(true);
  await noteField(page).fill('revised text');
  await editor(page).getByRole('button', { name: 'Done' }).click();
  await expect.poll(async () => (await api.get('/highlights')).highlights[0]?.note).toBe('revised text');
  expect(await heldDrafts(page)).toEqual([]);
});

test('a half typed note survives going back', async ({ page, fx }) => {
  await openEditor(page, fx);
  await noteField(page).fill('typed and then left');
  await page.goBack();
  await expect.poll(() => row(fx).value.note).toBe('typed and then left');
});

test('a full draft store warns while typing and still allows an ordinary note save', async ({ page, doppio }) => {
  const { api, id } = await savedPassage(page, doppio);
  await page.getByRole('link', { name: /River walk/ }).first().click();
  await page.locator(`mark[data-hid="${id}"]`).first().click();
  await noteField(page).fill('Before quota');
  await page.evaluate(() => {
    for (let size = 1 << 20, i = 0; size >= 1; ) {
      try {
        localStorage.setItem(`padding${i++}`, 'x'.repeat(size));
      } catch (e) {
        if (!(e instanceof DOMException && e.name === 'QuotaExceededError')) throw e;
        size >>= 1;
      }
    }
  });
  const latest = 'After quota, with more words than will fit into the remaining storage.';
  await noteField(page).fill(latest);
  await expect(editor(page).getByRole('alert')).toContainText('Copy your note before leaving');
  await editor(page).getByRole('button', { name: 'Done' }).click();
  await expect.poll(async () => (await api.get('/highlights')).highlights[0]?.note).toBe(latest);
  expect(await heldDrafts(page)).toEqual([]);
});

test('a damaged draft stays local and another waiting note still syncs', async ({ page, doppio }) => {
  const { api, id, user } = await savedPassage(page, doppio);
  await page.evaluate(({ userId, id, other }) => {
    const prefix = `doppio.draft.${userId}.`;
    localStorage.setItem(prefix + other, '{"to":"fragment"');
    localStorage.setItem(prefix + id, JSON.stringify({ id, from: '', to: 'A complete thought' }));
  }, { userId: user.id, id, other: uuidv7() });
  await page.reload();
  await expect(notSaved(page)).toContainText('could not read the draft');
  await expect.poll(() => heldDrafts(page)).toEqual([]);
  await expect.poll(async () => (await api.get('/highlights')).highlights.map((h: { note: string }) => h.note)).toEqual(['A complete thought']);
  await page.goto(doppio.url + '/#/settings/account');
  const ready = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Download recovered highlights' }).click();
  const result = JSON.parse(await readFile(await (await ready).path(), 'utf8'));
  expect(result).toEqual([{ title: '', quote: '', note: '{"to":"fragment"', color: 'yellow', tags: [] }]);
  await page.reload();
  await expect(page.getByText('You have 1 local copy on this device.')).toBeVisible();
});

test('a note typed during deletion on another device survives a reload without resurrecting the passage', async ({ page, doppio, context }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  const { api, id } = await savedPassage(page, doppio);
  await api.patch(`/highlights/${id}`, { at: Date.now(), color: 'pink', tags: ['water'] });
  await installApp(page);
  await page.getByRole('link', { name: /River walk/ }).first().click();
  await page.locator(`mark[data-hid="${id}"][data-ink="pink"]`).first().click();
  await noteField(page).fill('Bring a sketchbook 🖋️');
  await api.del(`/highlights/${id}`);
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(editor(page)).toHaveCount(0);
  expect(errors).toEqual([]);
  await expect(notSaved(page)).toContainText('Recovered highlights');
  await expect.poll(() => heldDrafts(page)).toEqual([]);
  await context.setOffline(true);
  await page.reload();
  await page.goto(doppio.url + '/#/settings/account');
  const ready = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Download recovered highlights' }).click();
  const result = JSON.parse(await readFile(await (await ready).path(), 'utf8'));
  expect(result).toEqual([{ title: 'River walk', quote: 'The river turned east.', note: 'Bring a sketchbook 🖋️', color: 'pink', tags: ['water'] }]);
  expect(await outboxCount(page)).toBe(0);
  expect((await api.get('/highlights')).highlights).toEqual([]);
  expect(errors).toEqual([]);
});

test('a note typed on a highlight that was deleted elsewhere can still be copied', async ({ page, context, fx }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  await openEditor(page, fx);
  await noteField(page).fill('too good to lose');
  const id = row(fx).value.id;
  fx.library.sim.highlights.delete(id);
  fx.library.sim.tombs.push({ rev: ++fx.library.sim.rev, kind: 'highlight', id });
  await page.evaluate(() => dispatchEvent(new Event('online')));
  await expect(editor(page)).toHaveCount(0);
  await page.getByRole('status').filter({ hasText: 'The note was not saved' }).getByRole('button', { name: 'Copy the note' }).click();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('too good to lose');
  await page.reload();
  await expect(page.locator('.body p').first()).toBeVisible();
  await expect(notSaved(page)).toHaveCount(0);
});

test('a note left behind for a highlight that is gone by the next start is offered once', async ({ page, fx }) => {
  await openEditor(page, fx);
  await noteField(page).fill(TOO_LONG);
  await page.goBack();
  await expect(notSaved(page)).toBeVisible();
  const [key] = await heldDrafts(page);
  await page.evaluate(
    ([key, gone]) => {
      const draft = JSON.parse(localStorage.getItem(key!)!);
      localStorage.setItem(key!.replace(draft.id, gone!), JSON.stringify({ ...draft, id: gone, to: 'for a deleted highlight' }));
      localStorage.removeItem(key!);
    },
    [key, '01900000-0000-7000-8000-00000000dead'],
  );
  await page.reload();
  await expect(notSaved(page)).toContainText('This highlight was deleted.');
  expect(await heldDrafts(page)).toEqual([]);
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await expect(notSaved(page)).toHaveCount(0);
});

test('a note that could not be saved is back when the editor opens again, and is forgotten once it is saved', async ({ page, fx }) => {
  await openEditor(page, fx);
  await noteField(page).fill(TOO_LONG);
  await page.goBack();
  await expect(notSaved(page)).toBeVisible();
  await page.goForward();
  await page.locator(`mark[data-hid="${row(fx).value.id}"]`).first().click();
  await expect(noteField(page)).toHaveValue(TOO_LONG);
  await noteField(page).fill('shorter');
  await editor(page).getByRole('button', { name: 'Done' }).click();
  await expect.poll(() => row(fx).value.note).toBe('shorter');
  expect(await heldDrafts(page)).toEqual([]);
  await changeElsewhere(page, fx, 'changed later');
  await page.reload();
  await expect(page.locator('.body p').first()).toBeVisible();
  await expect(notSaved(page)).toHaveCount(0);
  expect(row(fx).value.note).toBe('changed later');
});

test('notes left behind on two highlights are both kept', async ({ page, fx }) => {
  await openEditor(page, fx);
  const ids = [...fx.library.sim.highlights.values()].slice(0, 2).map((h) => h.value.id);
  for (const id of ids) {
    if (id !== ids[0]) await page.locator(`mark[data-hid="${id}"]`).first().click();
    await noteField(page).fill(TOO_LONG);
    await page.goBack();
    await expect(notSaved(page).last()).toBeVisible();
    await page.goForward();
  }
  for (const id of ids) {
    await page.locator(`mark[data-hid="${id}"]`).first().click();
    await expect(noteField(page)).toHaveValue(TOO_LONG);
    await noteField(page).fill(`fixed ${id}`);
    await editor(page).getByRole('button', { name: 'Done' }).click();
    await expect(editor(page)).toHaveCount(0);
  }
  await expect.poll(() => ids.map((id) => fx.library.sim.highlights.get(id)!.value.note)).toEqual(ids.map((id) => `fixed ${id}`));
});

test('two texts that are too long together can still be read and closed', async ({ page, fx }) => {
  await openEditor(page, fx, TOO_LONG);
  await expect(editor(page).getByRole('alert')).toHaveCount(0);
  await editor(page).getByRole('button', { name: 'Done' }).click();
  await expect(editor(page)).toHaveCount(0);
});

for (const discard of [false, true]) {
  test(`signing out in another window must ask before ${discard ? 'discarding' : 'keeping'} an active note`, async ({ page, context, doppio }) => {
    const { api, id, user } = await savedPassage(page, doppio);
    await page.getByRole('link', { name: /River walk/ }).first().click();
    await page.locator(`mark[data-hid="${id}"]`).first().click();
    await noteField(page).fill('in the middle of a');
    const other = await context.newPage();
    await other.goto(`${doppio.url}/#/settings/account`);
    await other.getByRole('button', { name: 'Sign out' }).click();
    await expect(other.getByText('1 change has not been sent yet.')).toBeVisible();
    expect((await api.get('/highlights')).highlights[0].note).toBe('');
    if (!discard) {
      await other.getByRole('button', { name: 'Stay signed in' }).click();
      await expect(noteField(page)).toHaveValue('in the middle of a');
      await editor(page).getByRole('button', { name: 'Done' }).click();
      await expect.poll(async () => (await api.get('/highlights')).highlights[0].note).toBe('in the middle of a');
    } else {
      await other.getByRole('button', { name: 'Discard and sign out' }).click();
      await expect(page.getByRole('heading', { name: 'Sign in' })).toBeVisible();
      await signInThroughTheUi(page, doppio, user.username);
      await expect(page.getByRole('link', { name: /River walk/ }).first()).toBeVisible();
      expect((await api.get('/highlights')).highlights[0].note).toBe('');
    }
    expect(await heldDrafts(page)).toEqual([]);
  });
}

test('Tab stays inside the editor, and Escape closes it and returns to the highlight', async ({ page, fx }) => {
  await openEditor(page, fx);
  for (let i = 0; i < 12; i++) {
    await page.keyboard.press('Tab');
    const outside = await page.evaluate(() => document.activeElement !== document.body && !document.activeElement!.closest('[role=dialog], dialog'));
    expect(outside, `after ${i + 1} tabs`).toBe(false);
  }
  await noteField(page).focus();
  await page.keyboard.press('Escape');
  await expect(editor(page)).toHaveCount(0);
  await expect(page.locator(`mark[data-hid="${row(fx).value.id}"]`).first()).toBeFocused();
});

test('single key shortcuts do nothing to the article behind the editor', async ({ page, fx }) => {
  await openEditor(page, fx);
  await editor(page).getByRole('radio', { checked: true }).focus();
  await page.keyboard.press('e');
  await page.waitForTimeout(500);
  await expect(editor(page)).toBeVisible();
  expect(fx.library.sim.documents.get(row(fx).value.document_id)!.value.location).not.toBe('archive');
});

test('the editor opens beside the words and does not cover them', async ({ page, fx, isMobile }) => {
  test.skip(isMobile, 'on a phone it is a sheet');
  await page.setViewportSize({ width: 1280, height: 720 });
  await openEditor(page, fx);
  const mark = page.locator(`mark[data-hid="${row(fx).value.id}"]`).first();
  for (const y of [120, 600]) {
    await editor(page).getByRole('button', { name: 'Done' }).click();
    await expect(editor(page)).toHaveCount(0);
    await mark.evaluate((el, to) => {
      document.querySelector<HTMLElement>('.page')!.style.paddingTop = '700px';
      scrollBy(0, el.getBoundingClientRect().top - to);
    }, y);
    await mark.click();
    const [words, box] = [(await mark.boundingBox())!, (await editor(page).boundingBox())!];
    expect(box.y >= words.y + words.height || box.y + box.height <= words.y, `at ${y}`).toBe(true);
    expect(Math.min(Math.abs(box.y - words.y - words.height), Math.abs(words.y - box.y - box.height))).toBeLessThan(20);
    expect(box.y).toBeGreaterThanOrEqual(0);
    expect(box.y + box.height).toBeLessThanOrEqual(720);
  }
});

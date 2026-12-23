import { authed, setupAdmin } from './support/api.ts';
import { expect, setupThroughTheUi, signInThroughTheUi, test } from './support/test.ts';

test('a note that is too long says so, stays, and is saved once it fits', async ({ page, fx }) => {
  const h = [...fx.library.sim.highlights.values()][0]!;
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/#/read/${h.value.document_id}`);
  await page.locator(`mark[data-hid="${h.value.id}"]`).first().click();
  const editor = page.getByRole('dialog', { name: 'Edit highlight' });
  const note = editor.getByRole('textbox', { name: 'Note' });
  await note.fill('a'.repeat(20_001));
  await expect(editor.getByRole('alert')).toHaveText('A note can have at most 20,000 characters. This one has 20,001.');
  await editor.getByRole('button', { name: 'Done' }).click();
  await expect(note).toHaveValue('a'.repeat(20_001));
  const fits = `${'a'.repeat(19_999)}\u{1F600}`;
  await note.fill(fits);
  await expect(editor.getByRole('alert')).toHaveCount(0);
  await note.press('Escape');
  await expect(editor).toHaveCount(0);
  await expect.poll(() => h.value.note).toBe(fits);
});

test('a tag that is too long says so and stays in the field', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await page.getByRole('link', { name: 'The case for slow software that works offline' }).click();
  await page.getByRole('button', { name: 'Add a tag' }).click();
  const tag = page.getByRole('combobox', { name: 'Add a tag' });
  await expect(tag).toBeFocused();
  await tag.fill('t'.repeat(65));
  await expect(page.getByRole('alert')).toHaveText('A tag can have at most 64 characters. This one has 65.');
  await tag.press('Enter');
  await expect(tag).toHaveValue('t'.repeat(65));
  expect(fx.library.sim.requests.filter((r) => r.startsWith('PATCH'))).toEqual([]);
});

test('an address with a password is stopped in the dialog', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.getByRole('button', { name: 'Save a link' }).first().click();
  const dialog = page.getByRole('dialog', { name: 'Save a link' });
  await dialog.getByLabel('Web address').fill('https://dan:secret@example.org/a');
  await dialog.getByRole('button', { name: 'Save to inbox' }).click();
  await expect(dialog.getByRole('alert')).toContainText('user name or password');
  await expect(dialog.getByLabel('Web address')).toHaveValue('https://dan:secret@example.org/a');
});

test('a shared page with a very long title is still saved', async ({ page, doppio }) => {
  const dan = authed(doppio.url, await setupAdmin(doppio.url, doppio.setupToken));
  await signInThroughTheUi(page, doppio, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${doppio.url}/?title=${'t'.repeat(600)}&url=${encodeURIComponent('https://example.org/long')}`);
  await page.getByRole('dialog', { name: 'Save a link' }).getByRole('button', { name: 'Save to inbox' }).click();
  await expect.poll(async () => (await dan.get('/documents')).documents.map((d: { url: string }) => d.url)).toEqual(['https://example.org/long']);
});

test('a feed name that is too long says so and stays in the field', async ({ page, fx }) => {
  await signInThroughTheUi(page, fx, 'dan');
  await expect(page.getByRole('heading', { name: 'Inbox' })).toBeVisible();
  await page.goto(`${fx.url}/#/settings/feeds`);
  await page.getByRole('button', { name: 'Edit The Long Pour' }).click();
  const name = page.getByLabel('Name');
  await name.fill('n'.repeat(201));
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(page.getByRole('alert')).toHaveText('A feed name can have at most 200 characters. This one has 201.');
  await expect(name).toHaveValue('n'.repeat(201));
  expect(fx.library.sim.requests.filter((r) => r.startsWith('PATCH'))).toEqual([]);
});

test('a page saved again after it was archived is back in the inbox', async ({ page, doppio }) => {
  await setupThroughTheUi(page, doppio);
  const url = 'https://example.org/twice';
  const save = async (address: string) => {
    await page.getByRole('button', { name: 'Save a link' }).first().click();
    await page.getByPlaceholder('https://').fill(address);
    await page.getByRole('button', { name: 'Save to inbox' }).click();
    await expect(page.getByText('Saved to your inbox.').last()).toBeVisible();
  };
  const onServer = () => page.evaluate(async () => (await (await fetch('/api/v1/documents')).json()).documents.map((d: { location: string }) => d.location));
  await save(url);
  await expect.poll(onServer).toEqual(['inbox']);
  await page.getByRole('listitem').filter({ hasText: url }).getByRole('button', { name: 'Archive' }).click();
  await expect.poll(onServer).toEqual(['archive']);
  await save(`${url}?utm_source=mail`);
  await expect.poll(onServer).toEqual(['inbox']);
});

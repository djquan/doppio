import { afterEach, beforeEach, expect, it } from 'vitest';
import { deleteDialog } from '../app/dialogs.ts';
import { app } from '../app/state.svelte.ts';
import { toasts } from '../app/toasts.ts';
import { forgetUndo } from '../app/undo.ts';
import { uuidv7 } from '../lib/uuid.ts';
import { closeReplica, openUserReplica, type Replica } from '../replica/replica.ts';
import { createMutations } from '../sync/mutations.ts';
import { applyServer } from '../sync/writes.ts';
import { makeDoc } from '../testing/factories.ts';
import { askToDelete, deleteArticle, markArticles, moveArticle } from './triage.ts';

function activate(r: Replica) {
  app.replica = r;
  app.mutations = createMutations(r, () => {});
}

let first: Replica;
let next: Replica;

beforeEach(async () => {
  first = await openUserReplica(uuidv7());
  next = await openUserReplica(uuidv7());
  activate(first);
});

function switchAccounts() {
  closeReplica(first);
  activate(next);
}

afterEach(() => {
  if (first.open) closeReplica(first);
  closeReplica(next);
  app.replica = app.mutations = null;
  deleteDialog.set(null);
  forgetUndo();
  toasts.set([]);
});

it('a delete confirmation cannot be reused by a later session', async () => {
  let confirmed = false;
  await askToDelete(makeDoc(), () => { confirmed = true; });
  const dialog = deleteDialog.get()!;
  switchAccounts();
  dialog.run();
  expect(confirmed).toBe(false);
});

it('a write finishing after sign out cannot offer the next person an undo', async () => {
  const document = makeDoc();
  await applyServer(first, [{ type: 'document', document }]);
  const saving = moveArticle(document, 'later');
  await Promise.resolve();
  switchAccounts();
  expect(await saving).toBe(false);
  expect(toasts.get()).toEqual([]);
});

it('a queued move, delete or seen change cannot run against the next account', async () => {
  const docs = [makeDoc(), makeDoc(), makeDoc()] as const;
  for (const r of [first, next]) await applyServer(r, docs.map((document) => ({ type: 'document', document })));
  const waiting = [moveArticle(docs[0], 'later'), markArticles([docs[1]], true, null), deleteArticle(docs[2])];
  switchAccounts();
  expect(await Promise.all(waiting)).toEqual([false, false, false]);
  expect(await next.db.count('outbox')).toBe(0);
  expect(await next.db.getAll('documents')).toEqual([...docs].sort((a, b) => a.id.localeCompare(b.id)));
  expect(toasts.get()).toEqual([]);
});

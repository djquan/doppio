// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it } from 'vitest';
import type { RecoveredHighlight } from '../lib/highlight.ts';
import { closeReplica, openUserReplica, type Replica } from '../replica/replica.ts';
import { draftOf, draftsOf, holdDraft, releaseDraft } from './drafts.ts';
import { coversSignOut, signOutWarning } from './signOut.ts';

let replica: Replica;
beforeEach(async () => {
  replica = await openUserReplica(crypto.randomUUID());
});

afterEach(() => {
  localStorage.clear();
  closeReplica(replica);
});

it('signing out covers completed sends but neither a revised nor a replacement request', async () => {
  const db = replica.db;
  const op = { type: 'deleteHighlight', id: 'h' } as const;
  const seq = await db.add('outbox', { op, rev: 0 });
  const warning = await signOutWarning(replica);
  expect(warning.pending).toBe(1);
  expect(coversSignOut(warning, await signOutWarning(replica))).toBe(true);
  await db.put('outbox', { seq, op, rev: 1 });
  expect(coversSignOut(warning, await signOutWarning(replica))).toBe(false);
  await db.delete('outbox', seq);
  expect(coversSignOut(warning, await signOutWarning(replica))).toBe(true);
  await db.add('outbox', { op, rev: 0 });
  expect(coversSignOut(warning, await signOutWarning(replica))).toBe(false);
});

it('an imported passage takes a new confirmation even if one other passage has gone', async () => {
  const db = replica.db;
  const copy: RecoveredHighlight = { title: 'A trip', quote: 'Rain', note: '', color: 'green', tags: [] };
  const key = await db.add('recovered', copy);
  const warning = await signOutWarning(replica);
  expect(warning.pending).toBe(0);
  expect(warning.recovered.size).toBe(1);
  await db.delete('recovered', key);
  await db.add('recovered', { ...copy, quote: 'Wind' });
  expect(coversSignOut(warning, await signOutWarning(replica))).toBe(false);
});

it('a draft is covered only in the same session and with the same starting note and text', async () => {
  const draft = { id: 'h', from: 'before', to: 'after' };
  holdDraft(replica.userId, draft);
  const warning = await signOutWarning(replica);
  expect(warning.pending).toBe(1);
  expect(coversSignOut(warning, await signOutWarning(replica))).toBe(true);
  for (const changed of [{ ...draft, from: 'earlier' }, { ...draft, to: 'later' }]) {
    holdDraft(replica.userId, changed);
    expect(coversSignOut(warning, await signOutWarning(replica))).toBe(false);
  }
  holdDraft(replica.userId, draft);
  closeReplica(replica);
  replica = await openUserReplica(replica.userId);
  expect(coversSignOut(warning, await signOutWarning(replica))).toBe(false);
});

it('two editors of the same note require confirmation of both revisions', async () => {
  const first = { id: 'h', writer: 'one', from: '', to: 'a' };
  const second = { ...first, writer: 'two', to: 'b' };
  holdDraft(replica.userId, first);
  holdDraft(replica.userId, second);
  const warning = await signOutWarning(replica);
  expect(warning.pending).toBe(2);
  expect(warning.drafts.size).toBe(2);
  holdDraft(replica.userId, { ...first, to: 'aa' });
  expect(coversSignOut(warning, await signOutWarning(replica))).toBe(false);
  for (const draft of warning.drafts.values()) releaseDraft(replica.userId, draft);
  expect(draftsOf(replica.userId)).toEqual([{ ...first, to: 'aa' }]);
});

it('a malformed draft cannot hide a good note or silently escape sign-out confirmation', async () => {
  const user = replica.userId;
  const key = `doppio.draft.${user}.h`;
  const good = { id: 'other', from: '', to: 'A real note' };
  holdDraft(user, good);
  for (const raw of ['{', '{"id":"other","from":"","to":"wrong highlight"}', 'null', '[]', '{"id":"h","to":3,"from":""}']) {
    localStorage.setItem(key, raw);
    const damaged = { id: 'h', damaged: raw };
    expect(draftOf(user, 'h')).toBeNull();
    expect(draftsOf(user)).toEqual(expect.arrayContaining([good, damaged]));
    const warning = await signOutWarning(replica);
    expect(warning.pending).toBe(2);
    localStorage.setItem(key, raw + '!');
    releaseDraft(user, damaged);
    expect(localStorage.getItem(key)).toBe(raw + '!');
    expect(coversSignOut(warning, await signOutWarning(replica))).toBe(false);
  }
});

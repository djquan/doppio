import type { HighlightColor, Anchor, Location } from '../api/types.ts';
import { badTags, clip, MAX, tooLong } from '../lib/limits.ts';
import { pageKey } from '../lib/page-key.ts';
import { tagPatch, type TagChange } from '../lib/tags.ts';
import { uuidv7 } from '../lib/uuid.ts';
import type { Replica } from '../replica/replica.ts';
import type { Op } from './ops.ts';
import { enqueue, enqueueNote, reviewPatch } from './writes.ts';

const SEEN_CHUNK = 1000;

/** The change was not made. The message is for the person. */
export class Refused extends Error {}

/** The highlight a note belongs to is not in the library any more. */
export class HighlightGone extends Refused {}

const accept = (problem: string) => {
  if (problem) throw new Refused(problem);
};

/** Each change resolves once it is stored on this device, and rejects if nothing was stored. */
export interface Mutations {
  /** A page that is already saved moves to the location too. */
  saveUrl(url: string, opts?: { title?: string; html?: string; location?: Location }): Promise<string>;
  /** Moving an article also marks it seen. */
  moveDocument(id: string, location: Location): Promise<void>;
  undoMove(id: string, was: { location: Location; seen?: boolean }): Promise<void>;
  setSeen(ids: string[], seen: boolean): Promise<void>;
  setProgress(id: string, progress: number): Promise<void>;
  setDocumentTags(id: string, change: TagChange): Promise<void>;
  deleteDocument(id: string): Promise<void>;
  createHighlight(input: {
    documentId: string;
    quote: string;
    anchor: Anchor | null;
    color: HighlightColor;
    note?: string;
  }): Promise<string>;
  editHighlight(id: string, patch: { color: HighlightColor } | TagChange): Promise<void>;
  /**
   * Replace the text the person started from. If another device changed the note since, the result
   * holds both texts. Returns the note as stored.
   */
  editNote(id: string, from: string, to: string): Promise<string>;
  /** The person looked at it in the review. */
  markReviewed(id: string): Promise<void>;
  deleteHighlight(id: string): Promise<void>;
  /** The feed names itself. A site's label for its feed is often just "Atom". */
  follow(feedUrl: string): Promise<string>;
  editSubscription(id: string, patch: { title?: string; folder?: string }): Promise<void>;
  unfollow(id: string): Promise<void>;
}

/** Every change a person makes goes through here: shown at once, queued in the same transaction. */
export function createMutations(r: Replica, afterWrite: () => void, now: () => number = Date.now): Mutations {
  const run = async (ops: Op[]) => {
    await enqueue(r, ops);
    afterWrite();
  };
  return {
    async saveUrl(url, opts = {}) {
      const id = uuidv7(now());
      const at = now();
      const title = opts.title && clip(opts.title, MAX.saveTitle);
      const location = opts.location ?? 'inbox';
      const ops: Op[] = [{ type: 'saveDocument', id, body: { url, at, title, html: opts.html, location } }];
      // The server leaves a page it already has where it is, so ask for the move as well.
      const page = pageKey(url);
      const had = (await r.db.getAll('documents')).find((d) => d.url && pageKey(d.url) === page);
      if (had && had.location !== location) ops.push({ type: 'patchDocument', id, body: { location, at } });
      await run(ops);
      return id;
    },
    moveDocument: (id, location) =>
      run([{ type: 'patchDocument', id, body: { location, seen: true, at: now() } }]),
    undoMove: (id, was) => run([{ type: 'patchDocument', id, body: { ...was, at: now() } }]),
    setSeen(ids, seen) {
      const at = now();
      const ops: Op[] = [];
      for (let i = 0; i < ids.length; i += SEEN_CHUNK) {
        ops.push({ type: 'markSeen', body: { ids: ids.slice(i, i + SEEN_CHUNK), seen, at } });
      }
      return run(ops);
    },
    setProgress: (id, progress) => run([{ type: 'patchDocument', id, body: { progress, at: now() } }]),
    async setDocumentTags(id, change) {
      accept(badTags(change.tags));
      await run([{ type: 'patchDocument', id, body: { ...tagPatch(change), at: now() } }]);
    },
    deleteDocument: (id) => run([{ type: 'deleteDocument', id }]),
    async createHighlight({ documentId, quote, anchor, color, note }) {
      accept(tooLong('quote', quote) || tooLong('note', note ?? ''));
      const id = uuidv7(now());
      await run([
        { type: 'putHighlight', id, body: { document_id: documentId, quote, anchor, color, note, at: now() } },
      ]);
      return id;
    },
    async editHighlight(id, patch) {
      if ('tags' in patch) accept(badTags(patch.tags));
      const change = 'tags' in patch ? tagPatch(patch) : patch;
      await run([{ type: 'patchHighlight', id, body: { ...change, at: now() } }]);
    },
    async editNote(id, from, to) {
      accept(tooLong('note', to));
      const stored = await enqueueNote(r, id, from, to, now());
      if (stored === undefined) throw new HighlightGone('This highlight was deleted.');
      afterWrite();
      return stored;
    },
    markReviewed: (id) => run([reviewPatch(id, now())]),
    deleteHighlight: (id) => run([{ type: 'deleteHighlight', id }]),
    async follow(feedUrl) {
      const id = uuidv7(now());
      await run([
        {
          type: 'putSubscription',
          id,
          at: now(),
          body: { feed_url: feedUrl },
        },
      ]);
      return id;
    },
    async editSubscription(id, patch) {
      accept(tooLong('feedName', patch.title ?? '') || tooLong('folder', patch.folder ?? ''));
      await run([{ type: 'patchSubscription', id, body: patch }]);
    },
    unfollow: (id) => run([{ type: 'deleteSubscription', id }]),
  };
}

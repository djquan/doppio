import type { HighlightColor, Anchor, Location } from '../api/types.ts';
import { badTags, clip, MAX, tooLong } from '../lib/limits.ts';
import { keepBoth } from '../lib/notes.ts';
import { pageKey } from '../lib/page-key.ts';
import { uuidv7 } from '../lib/uuid.ts';
import type { Replica } from '../replica/replica.ts';
import type { Op } from './ops.ts';
import { enqueue } from './writes.ts';

const SEEN_CHUNK = 1000;

/** The change was not made. The message is for the person. */
export class Refused extends Error {}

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
  setDocumentTags(id: string, tags: string[]): Promise<void>;
  deleteDocument(id: string): Promise<void>;
  createHighlight(input: {
    documentId: string;
    quote: string;
    anchor: Anchor | null;
    color: HighlightColor;
    note?: string;
  }): Promise<string>;
  editHighlight(id: string, patch: { note?: string; color?: HighlightColor; tags?: string[] }): Promise<void>;
  /**
   * Replace the text the person started from. If the stored note is neither that text nor the new
   * one, another device changed it, and the result holds both. Returns the note as stored.
   */
  editNote(id: string, from: string, to: string): Promise<string>;
  deleteHighlight(id: string): Promise<void>;
  /** The feed names itself. A site's label for its feed is often just "Atom". */
  follow(feedUrl: string): Promise<string>;
  editSubscription(id: string, patch: { title?: string; folder?: string }): Promise<void>;
  unfollow(id: string): Promise<void>;
}

/** Every change a person makes goes through here: shown at once, queued in the same transaction. */
export function createMutations(r: Replica, afterWrite: () => void, now: () => number = Date.now): Mutations {
  const run = async (ops: Op[]) => {
    await enqueue(r, ops, now());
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
      if (seen) {
        const ops: Op[] = [];
        for (let i = 0; i < ids.length; i += SEEN_CHUNK) {
          ops.push({ type: 'markSeen', body: { ids: ids.slice(i, i + SEEN_CHUNK), at } });
        }
        return run(ops);
      }
      return run(ids.map((id): Op => ({ type: 'patchDocument', id, body: { seen: false, at } })));
    },
    setProgress: (id, progress) => run([{ type: 'patchDocument', id, body: { progress, at: now() } }]),
    async setDocumentTags(id, tags) {
      accept(badTags(tags));
      await run([{ type: 'patchDocument', id, body: { tags, at: now() } }]);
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
      accept(tooLong('note', patch.note ?? '') || badTags(patch.tags ?? []));
      await run([{ type: 'patchHighlight', id, body: { ...patch, at: now() } }]);
    },
    async editNote(id, from, to) {
      const stored = await r.db.get('highlights', id);
      if (!stored) throw new Refused('This highlight was deleted.');
      const note = stored.note === from ? to : keepBoth(stored.note, to);
      accept(tooLong('note', note));
      if (note !== stored.note) await run([{ type: 'patchHighlight', id, body: { note, at: now() } }]);
      return note;
    },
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

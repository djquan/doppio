import type { HighlightColor, Anchor, Location } from '../api/types.ts';
import { uuidv7 } from '../lib/uuid.ts';
import type { Replica } from '../replica/replica.ts';
import type { Op } from './ops.ts';
import { enqueue } from './writes.ts';

const SEEN_CHUNK = 1000;

export interface Mutations {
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
  deleteHighlight(id: string): Promise<void>;
  follow(feedUrl: string, opts?: { title?: string; folder?: string }): Promise<string>;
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
      await run([
        {
          type: 'saveDocument',
          id,
          body: { url, at: now(), title: opts.title, html: opts.html, location: opts.location },
        },
      ]);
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
    setDocumentTags: (id, tags) => run([{ type: 'patchDocument', id, body: { tags, at: now() } }]),
    deleteDocument: (id) => run([{ type: 'deleteDocument', id }]),
    async createHighlight({ documentId, quote, anchor, color, note }) {
      const id = uuidv7(now());
      await run([
        { type: 'putHighlight', id, body: { document_id: documentId, quote, anchor, color, note, at: now() } },
      ]);
      return id;
    },
    editHighlight: (id, patch) => run([{ type: 'patchHighlight', id, body: { ...patch, at: now() } }]),
    deleteHighlight: (id) => run([{ type: 'deleteHighlight', id }]),
    async follow(feedUrl, opts = {}) {
      const id = uuidv7(now());
      await run([
        {
          type: 'putSubscription',
          id,
          at: now(),
          body: { feed_url: feedUrl, title: opts.title || undefined, folder: opts.folder || undefined },
        },
      ]);
      return id;
    },
    editSubscription: (id, patch) => run([{ type: 'patchSubscription', id, body: patch }]),
    unfollow: (id) => run([{ type: 'deleteSubscription', id }]),
  };
}

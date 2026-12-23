import type { Document, Location } from '../api/types.ts';
import { app } from '../app/session.svelte.ts';
import { inTurn, sayUndoable } from '../app/undo.ts';
import { plural } from '../lib/format.ts';
import { findDocument } from '../replica/queries.ts';
import type { Mutations } from '../sync/mutations.ts';
import { changeAndSay } from './change.ts';
import type { Queue } from './queue.svelte.ts';

const SAID: Record<Location, string> = { archive: 'Archived.', later: 'Saved for later.', inbox: 'Moved to inbox.', feed: 'Moved to feed.' };

/** Which of these are still as the change left them? Something newer, from anywhere, is not undone. */
async function untouched(docs: Document[], left: (d: Document, now: Document) => boolean): Promise<string[]> {
  const now = await Promise.all(docs.map((d) => findDocument(app.replica!.db, d.id)));
  return now.flatMap((n, i) => (n && left(docs[i]!, n) ? [n.id] : []));
}

const undoFor = async (ids: string[], write: (m: Mutations) => Promise<unknown>) =>
  ids.length === 0 ? 'changed' : (await changeAndSay(write)) ? 'done' : 'failed';

/** Both resolve to whether the change was stored on this device. */
export const moveArticle = (doc: Document, to: Location): Promise<boolean> => inTurn(() => move(doc, to));
/** Marked as seen, an article also leaves the list that kept it because it was opened there. */
export const markArticles = (docs: Document[], seen: boolean, queue: Queue | null): Promise<boolean> => inTurn(() => mark(docs, seen, queue));

async function move(doc: Document, to: Location): Promise<boolean> {
  const { id, location, seen } = doc;
  if (!(await changeAndSay((m) => m.moveDocument(id, to)))) return false;
  sayUndoable(SAID[to], async () => {
    const ids = await untouched([doc], (_, now) => now.location === to);
    return undoFor(ids, (m) => m.undoMove(ids[0]!, { location, seen }));
  });
  return true;
}

async function mark(docs: Document[], seen: boolean, queue: Queue | null): Promise<boolean> {
  const marked = docs.filter((d) => d.seen !== seen);
  if (!marked.length) return true;
  const all = marked.map((d) => d.id);
  if (!(await changeAndSay((m) => m.setSeen(all, seen)))) return false;
  const opened = queue?.opened;
  if (seen) queue?.release(docs.map((d) => d.id));
  const what = all.length === 1 ? 'Marked' : `Marked ${plural(all.length, 'item')}`;
  sayUndoable(`${what} as ${seen ? 'seen' : 'unseen'}.`, async () => {
    const ids = await untouched(marked, (was, now) => now.seen === seen && now.location === was.location);
    const result = await undoFor(ids, (m) => m.setSeen(ids, !seen));
    if (result === 'done' && queue && opened) queue.opened = new Set([...queue.opened, ...opened]);
    return result;
  });
  return true;
}

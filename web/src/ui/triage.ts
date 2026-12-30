import type { Document, Highlight, Location } from '../api/types.ts';
import { app } from '../app/state.svelte.ts';
import { deleteDialog } from '../app/dialogs.ts';
import { inTurn, sayFinal, sayUndoable } from '../app/undo.ts';
import { plural } from '../lib/format.ts';
import { fromKindle } from '../lib/highlight.ts';
import { findDocuments, highlightsOf } from '../replica/queries.ts';
import type { Replica } from '../replica/replica.ts';
import type { Mutations, SelectedArticle, SelectionEdit } from '../sync/mutations.ts';
import type { PinBatch } from '../sync/writes.ts';
import { change, changeAndSay, SIGNED_OUT } from './change.ts';
import type { Queue } from './queue.svelte.ts';

const SAID: Record<Location, string> = { archive: 'Archived.', later: 'Saved for later.', inbox: 'Moved to inbox.', feed: 'Moved to feed.' };

/** An earlier change can still be saving when another tab switches accounts. */
function inLibrary<T>(cancelled: T, work: (replica: Replica) => Promise<T>): Promise<T> {
  const replica = app.replica;
  return inTurn(async () => replica?.open && replica === app.replica ? work(replica) : cancelled);
}

/** Which of these are still as the change left them? Something newer, from anywhere, is not undone. */
async function untouched(replica: Replica, docs: Document[], left: (d: Document, now: Document) => boolean): Promise<string[]> {
  if (replica !== app.replica) return [];
  const now = await findDocuments(replica.db, docs.map((d) => d.id));
  return now.flatMap((n, i) => (n && left(docs[i]!, n) ? [n.id] : []));
}

const undoFor = async (replica: Replica, ids: string[], write: (m: Mutations) => Promise<unknown>) =>
  replica !== app.replica || ids.length === 0 ? 'changed' : (await changeAndSay(write)) ? 'done' : 'failed';

/** Both resolve to whether the change was stored on this device. */
export const moveArticle = (doc: Document, to: Location): Promise<boolean> => inLibrary(false, (r) => move(r, doc, to));
/** Marked as seen, an article also leaves the list that kept it because it was opened there. */
export const markArticles = (docs: Document[], seen: boolean, queue: Queue | null): Promise<boolean> => inLibrary(false, (r) => mark(r, docs, seen, queue));

/** Undo only the rows this action changed. A tag someone already had stays put. */
export function editArticles(docs: Document[], edit: SelectionEdit): Promise<string> {
  return inLibrary(SIGNED_OUT, async (replica) => {
    let changed: SelectedArticle[] = [];
    const problem = await change(async (m) => { changed = await m.editSelected(docs, edit); });
    if (replica !== app.replica) return SIGNED_OUT;
    if (problem) return problem;
    if (!changed.length) return edit.type === 'archive' ? 'These articles have moved.' : 'These articles already have that tag.';
    const what = plural(changed.length, 'article');
    sayUndoable(edit.type === 'archive' ? `Archived ${what}.` : `Tagged ${what}.`, async () => {
      if (replica !== app.replica) return 'changed';
      let undone = 0;
      const ok = await changeAndSay(async (m) => { undone = (await m.editSelected(changed, edit, true)).length; });
      return !ok ? 'failed' : undone ? 'done' : 'changed';
    });
    return '';
  });
}

export function pinArticles(docs: Document[]): Promise<string> {
  return inLibrary(SIGNED_OUT, async (replica) => {
    let result: PinBatch | undefined;
    const problem = await change(async (m) => { result = await m.pinSelected(docs.map((d) => d.id)); });
    if (replica !== app.replica) return SIGNED_OUT;
    const batch = result;
    if (!batch) return problem;
    if (!batch.added.length) return batch.unavailable ? 'No more articles with text to pin.' : 'These articles are already pinned.';
    let message = `Pinned ${plural(batch.added.length, 'article')} on this device.`;
    if (batch.waiting) message += ` Waiting for text on ${batch.waiting}.`;
    if (batch.unavailable) message += ` Skipped ${batch.unavailable} without text.`;
    sayUndoable(message, async () => {
      if (replica !== app.replica) return 'changed';
      let removed = 0;
      const ok = await changeAndSay(async (m) => { removed = await m.undoPins(batch); });
      return !ok ? 'failed' : removed ? 'done' : 'changed';
    });
    return '';
  });
}

export function deleteHighlight(id: string, message: string): Promise<string> {
  return inLibrary(SIGNED_OUT, async (replica) => {
    let removed: Highlight | undefined;
    const problem = await change(async (m) => { removed = await m.deleteHighlight(id); });
    if (replica !== app.replica) return SIGNED_OUT;
    if (problem) return problem;
    const mark = removed;
    if (mark?.source === 'doppio') {
      sayUndoable(message, async () => {
        if (replica !== app.replica) return 'changed';
        let restored = false;
        const ok = await changeAndSay(async (m) => { restored = await m.undoDeleteHighlight(mark); });
        return !ok ? 'failed' : restored ? 'done' : 'changed';
      });
    } else sayFinal(message);
    return '';
  });
}

/** Ask first, because nothing brings a deleted article back. `run` does it, and what the screen has to do around it. */
export async function askToDelete(doc: Document, run: () => void): Promise<void> {
  const replica = app.replica;
  if (!replica) return;
  const highlights = await highlightsOf(replica.db, doc.id);
  if (replica !== app.replica) return;
  deleteDialog.set({
    title: doc.title, highlights: highlights.length, fromKindle: fromKindle(doc),
    run: () => { if (replica === app.replica) run(); },
  });
}

export const deleteArticle = ({ id }: Document): Promise<boolean> =>
  inLibrary(false, async (replica) => {
    app.deleted = new Set([...app.deleted, id]);
    const ok = await changeAndSay((m) => m.deleteDocument(id));
    if (replica !== app.replica) return false;
    if (ok) {
      sayFinal('Deleted.');
      return true;
    }
    app.deleted = new Set([...app.deleted].filter((i) => i !== id));
    return false;
  });

async function move(replica: Replica, doc: Document, to: Location): Promise<boolean> {
  const { id, location, seen } = doc;
  if (!(await changeAndSay((m) => m.moveDocument(id, to))) || replica !== app.replica) return false;
  sayUndoable(SAID[to], async () => {
    const ids = await untouched(replica, [doc], (_, now) => now.location === to);
    return undoFor(replica, ids, (m) => m.undoMove(ids[0]!, { location, seen }));
  });
  return true;
}

async function mark(replica: Replica, docs: Document[], seen: boolean, queue: Queue | null): Promise<boolean> {
  const marked = docs.filter((d) => d.seen !== seen);
  if (!marked.length) return true;
  const all = marked.map((d) => d.id);
  if (!(await changeAndSay((m) => m.setSeen(all, seen))) || replica !== app.replica) return false;
  const opened = queue?.opened;
  if (seen) queue?.release(docs.map((d) => d.id));
  const what = all.length === 1 ? 'Marked' : `Marked ${plural(all.length, 'item')}`;
  sayUndoable(`${what} as ${seen ? 'seen' : 'unseen'}.`, async () => {
    const ids = await untouched(replica, marked, (was, now) => now.seen === seen && now.location === was.location);
    const result = await undoFor(replica, ids, (m) => m.setSeen(ids, !seen));
    if (result === 'done' && queue && opened) queue.opened = new Set([...queue.opened, ...opened]);
    return result;
  });
  return true;
}

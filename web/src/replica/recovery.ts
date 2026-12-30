import { COLORS, type Highlight } from '../api/types.ts';
import type { RecoveredHighlight } from '../lib/highlight.ts';
import { MAX, countChars } from '../lib/limits.ts';
import { RECOVERY_BYTES, RECOVERY_ENTRIES } from '../lib/recoveryParts.ts';
import type { Db } from './db.ts';

function text(value: unknown, max: number): value is string {
  return typeof value === 'string' && !/[\uD800-\uDFFF]/u.test(value) && countChars(value) <= max;
}

function valid(row: unknown): row is RecoveredHighlight {
  if (!row || typeof row !== 'object' || Object.keys(row).length !== 5) return false;
  const { title, quote, note, color, tags } = row as Partial<RecoveredHighlight>;
  // Notes merged across devices can be longer than one edit.
  return text(title, MAX.quote) && text(quote, MAX.quote) && text(note, 10 * MAX.note) &&
    (!!quote.trim() || (quote === '' && !!note.trim())) &&
    color !== undefined && COLORS.includes(color) && Array.isArray(tags) && tags.length <= MAX.tags &&
    tags.every((tag) => text(tag, MAX.tag) && tag.trim() === tag && !!tag) && new Set(tags).size === tags.length;
}

function identity({ title, quote, note, color, tags }: RecoveredHighlight): string {
  return JSON.stringify([title, quote, note, color, tags]);
}

/** Legacy drafts still have their note, even when the passage is no longer available. */
export async function recoverNote(db: Db, note: string, passage?: Pick<Highlight, 'document_id' | 'quote' | 'color' | 'tags'>): Promise<boolean> {
  const title = passage ? (await db.get('documents', passage.document_id))?.title ?? '' : '';
  const copy = { title, quote: passage?.quote ?? '', note, color: passage?.color ?? 'yellow', tags: passage?.tags ?? [] };
  if (!valid(copy)) return false;
  await keepRecovered(db, [copy]);
  return true;
}

export interface RecoveryFile {
  copies: RecoveredHighlight[];
  fromExtension: boolean;
}

// The extension deliberately leaves out page details. Never replay a pending deletion.
function extensionCopy(row: unknown): RecoveredHighlight | 'deletion' | undefined {
  if (!row || typeof row !== 'object') return;
  const fields = Object.keys(row).length;
  if (fields === 2 && 'remove' in row && row.remove === true && 'quote' in row && text(row.quote, MAX.quote) && row.quote.trim()) return 'deletion';
  if (fields !== 3 || 'title' in row || 'tags' in row) return;
  const copy = { ...row, title: '', tags: [] };
  if (valid(copy) && copy.quote) return copy;
}

export async function readRecoveryFile(file: Blob): Promise<RecoveryFile | { problem: string }> {
  if (file.size > RECOVERY_BYTES) return { problem: 'Choose a recovery file of 5 MiB or less.' };
  const problem = 'Choose a recovered highlights file or a pending changes file from the Chrome extension.';
  try {
    const rows: unknown = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(await file.arrayBuffer()));
    if (!Array.isArray(rows) || !rows.length) return { problem };
    if (rows.length > RECOVERY_ENTRIES) return { problem: 'Import up to 5,000 highlights at a time.' };
    const unique = new Map<string, RecoveredHighlight>();
    const fromExtension = !valid(rows[0]);
    for (const [index, row] of rows.entries()) {
      const copy = fromExtension ? extensionCopy(row) : valid(row) ? row : undefined;
      if (copy === 'deletion') continue;
      if (!copy) return { problem: `Check highlight ${index + 1} in the recovery file. Nothing was imported.` };
      unique.set(identity(copy), copy);
    }
    if (!unique.size) return { problem: 'This file contains only deletions. Nothing was imported.' };
    return { copies: [...unique.values()], fromExtension };
  } catch {
    return { problem };
  }
}

/** Two tabs can both confirm the same file. Keep only the missing copies, in one transaction. */
export async function keepRecovered(db: Db, copies: RecoveredHighlight[]): Promise<number> {
  const tx = db.transaction('recovered', 'readwrite');
  const add = async () => {
    const known = new Set((await tx.store.getAll()).map(identity));
    const writes: Promise<number>[] = [];
    for (const copy of copies) {
      const key = identity(copy);
      if (known.has(key)) continue;
      known.add(key);
      writes.push(tx.store.add(copy));
    }
    await Promise.all(writes);
    return writes.length;
  };
  const [count] = await Promise.all([add(), tx.done]);
  return count;
}

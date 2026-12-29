import { isFilter, type ArticleFilter } from '../lib/filters.ts';
import type { Db } from './db.ts';

const KEY = 'saved-article-filters';
interface SavedFilter { name: string; filter: ArticleFilter }

function parse(value: unknown): SavedFilter[] {
  return Array.isArray(value) ? value.filter((v) => v && typeof v.name === 'string' && isFilter(v.filter)) : [];
}

export async function savedFilters(db: Db): Promise<SavedFilter[]> {
  return parse(await db.get('meta', KEY));
}

/** Read and write together so saving a view in another tab cannot discard this one. */
export async function changeFilter(db: Db, name: string, filter: ArticleFilter | null): Promise<SavedFilter[] | null> {
  const tx = db.transaction('meta', 'readwrite');
  const current = parse(await tx.store.get(KEY));
  const remaining = current.filter((f) => f.name !== name);
  if (filter && remaining.length < current.length) return null;
  const next = filter ? [...remaining, { name, filter }] : remaining;
  await tx.store.put(next, KEY);
  await tx.done;
  return next;
}

import type { Document } from '../api/types.ts';
import { getMeta, RECENT_DOCUMENTS, type Db, type RecentDocuments } from './db.ts';
import { batches } from './queries.ts';

const revision = async (db: Db) => (await getMeta<RecentDocuments>(db, RECENT_DOCUMENTS))?.total;

/** One idle worker can keep a complete scan of article metadata. Never retain notes or bodies. */
export function searchDocuments() {
  let saved: { name: string; revision: number; rows: Document[][] } | undefined;
  return async function* (db: Db) {
    const before = await revision(db);
    if (saved && saved.name === db.name && saved.revision === before) {
      yield* saved.rows;
      return;
    }
    saved = undefined;
    let rows: Document[][] | undefined = before === undefined ? undefined : [];
    let room = 8_000_000;
    for await (const batch of batches(db, 'documents', () => true)) {
      yield batch;
      if (rows) {
        room -= JSON.stringify(batch).length;
        if (room < 0) rows = undefined;
        else rows.push(batch);
      }
    }
    // A full results page stops the generator early. Concurrent edits can land between batches.
    if (rows && before !== undefined && await revision(db) === before) {
      saved = { name: db.name, revision: before, rows };
    }
  };
}

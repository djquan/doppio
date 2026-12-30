import type { SearchScope } from '../api/types.ts';
import { dbNameFor, openExisting, VERSION } from './db.ts';
import { searchLocal } from './queries.ts';
import { searchDocuments } from './search-documents.ts';

const articles = searchDocuments();

export interface SearchRequest {
  userId: string;
  query: string;
  scope?: SearchScope;
}

async function search({ userId, query, scope }: SearchRequest) {
  const db = await openExisting(dbNameFor(userId));
  if (!db) return [];
  try {
    if (db.version !== VERSION) return [];
    return await searchLocal(db, query, scope, () => true, articles(db));
  } finally {
    db.close();
  }
}

self.onmessage = ({ data }: MessageEvent<SearchRequest | null>) => {
  if (!data) postMessage('ready');
  else void search(data).then((hits) => postMessage(hits), () => postMessage(null));
};

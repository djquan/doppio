import type { Document } from '../api/types.ts';
import { host } from '../lib/format.ts';
import { fromKindle } from '../lib/highlight.ts';
import type { Db } from './db.ts';

export interface Related {
  document: Document;
  reason: string;
}

const clean = (s?: string | null) => s?.trim().normalize().toLowerCase() ?? '';
const publication = (d: Document) => d.site_name?.trim() || host(d.url);

export async function relatedArticles(db: Db, source: Document, current = () => true): Promise<Related[]> {
  const tags = new Set(source.tags.map(clean));
  const author = clean(source.author);
  const site = clean(publication(source));
  if (!tags.size && !author && !site && !source.subscription_id) return [];

  const best: (Related & { score: number })[] = [];
  const tx = db.transaction(['contentInfo', 'documents']);
  const docs = tx.objectStore('documents');
  const ids = await tx.objectStore('contentInfo').getAllKeys();
  for (let i = 0; i < ids.length && current(); i += 128) {
    const page = ids.slice(i, i + 128).filter((id) => id !== source.id);
    for (const d of await Promise.all(page.map((id) => docs.get(id)))) {
      if (!d || fromKindle(d) || (d.kind === 'pdf' && !d.word_count)) continue;
      const shared = d.tags.filter((tag) => tags.has(clean(tag)));
      const writer = !!author && clean(d.author) === author;
      const feed = !!source.subscription_id && source.subscription_id === d.subscription_id;
      const sameSite = !!site && clean(publication(d)) === site;
      if (!shared.length && !writer && !feed && !sameSite) continue;
      const reason = shared.length ? `Tagged ${shared.join(', ')}` : writer ? `By ${d.author}` : feed ? 'Same feed' : publication(d);
      const score = shared.length * 4 + (writer ? 2 : 0) + (feed || sameSite ? 1 : 0);
      best.push({ document: d, reason, score });
    }
    best.sort((a, b) => b.score - a.score || b.document.sort_at - a.document.sort_at || indexedDB.cmp(b.document.id, a.document.id));
    best.length = Math.min(5, best.length);
  }
  return best;
}

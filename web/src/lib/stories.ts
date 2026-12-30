import type { Document } from '../api/types.ts';

const WINDOW = 48 * 60 * 60 * 1000;
const MIN_TITLE = 32;

// Unchanged rows retain their identity across list updates, including when another tab edits one.
const headlines = new WeakMap<Document, string>();

function headline(doc: Document): string {
  const known = headlines.get(doc);
  if (known !== undefined) return known;
  const title = doc.title.normalize('NFKC').trim().toLowerCase().replace(/\s+/gu, ' ');
  headlines.set(doc, title);
  return title;
}

export interface Story {
  number: number;
  articles: Document[];
}

/** Only group specific headlines from distinct feeds. Keep daily digests and newsletters separate. */
export function storiesById(rows: readonly Document[]): Map<string, Story> {
  const matches = new Map<string, Story>();
  const latest = new Map<string, { first: Document; sources?: Set<string>; articles?: Document[] }>();
  for (const doc of rows) {
    if (doc.source !== 'feed' || !doc.subscription_id || doc.title.length < MIN_TITLE) continue;
    const title = headline(doc);
    if (title.length < MIN_TITLE) continue;
    const group = latest.get(title);
    if (!group || Math.abs(group.first.sort_at - doc.sort_at) > WINDOW) {
      latest.set(title, { first: doc });
      continue;
    }
    if (doc.subscription_id === group.first.subscription_id || group.sources?.has(doc.subscription_id)) continue;
    if (!group.articles) {
      group.articles = [group.first];
      matches.set(group.first.id, { number: 1, articles: group.articles });
    }
    (group.sources ??= new Set()).add(doc.subscription_id);
    group.articles.push(doc);
    matches.set(doc.id, { number: group.articles.length, articles: group.articles });
  }
  return matches;
}

/** Freeze the order on entry so keyboard navigation and the reader follow the visible list. */
export function groupStories(rows: Document[]): Document[] {
  const matches = storiesById(rows);
  if (!matches.size) return rows;
  const result: Document[] = [];
  for (const doc of rows) {
    const story = matches.get(doc.id);
    if (!story) result.push(doc);
    else if (story.number === 1) for (const article of story.articles) result.push(article);
  }
  return result;
}

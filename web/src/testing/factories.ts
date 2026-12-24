import type { Document, Highlight } from '../api/types.ts';

let n = 0;

export function makeDoc(over: Partial<Document> = {}): Document {
  n += 1;
  return {
    id: `d${n}`,
    kind: 'article',
    source: 'feed',
    subscription_id: null,
    url: null,
    title: `Title ${n}`,
    author: null,
    site_name: null,
    image_url: null,
    excerpt: '',
    word_count: 100,
    published_at: null,
    content_id: 1,
    content_state: 'ready',
    location: 'inbox',
    seen: false,
    progress: 0,
    tags: [],
    sort_at: n,
    ...over,
  };
}

export function makeHighlight(over: Partial<Highlight> = {}): Highlight {
  n += 1;
  return {
    id: `h${n}`,
    document_id: 'd1',
    source: 'doppio',
    quote: 'quote',
    note: '',
    color: 'yellow',
    tags: [],
    anchor: null,
    position: null,
    highlighted_at: n,
    reviewed_at: null,
    ...over,
  };
}

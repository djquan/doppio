import type { Anchor, Document, Highlight } from '../api/types.ts';
import { same } from './same.ts';

export type RecoveredHighlight = Pick<Highlight, 'quote' | 'note' | 'color' | 'tags'> & { title: string };

export function alreadyInArticle(marks: Highlight[], copy: RecoveredHighlight): boolean {
  return marks.some((h) => h.quote === copy.quote && h.note === copy.note && h.color === copy.color && same(h.tags, copy.tags));
}

/** A Kindle book is known through its highlights and has no text here, unlike a book that was sent as a file. */
export const fromKindle = (d: Pick<Document, 'source'> | undefined): boolean => d?.source === 'kindle';

const placeOf = (h: Highlight) => h.anchor?.start ?? h.position ?? h.highlighted_at;

/** In the order of the text. The ids of a book's highlights go by their exact place, which the location is too coarse for. */
export const byPlace = (a: Highlight, b: Highlight): number => placeOf(a) - placeOf(b) || (a.id < b.id ? -1 : 1);

/** Where in the book, as a Kindle says it. */
export const locationOf = (h: Highlight): string => (h.source === 'kindle' && h.position != null ? `Location ${h.position.toLocaleString('en-US')}` : '');

/** To paste elsewhere. A note from a Kindle can stand without a quote. */
export const asText = (h: Pick<Highlight, 'quote' | 'note'>): string => [h.quote, h.note].filter(Boolean).join('\n\n');

/** A cut through a surrogate pair would make the whole highlight unreadable to the server. */
export function wholeContext({ prefix, suffix }: Pick<Anchor, 'prefix' | 'suffix'>) {
  return { prefix: prefix.replace(/^[\uDC00-\uDFFF]/, ''), suffix: suffix.replace(/[\uD800-\uDBFF]$/, '') };
}

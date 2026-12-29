import type { Document, Highlight, SearchHit, SnippetPart } from '../api/types.ts';

/** Scripts that put no space between words. Where a word begins there is not to be seen. */
const UNSPACED = ['Han', 'Hiragana', 'Katakana', 'Hangul', 'Thai', 'Lao', 'Khmer', 'Myanmar'].map((s) => `\\p{scx=${s}}`).join('');
/** What a word is made of. The invisible marks that end an emoji are no part of the word after it. */
const IN_WORD = '(?![\\ufe00-\\ufe0f\\u20e3])[\\p{L}\\p{N}\\p{M}]';
const LETTER = `(?![${UNSPACED}])${IN_WORD}`;
const words = new RegExp(`(?:${IN_WORD})+`, 'gu');
const startsUnspaced = new RegExp(`^[${UNSPACED}]`, 'u');

/** Finds a term at the start of a word, up to the end of that word, or anywhere in an unspaced script. */
const patternOf = (term: string) => (startsUnspaced.test(term) ? `${term}\\p{M}*` : `(?<!${LETTER})${term}(?:${LETTER})*`);

/** Without accents and capitals, as in the server's index. Every character keeps its place. */
function fold(text: string): string {
  const plain = (c: string) => {
    const base = c.normalize('NFD').replace(/[̀-ͯ]/g, '');
    return base.length === c.length ? base : c;
  };
  return text.replace(/[^\0-\x7f]/gu, plain).toLowerCase().replaceAll('ς', 'σ');
}

export function terms(q: string): string[] {
  // Match the server's limits before building regular expressions from pasted text.
  const result: string[] = [];
  for (const [word] of fold(q.normalize('NFC')).matchAll(words)) {
    const term = word.match(/^.{1,64}/u)?.[0];
    if (term && /[\p{L}\p{N}]/u.test(term)) result.push(term);
    if (result.length === 12) break;
  }
  return result;
}

/** A short run of text around the first match, split so matches can be styled. */
export function snippet(source: string, ts: string[], radius = 70): SnippetPart[] {
  const text = source.normalize('NFC');
  const marks = ts.length ? [...fold(text).matchAll(new RegExp(ts.map(patternOf).join('|'), 'gu'))] : [];
  const first = marks[0]?.index ?? 0;
  const firstEnd = first + (marks[0]?.[0].length ?? 0);
  let from = Math.max(0, first - radius);
  let to = Math.min(text.length, first + radius * 2);
  // Whole words, if there is a gap to cut at.
  if (from > 0) from += text.slice(from, first).search(/\s/) + 1;
  if (to < text.length) {
    const gap = text.lastIndexOf(' ', to);
    to = gap > firstEnd ? gap : Math.max(to, firstEnd);
  }
  const parts: SnippetPart[] = [];
  let last = from;
  for (const { index, 0: { length } } of marks) {
    if (index + length > to) break;
    if (index > last) parts.push({ text: text.slice(last, index), matched: false });
    parts.push({ text: text.slice(index, index + length), matched: true });
    last = index + length;
  }
  if (last < to) parts.push({ text: text.slice(last, to), matched: false });
  if (from > 0) parts.unshift({ text: '…', matched: false });
  if (to < text.length) parts.push({ text: '…', matched: false });
  return parts;
}

type Batches<T> = AsyncIterable<T[]> | Iterable<T[]>;

/** Read documents first, stopping as soon as the results are full. Keep only titles for highlight hits. */
export async function scanLocal(documents: Batches<Document>, highlights: Batches<Highlight>, q: string, limit = 40): Promise<SearchHit[]> {
  const ts = terms(q);
  if (!ts.length || limit <= 0) return [];
  const begins = ts.map((t) => new RegExp(patternOf(t), 'u'));
  const all = (s: string) => {
    const text = fold(s.normalize('NFC'));
    return begins.every((begin) => begin.test(text));
  };
  const titles = new Map<string, string>();
  const hits: SearchHit[] = [];
  for await (const rows of documents) {
    for (const d of rows) {
      titles.set(d.id, d.title);
      if (!all(`${d.title} ${d.excerpt} ${d.tags.join(' ')} ${d.site_name ?? ''} ${d.author ?? ''}`)) continue;
      const field = all(d.title) ? d.title : d.excerpt || d.title;
      hits.push({ type: 'document', document: d, snippet: snippet(field, ts) });
      if (hits.length >= limit) return hits;
    }
  }
  for await (const rows of highlights) {
    for (const h of rows) {
      if (!all(`${h.quote} ${h.note} ${h.tags.join(' ')}`)) continue;
      hits.push({
        type: 'highlight',
        highlight: h,
        document_title: titles.get(h.document_id) ?? '',
        snippet: snippet(all(h.quote) ? h.quote : h.note, ts),
      });
      if (hits.length >= limit) return hits;
    }
  }
  return hits;
}

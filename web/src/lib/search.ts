import type { Document, Highlight, SearchHit, SnippetPart } from '../api/types.ts';
import { articleText } from './article-text.ts';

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
export function fold(text: string): string {
  if (!/[^\0-\x7f]/.test(text)) return text.toLowerCase();
  const plain = (s: string) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '');
  const simple = plain(text).normalize('NFC');
  // A standalone combining mark still takes a position in the highlighted snippet.
  const sameLength = simple.length === text.length ? simple : text.replace(/[^\0-\x7f]/gu, (c) => {
    const base = plain(c);
    return base.length === c.length ? base : c;
  });
  return sameLength.toLowerCase().replaceAll('ς', 'σ');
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

function splitsPair(text: string, at: number): boolean {
  const code = text.charCodeAt(at);
  return at > 0 && code >= 0xdc00 && code <= 0xdfff;
}

/** A short run of text around the first match, split so matches can be styled. */
export function snippet(source: string, ts: string[], radius = 70): SnippetPart[] {
  const text = source.normalize('NFC');
  const marks = ts.length ? fold(text).matchAll(new RegExp(ts.map(patternOf).join('|'), 'gu')) : undefined;
  let match = marks?.next().value;
  const first = match?.index ?? 0;
  const firstEnd = first + (match?.[0].length ?? 0);
  let from = Math.max(0, first - radius);
  let to = Math.min(text.length, first + radius * 2);
  // Whole words, if there is a gap to cut at.
  if (from > 0) from += text.slice(from, first).search(/\s/) + 1;
  if (to < text.length) {
    const gap = text.lastIndexOf(' ', to);
    to = gap > firstEnd ? gap : Math.max(to, firstEnd);
  }
  if (splitsPair(text, from)) from--;
  if (splitsPair(text, to)) to++;
  const parts: SnippetPart[] = [];
  let last = from;
  while (match && match.index < to) {
    const { index, 0: { length } } = match;
    if (index + length > to) break;
    if (index > last) parts.push({ text: text.slice(last, index), matched: false });
    parts.push({ text: text.slice(index, index + length), matched: true });
    last = index + length;
    match = marks?.next().value;
  }
  if (last < to) parts.push({ text: text.slice(last, to), matched: false });
  if (from > 0) parts.unshift({ text: '…', matched: false });
  if (to < text.length) parts.push({ text: '…', matched: false });
  return parts;
}

type Batches<T> = AsyncIterable<T[]> | Iterable<T[]>;

type LocalHit = Extract<SearchHit, { type: 'document' }> | Omit<Extract<SearchHit, { type: 'highlight' }>, 'document_title'>;

const metadata = (d: Document) => `${d.title} ${d.excerpt} ${d.tags.join(' ')} ${d.site_name ?? ''} ${d.author ?? ''}`;

type Bodies = (skip: Set<string>) => AsyncIterable<{ document: Document; html: string }>;

/** Read documents first. Look up titles only after finding the matching highlights. */
export async function scanLocal(documents: Batches<Document>, highlights: Batches<Highlight>, q: string, limit = 40, bodies?: Bodies): Promise<LocalHit[]> {
  const ts = terms(q);
  if (!ts.length || limit <= 0) return [];
  const begins = ts.map((t) => new RegExp(patternOf(t), 'u'));
  const all = (s: string) => {
    const text = fold(s.normalize('NFC'));
    return begins.every((begin) => begin.test(text));
  };
  // Only score fields of actual hits. A tag alone can match without a word in the note.
  function preview(...fields: string[]) {
    let best = '';
    let score = 0;
    for (const field of fields) {
      if (!field) continue;
      const text = fold(field.normalize('NFC'));
      const found = begins.filter((begin) => begin.test(text)).length;
      if (found > score) {
        best = field;
        score = found;
      }
      if (score === begins.length) break;
    }
    return snippet(best, ts);
  }
  const hits: LocalHit[] = [];
  for await (const rows of documents) {
    for (const d of rows) {
      if (!all(metadata(d))) continue;
      hits.push({ type: 'document', document: d, snippet: preview(d.title, d.excerpt, d.tags.join(' '), d.site_name ?? '', d.author ?? '') });
      if (hits.length >= limit) return hits;
    }
  }
  for await (const rows of highlights) {
    for (const h of rows) {
      if (!all(`${h.quote} ${h.note} ${h.tags.join(' ')}`)) continue;
      hits.push({
        type: 'highlight',
        highlight: h,
        snippet: preview(h.quote, h.note, h.tags.join(' ')),
      });
      if (hits.length >= limit) return hits;
    }
  }
  if (bodies) {
    const found = new Set(hits.flatMap((h) => h.type === 'document' ? [h.document.id] : []));
    for await (const { document, html } of bodies(found)) {
      const fields = fold(metadata(document).normalize('NFC'));
      const missing = ts.filter((_, i) => !begins[i]!.test(fields));
      const parts = searchText(articleText(html), missing);
      if (parts) hits.push({ type: 'document', document, snippet: parts });
      if (hits.length >= limit) break;
    }
  }
  return hits;
}

/** Fold a book a piece at a time. Include the preceding character and enough overlap for a 64-code-point term. */
function searchText(source: string, missing: string[]): SnippetPart[] | undefined {
  const text = source.normalize('NFC');
  const needed = missing.map((term) => ({ term, pattern: new RegExp(patternOf(term), 'gu') }));
  let first: number | undefined;
  const size = 16384;
  for (let at = 0; at < text.length && needed.length; at += size) {
    const from = Math.max(0, at - 2);
    const section = fold(text.slice(from, at + size + 128));
    for (let i = needed.length - 1; i >= 0; i--) {
      const { term, pattern } = needed[i]!;
      if (!section.includes(term)) continue;
      pattern.lastIndex = at - from;
      const hit = pattern.exec(section);
      if (!hit) continue;
      first = Math.min(first ?? Infinity, from + hit.index);
      needed.splice(i, 1);
    }
  }
  if (needed.length || first === undefined) return;
  let from = Math.max(0, first - 96);
  let to = first + 240;
  if (splitsPair(text, from)) from--;
  if (splitsPair(text, to)) to++;
  const parts = snippet(text.slice(from, to), missing);
  if (from && parts[0]?.text !== '…') parts.unshift({ text: '…', matched: false });
  if (to < text.length && parts.at(-1)?.text !== '…') parts.push({ text: '…', matched: false });
  return parts;
}

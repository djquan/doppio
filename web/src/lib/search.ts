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
  return (fold(q.normalize('NFC')).match(words) ?? []).filter((t) => /[\p{L}\p{N}]/u.test(t));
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

/** The offline fallback: every word must be found in a title, excerpt or tag, or in a highlight's quote or note. */
export function scanLocal(docs: Document[], highlights: Highlight[], q: string, limit = 40): SearchHit[] {
  const ts = terms(q);
  if (ts.length === 0) return [];
  const begins = ts.map((t) => new RegExp(patternOf(t), 'u'));
  const all = (s: string) => {
    const text = fold(s.normalize('NFC'));
    return begins.every((begin) => begin.test(text));
  };
  const titles = new Map(docs.map((d) => [d.id, d.title]));
  const hits: SearchHit[] = [];
  for (const d of docs) {
    const hay = `${d.title} ${d.excerpt} ${d.tags.join(' ')} ${d.site_name ?? ''} ${d.author ?? ''}`;
    if (all(hay)) {
      const field = all(d.title) ? d.title : d.excerpt || d.title;
      hits.push({ type: 'document', document: d, snippet: snippet(field, ts) });
    }
  }
  for (const h of highlights) {
    if (all(`${h.quote} ${h.note} ${h.tags.join(' ')}`)) {
      hits.push({
        type: 'highlight',
        highlight: h,
        document_title: titles.get(h.document_id) ?? '',
        snippet: snippet(all(h.quote) ? h.quote : h.note, ts),
      });
    }
  }
  return hits.slice(0, limit);
}

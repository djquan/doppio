import type { Document, Highlight, SearchHit, SnippetPart } from '../api/types.ts';

export function terms(q: string): string[] {
  return q.toLowerCase().split(/\s+/).filter(Boolean);
}

/** A short run of text around the first match, split so matches can be styled. */
export function snippet(text: string, ts: string[], radius = 70): SnippetPart[] {
  const lower = text.toLowerCase();
  const first = ts.map((t) => lower.indexOf(t)).filter((i) => i >= 0).sort((a, b) => a - b)[0] ?? 0;
  const from = Math.max(0, first - radius);
  const to = Math.min(text.length, first + radius * 2);
  const slice = text.slice(from, to);
  const parts: SnippetPart[] = [];
  const re = new RegExp(`(${ts.map((t) => t.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|') || '$^'})`, 'gi');
  let last = 0;
  for (const m of slice.matchAll(re)) {
    if (m.index! > last) parts.push({ text: slice.slice(last, m.index), matched: false });
    parts.push({ text: m[0], matched: true });
    last = m.index! + m[0].length;
  }
  if (last < slice.length) parts.push({ text: slice.slice(last), matched: false });
  if (from > 0) parts.unshift({ text: '…', matched: false });
  if (to < text.length) parts.push({ text: '…', matched: false });
  return parts;
}

/** The offline fallback: every word must appear in a title, excerpt or tag, or in a highlight's quote or note. */
export function scanLocal(docs: Document[], highlights: Highlight[], q: string, limit = 40): SearchHit[] {
  const ts = terms(q);
  if (ts.length === 0) return [];
  const all = (s: string) => ts.every((t) => s.toLowerCase().includes(t));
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

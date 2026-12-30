import type { Document, Highlight } from '../api/types.ts';
import { urlIn } from './format.ts';
import { locationOf } from './highlight.ts';

export interface HighlightGroup {
  doc: Document | undefined;
  items: Highlight[];
}

function source(address: string | null | undefined): string | undefined {
  if (!address) return;
  try {
    const url = new URL(address);
    if (!url.username && !url.password && (url.protocol === 'https:' || url.protocol === 'http:')) return url.href;
  } catch {
    return;
  }
}

/** Article text and personal notes are literal text, even in a Markdown viewer that accepts HTML. */
function literal(value: string): string {
  return value.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
    .replace(/[\\`*_{}\[\]()#+!~|\-]/g, '\\$&').replace(/^([ \t]*\d+)\./gm, '$1\\.');
}

function lines(text: string, prefix: string): string {
  return literal(text).split(/\r\n?|\n/).map((line) => prefix + line).join('  \n');
}

export function exportHighlights(groups: HighlightGroup[], format: 'md' | 'json', links: boolean): Blob {
  const parts: string[] = [format === 'md' ? '# Doppio highlights\n' : '[\n'];
  for (const { doc, items } of groups) {
    // A page with no title often has its private address in the title field too.
    const title = doc?.title && !urlIn(doc.title) ? doc.title : 'Untitled';
    const author = doc?.author || undefined;
    const url = links ? source(doc?.url) : undefined;
    if (format === 'json') {
      const highlights = items.map(({ quote, note, tags, color, highlighted_at, position, source }) => ({
        quote, note, tags, color, highlighted_at, position, source,
      }));
      if (parts.length > 1) parts.push(',\n');
      parts.push(JSON.stringify({ title, author, url, highlights }, null, 2));
      continue;
    }
    parts.push('\n## ', literal(title.replace(/\s+/g, ' ')), '\n');
    if (author) parts.push('\n', literal(author.replace(/\s+/g, ' ')), '\n');
    if (url) parts.push('\n<', url, '>\n');
    for (const h of items) {
      const detail = [locationOf(h), ...h.tags].filter(Boolean);
      if (h.quote) parts.push('\n', lines(h.quote, '> '), '\n');
      if (h.note) parts.push('\n**Note**\n\n', lines(h.note, ''), '\n');
      if (detail.length) parts.push('\n', detail.map(literal).join(', '), '\n');
      parts.push('\n---\n');
    }
  }
  if (format === 'json') parts.push('\n]\n');
  return new Blob([parts.join('')], { type: format === 'json' ? 'application/json' : 'text/markdown;charset=utf-8' });
}

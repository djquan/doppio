import type { Anchor } from '../api/types.ts';
import type { Span } from './anchor.ts';

type Around = Pick<Anchor, 'start' | 'prefix' | 'suffix'>;
type Highlight = { quote: string; anchor?: Anchor | null };

/** The first index from 0 to `length` that passes. All after it must pass too. */
export function firstWhere(length: number, passes: (i: number) => boolean): number {
  let [low, high] = [0, length];
  while (low < high) {
    const middle = (low + high) >> 1;
    if (passes(middle)) high = middle;
    else low = middle + 1;
  }
  return low;
}

export const collapse = (text: string) => text.replace(/\s{2,}|[^\S ]/g, ' ');

/** Prefer more matching context, then the nearer occurrence, then the first one. */
function exact(text: string, quote: string, around?: Around | null, original?: (at: number) => number): Span | null {
  if (!quote) return null;
  let best = text.indexOf(quote);
  if (best < 0) return null;
  if (around) {
    const { start, prefix, suffix } = around;
    let most = -1;
    let nearest = Infinity;
    for (let i = best; i !== -1; i = text.indexOf(quote, i + 1)) {
      let before = 0;
      let after = 0;
      while (before < prefix.length && text[i - before - 1] === prefix[prefix.length - before - 1]) before++;
      while (after < suffix.length && text[i + quote.length + after] === suffix[after]) after++;
      const matched = before + after;
      if (matched < most) continue;
      const position = original ? original(i) : i;
      const distance = Math.abs(position - start);
      if (matched > most || distance < nearest) {
        best = i;
        most = matched;
        nearest = distance;
      }
      if (position >= start && matched === prefix.length + suffix.length) break;
    }
  }
  return { start: best, end: best + quote.length };
}

/** Match across changed whitespace, returning offsets into the original text. */
export function findCollapsedIn(text: string) {
  const flat = collapse(text);
  // Where each run ends in the shorter text and how many units were removed up to it.
  const ends: number[] = [];
  const cuts: number[] = [];
  if (flat.length !== text.length) {
    let cut = 0;
    for (const run of text.matchAll(/\s{2,}/g)) {
      ends.push(run.index - cut + 1);
      cut += run[0].length - 1;
      cuts.push(cut);
    }
  }
  const back = (at: number) => at + (cuts[firstWhere(ends.length, (i) => ends[i]! > at) - 1] ?? 0);
  return ({ quote, around }: { quote: string; around?: Around | null }): Span | null => {
    const context = around && { start: around.start, prefix: collapse(around.prefix), suffix: collapse(around.suffix) };
    const span = exact(flat, collapse(quote).trim(), context, ends.length ? back : undefined);
    return span && { start: back(span.start), end: back(span.end - 1) + 1 };
  };
}

/** Build the whitespace index only if a quote moved, and share it across the article. */
export function resolveIn(text: string, contentId: number) {
  let loose: ReturnType<typeof findCollapsedIn> | undefined;
  return ({ quote, anchor }: Highlight): Span | null => {
    if (!quote) return null;
    if (anchor?.content_id === contentId) {
      const { start, end } = anchor;
      if (Number.isInteger(start) && Number.isInteger(end) && start >= 0 && start < end && end <= text.length) {
        const at = text.slice(start, end);
        if (at === quote || collapse(at).trim() === collapse(quote).trim()) return { start, end };
      }
    }
    const hit = exact(text, quote, anchor);
    if (hit) return hit;
    // Avoid indexing a whole book when even the first word is missing.
    if (!loose) {
      const word = /\S+/.exec(quote)?.[0];
      if (!word || !text.includes(word)) return null;
    }
    loose ??= findCollapsedIn(text);
    return loose({ quote, around: anchor });
  };
}

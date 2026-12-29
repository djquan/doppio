import { firstWhere } from './quotes.ts';

const blocks = 'p, h1, h2, h3, h4, h5, h6, li, blockquote, figcaption, pre, td, th, div, section, dt, dd';

/** Index only while Find is open. Mark and link boundaries inside a word are invisible to the reader. */
export function indexArticle(body: HTMLElement) {
  const walker = document.createTreeWalker(body, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT);
  const runs: { node: Text; start: number }[] = [];
  const pieces: string[] = [];
  let length = 0;
  let block: Element | null = null;
  let lineBreak = false;
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (node instanceof Text && node.length) {
      const parent = node.parentElement?.closest(blocks) ?? null;
      if (lineBreak || parent !== block) {
        pieces.push(' ');
        length++;
      }
      lineBreak = false;
      block = parent;
      runs.push({ node, start: length });
      pieces.push(node.data);
      length += node.length;
    } else if (node instanceof HTMLBRElement || node instanceof HTMLHRElement) {
      lineBreak = true;
    }
  }

  const text = pieces.join('');
  const runAt = (offset: number) => runs[firstWhere(runs.length, (i) => runs[i]!.start > offset) - 1]!;
  return (query: string) => {
    const term = query.trim();
    const literal = term.replace(/[.*+?^${}()|[\]\\]/g, '\\$&').replace(/\s+/g, '\\s+');
    const pattern = new RegExp(literal, 'giu');
    // A common letter in a book can match millions of times. Keep a starting point per group.
    const stride = 128;
    const starts = [0];
    let count = 0;
    while (term && pattern.test(text)) {
      if (++count % stride === 0) starts.push(pattern.lastIndex);
    }
    return {
      count,
      range(index: number): Range | null {
        if (!Number.isInteger(index) || index < 0 || index >= count) return null;
        pattern.lastIndex = starts[Math.floor(index / stride)]!;
        for (let n = index % stride; n > 0; n--) pattern.test(text);
        const hit = pattern.exec(text)!;
        const start = hit.index;
        const end = pattern.lastIndex;
        const from = runAt(start);
        const to = runAt(end - 1);
        const range = document.createRange();
        range.setStart(from.node, start - from.start);
        range.setEnd(to.node, end - to.start);
        return range;
      },
    };
  };
}

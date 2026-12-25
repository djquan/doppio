import { textNodesOf } from './anchor.ts';

export interface Heading {
  text: string;
  /** Where it starts in the text of the body. */
  start: number;
  /** 0 for the highest kind of heading that this body has. */
  depth: number;
}

const HEADINGS = 'h1, h2, h3, h4';

/** The headings of a body, for a list of contents. None when there are too few to choose from. */
export function headingsOf(container: Element): Heading[] {
  if (container.querySelectorAll(HEADINGS).length < 3) return [];
  const found: { el: Element; text: string; start: number }[] = [];
  let at = 0;
  for (const node of textNodesOf(container)) {
    const el = node.parentElement?.closest(HEADINGS);
    const text = el?.textContent?.replace(/\s+/g, ' ').trim();
    if (el && text && found.at(-1)?.el !== el && container.contains(el)) found.push({ el, text, start: at });
    at += node.data.length;
  }
  if (found.length < 3) return [];
  const level = (el: Element) => Number(el.tagName[1]);
  const levels = [...new Set(found.map((h) => level(h.el)))].sort((a, b) => a - b);
  return found.map(({ el, text, start }) => ({ text, start, depth: levels.indexOf(level(el)) }));
}

/** The heading that a position in the text belongs to, or -1 above the first one. */
export const headingAt = (headings: Heading[], offset: number): number => headings.findLastIndex((h) => h.start <= offset);

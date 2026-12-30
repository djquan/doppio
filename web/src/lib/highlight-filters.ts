import type { Highlight, HighlightColor } from '../api/types.ts';
import { dates } from './filters.ts';
import { fold } from './search.ts';

export interface HighlightFilter {
  tag?: string;
  words?: string;
  publication?: string;
  color?: HighlightColor;
  date?: Exclude<keyof typeof dates, ''>;
}

export function describeHighlights(filter: HighlightFilter): string {
  return [filter.words, filter.publication, filter.color, filter.date && dates[filter.date]].filter(Boolean).join(' · ');
}

export const normalized = (text: string) => fold(text.normalize('NFC'));

export function matchesHighlight(filter: HighlightFilter, start: number) {
  const words = normalized(filter.words ?? '').split(/\s+/).filter(Boolean);
  const date = new Date(start);
  if (filter.date) date.setDate(date.getDate() + 1 - { week: 7, month: 30, year: 365 }[filter.date]);
  const since = date.getTime();
  return (h: Highlight) => {
    if (filter.tag && !h.tags.includes(filter.tag)) return false;
    if (filter.color && h.color !== filter.color) return false;
    if (filter.date && h.highlighted_at < since) return false;
    if (!words.length) return true;
    const text = normalized([h.quote, h.note, ...h.tags].join(' '));
    return words.every((word) => text.includes(word));
  };
}

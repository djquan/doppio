import type { Document } from '../api/types.ts';
import { readingMinutes, siteOf } from './format.ts';
import { fold } from './search.ts';

export const types = { '': 'Any type', article: 'Articles', pdf: 'PDFs', book: 'Books' };
export const durations = { '': 'Any length', short: 'Up to 5 minutes', medium: '6 to 15 minutes', long: 'Over 15 minutes' };
export const dates = { '': 'Any date', week: 'Last 7 days', month: 'Last 30 days', year: 'Last 365 days' };
export interface ArticleFilter {
  words: string;
  publication: string;
  kind: keyof typeof types;
  duration: keyof typeof durations;
  date: keyof typeof dates;
  unfinished: boolean;
  downloaded?: boolean;
}

export const emptyFilter: ArticleFilter = { words: '', publication: '', kind: '', duration: '', date: '', unfinished: false };
/** A page or an exact passage can be meaningful even in the first percent of a long read. */
export function inProgress(doc: Document): boolean {
  if (doc.kind !== 'article') return doc.progress > 0 && doc.progress < 1;
  return doc.progress > 0 && doc.progress < 0.97 && (doc.progress > 0.02 || doc.reading_position != null);
}

export function isFilter(value: unknown): value is ArticleFilter {
  if (!value || typeof value !== 'object') return false;
  const fields = value as Partial<ArticleFilter>;
  return typeof fields.words === 'string' && typeof fields.publication === 'string' &&
    typeof fields.kind === 'string' && Object.hasOwn(types, fields.kind) &&
    typeof fields.duration === 'string' && Object.hasOwn(durations, fields.duration) &&
    typeof fields.date === 'string' && Object.hasOwn(dates, fields.date) &&
    typeof fields.unfinished === 'boolean' &&
    (fields.downloaded === undefined || typeof fields.downloaded === 'boolean');
}

export function describeFilter(f: ArticleFilter): string {
  return [f.words.trim(), f.publication.trim(), f.kind && types[f.kind], f.duration && durations[f.duration],
    f.date && dates[f.date], f.unfinished && 'In progress', f.downloaded && 'Downloaded text'].filter(Boolean).join(' · ');
}

const normalize = (text: string) => fold(text.normalize('NFC'));

/** Compile once per view. Reading position and relative dates stay consistent across the list and its reader. */
export function matchesFilter(f: ArticleFilter, now = Date.now()) {
  const words = normalize(f.words).split(/\s+/).filter(Boolean);
  const publication = normalize(f.publication.trim());
  const since = f.date ? now - { week: 7, month: 30, year: 365 }[f.date] * 86_400_000 : null;
  return (d: Document, downloads?: ReadonlyMap<string, number>) => {
    if (f.downloaded && (downloads?.get(d.id) !== d.content_id || (d.kind === 'pdf' && !d.word_count))) return false;
    if (f.kind && d.kind !== f.kind) return false;
    if (f.unfinished && !inProgress(d)) return false;
    if (since !== null && (d.published_at ?? d.sort_at) < since) return false;
    if (f.duration) {
      const minutes = readingMinutes(d.word_count);
      if (!minutes || f.duration !== (minutes <= 5 ? 'short' : minutes <= 15 ? 'medium' : 'long')) return false;
    }
    if (publication && !normalize(siteOf(d)).includes(publication)) return false;
    if (!words.length) return true;
    const text = normalize([d.title, d.author, d.excerpt, ...d.tags].join(' '));
    return words.every((word) => text.includes(word));
  };
}

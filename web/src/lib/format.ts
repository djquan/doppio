export function host(url: string | null | undefined): string {
  if (!url) return '';
  try {
    return new URL(url).hostname.replace(/^www\./, '');
  } catch {
    return '';
  }
}

/** Where a document comes from, or what it is when a person sent the file. */
export const siteOf = (d: { site_name?: string | null; url?: string | null; kind?: string }): string =>
  d.site_name || host(d.url) || ({ pdf: 'PDF', book: 'Book' }[d.kind ?? ''] ?? '');

export function progressLabel(progress: number): string {
  if (progress > 0 && progress < 0.01) return '<1% read';
  if (progress > 0.99 && progress < 1) return '>99% read';
  return Math.round(progress * 100) + '% read';
}

const MIN = 60_000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;
/** From here on an age is shown as a date. */
const DATED = 30 * DAY;

/** Short, plain age: "now", "5 min", "3 h", "2 d", then a date. */
export function age(ms: number, now: number = Date.now()): string {
  const d = Math.max(0, now - ms);
  if (d < MIN) return 'now';
  if (d < HOUR) return `${Math.floor(d / MIN)} min`;
  if (d < DAY) return `${Math.floor(d / HOUR)} h`;
  if (d < DATED) return `${Math.floor(d / DAY)} d`;
  return new Date(ms).toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: now - ms > 300 * DAY ? 'numeric' : undefined });
}

/** An age for a sentence: "just now", "3 h ago", or the date. */
export function ago(ms: number, now: number = Date.now()): string {
  if (now - ms < MIN) return 'just now';
  return now - ms < DATED ? `${age(ms, now)} ago` : age(ms, now);
}

export const readingMinutes = (words: number): number => words ? Math.max(1, Math.round(words / 230)) : 0;

export function readingTime(words: number): string {
  if (!words) return '';
  const m = readingMinutes(words);
  return m < 100 ? `${m} min read` : `${Math.round(m / 60)} h read`;
}

export function fullDate(ms: number): string {
  return new Date(ms).toLocaleDateString(undefined, { year: 'numeric', month: 'long', day: 'numeric' });
}

export function plural(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** Pull a web address out of pasted text, or null. */
export function urlIn(text: string): string | null {
  const m = text.trim().match(/^https?:\/\/\S+$/i);
  return m ? m[0] : null;
}

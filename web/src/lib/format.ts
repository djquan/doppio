export function host(url: string | null | undefined): string {
  if (!url) return '';
  try {
    return new URL(url).hostname.replace(/^www\./, '');
  } catch {
    return '';
  }
}

const MIN = 60_000;
const HOUR = 60 * MIN;
const DAY = 24 * HOUR;

/** Short, plain age: "now", "5 min", "3 h", "2 d", then a date. */
export function age(ms: number, now: number = Date.now()): string {
  const d = Math.max(0, now - ms);
  if (d < MIN) return 'now';
  if (d < HOUR) return `${Math.floor(d / MIN)} min`;
  if (d < DAY) return `${Math.floor(d / HOUR)} h`;
  if (d < 30 * DAY) return `${Math.floor(d / DAY)} d`;
  return new Date(ms).toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: now - ms > 300 * DAY ? 'numeric' : undefined });
}

export function readingTime(words: number): string {
  if (!words) return '';
  const m = Math.max(1, Math.round(words / 230));
  return `${m} min read`;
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

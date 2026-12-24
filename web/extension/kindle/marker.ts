import type { KindleBook } from '../../src/api/types.ts';
import { dayOf } from './day.ts';
import type { Book } from './notebook.ts';

const DAY = 24 * 60 * 60 * 1000;
/** Amazon tells only the day of the last note. Until it is over everywhere, more may follow. */
const SETTLED = 2 * DAY;
/** Something may change without the day of the last note changing. */
const READ_AGAIN = 30 * DAY;
const UNSETTLED = ' ~';

/** The day of the last note, the same in every language that is known here. */
function dayIn({ annotated }: Book): string {
  const day = dayOf(annotated ?? '');
  return day === null ? (annotated ?? '').slice(0, 100) : new Date(day).toISOString().slice(0, 10);
}

/** That day, with a sign as long as more notes could follow on it. Doppio keeps it with the book. */
export function markerOf(book: Book, known: KindleBook | undefined, now = Date.now()): string | null {
  if (!book.annotated) return null;
  const [day, name] = [dayOf(book.annotated), dayIn(book)];
  const unsettled = name + UNSETTLED;
  // A day that cannot be read had begun when it was the same a day ago, so it is over.
  const settled = day === null ? known?.marker === unsettled && now - known.read_at! > DAY : now - day > SETTLED;
  return settled ? name : unsettled;
}

export const isDue = (book: Book, known: KindleBook | undefined, now = Date.now()) =>
  !known?.marker || known.marker !== dayIn(book) || now - known.read_at! > READ_AGAIN;

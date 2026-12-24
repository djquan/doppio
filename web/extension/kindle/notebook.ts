import type { KindleHighlight } from '../../src/api/types.ts';

/**
 * Reads the pages of Amazon's Kindle notebook. Amazon promises nothing about them, so whatever is
 * not as expected throws. A guess could store the wrong thing, or make a changed page look like
 * a book without highlights.
 */
export class PageChanged extends Error {}

export interface Book {
  asin: string;
  title: string;
  author: string | null;
  cover: string | null;
  /** The day of the last highlight or note, in the words of the page. */
  annotated: string | null;
}

export interface LibraryPage {
  books: Book[];
  next: string | null;
}

export interface NotesPage {
  highlights: KindleHighlight[];
  /** Every row, also those without text: over the publisher's limit, a picture, a bookmark. */
  rows: { id: string; hidden: boolean }[];
  next: NotesAt | null;
}

export interface NotesAt {
  token: string;
  limit: string;
}

const COLORS = { yellow: 'yellow', blue: 'blue', pink: 'pink', orange: 'green' } as const;

export const libraryPath = (token: string | null) => (token ? `/notebook?${new URLSearchParams({ library: 'list', token })}` : '/notebook');

export const notesPath = (asin: string, at: NotesAt | null) =>
  `/notebook?${new URLSearchParams({ asin, contentLimitState: at?.limit ?? '', token: at?.token ?? '' })}`;

/** What Amazon shows in place of the notebook. A person has to deal with both. */
export function barrierIn(page: Document): 'sign-in' | 'check' | null {
  if (page.querySelector('#captchacharacters, #auth-captcha-guess, form[action*="validateCaptcha"]')) return 'check';
  return page.querySelector('#ap_email, #ap_password, form[name="signIn"]') ? 'sign-in' : null;
}

export function readLibrary(page: Document, first: boolean): LibraryPage {
  if (first) need(page, '#kp-notebook-library');
  const books = [...page.querySelectorAll('.kp-notebook-library-each-book')].map((row): Book => {
    if (!row.id) throw new PageChanged('a book has no id');
    return {
      asin: row.id,
      title: textOf(need(row, 'h2.kp-notebook-searchable')) || row.id,
      // "By: Herman Melville", in the language of the page.
      author: textOf(row.querySelector('p.kp-notebook-searchable')).replace(/^[^:：]{1,20}[:：]\s*/, '') || null,
      cover: coverOf(row.querySelector('img.kp-notebook-cover-image')),
      annotated: row.querySelector('input[id^="kp-notebook-annotated-date"]')?.getAttribute('value')?.trim() || null,
    };
  });
  const next = valueOf(need(page, '.kp-notebook-library-next-page-start'));
  if (next && !books.length) throw new PageChanged('a page of the library shows no books');
  if (books.length && !books.some((book) => book.annotated)) throw new PageChanged('no book has a date');
  return { books, next };
}

/** The address holds the size. Without it Amazon sends the picture as large as it has it. */
function coverOf(img: Element | null): string | null {
  const src = img?.getAttribute('src') ?? '';
  return /^https:/.test(src) ? src.replace(/\._[^/]*(?=\.\w+$)/, '') : null;
}

export function readNotes(page: Document, asin: string, first: boolean): NotesPage {
  // A later page is only the rows. The first has the same class on a row above the list.
  const list = first ? need(page, '#kp-notebook-annotations') : page;
  if (first && valueOf(need(page, '#kp-notebook-asin')) !== asin) throw new PageChanged('the page is about another book');
  const token = valueOf(need(page, '.kp-notebook-annotations-next-page-start'));
  const limit = valueOf(need(page, '.kp-notebook-content-limit-state')) ?? '';

  // Every row of the page has the same ids inside, so they are looked up row by row.
  const places = [...list.querySelectorAll('[id="kp-annotation-location"]')];
  if (places.length !== list.querySelectorAll('.kp-notebook-row-separator').length) throw new PageChanged('the rows look different');
  if (first && !places.length && page.querySelector('#empty-annotations-pane.aok-hidden')) throw new PageChanged('a book with notes shows none');

  const highlights: KindleHighlight[] = [];
  const rows: NotesPage['rows'] = [];
  for (const place of places) {
    const row = place.closest('.kp-notebook-row-separator')?.parentElement;
    if (!row) throw new PageChanged('a location is outside of its row');
    const name = nameOf(row.id, asin);
    if (name.type === 'BOOKMARK') {
      rows.push({ id: name.id, hidden: false });
      continue;
    }
    if (name.type !== 'HIGHLIGHT' && name.type !== 'NOTE') throw new PageChanged(`a row is a ${name.type}`);
    const box = row.querySelector('.kp-notebook-highlight');
    if (name.type === 'HIGHLIGHT' && !box) throw new PageChanged('a highlight has no place for its text');
    const text = row.querySelector('[id="highlight"]');
    if (box && !text && textOf(box) && !box.querySelector('.kp-notebook-highlight-empty-text')) throw new PageChanged('the text of a highlight is somewhere else');
    const quote = textOf(text);
    const note = textOf(need(row, '[id="note"]'));
    if (!quote && !note && name.type === 'NOTE') throw new PageChanged('a note has no text');
    rows.push({ id: name.id, hidden: !quote && !note });
    if (!quote && !note) continue;
    const location = Number(place.getAttribute('value')?.replace(/\D/g, '') || NaN);
    highlights.push({
      external_id: name.id,
      quote,
      truncated: !quote || /(…|\.\.\.)$/.test(quote),
      note,
      color: box && colorOf(box),
      position: Number.isSafeInteger(location) ? location : null,
      offset: name.offset,
    });
  }
  return { highlights, rows, next: token === null ? null : { token, limit } };
}

/**
 * The id of a row is `<account>:<asin>:<offset>:<type>:<uuid>` in base64. The account is the
 * person's customer number at Amazon. It is dropped here and goes nowhere.
 */
function nameOf(id: string, asin: string): { id: string; offset: number; type: string } {
  let plain = '';
  try {
    plain = atob(id.replace(/-/g, '+').replace(/_/g, '/'));
  } catch {}
  const [, , book, offset, type, uuid] = /^([^:]*):([^:]+):(\d+):([A-Z_]+):([\w-]+)$/.exec(plain) ?? [];
  if (!book) throw new PageChanged('a row has an id of another form');
  if (book !== asin) throw new PageChanged('a row belongs to another book');
  return { id: `${offset}:${type}:${uuid}`, offset: Number(offset), type: type! };
}

function colorOf(box: Element): KindleHighlight['color'] {
  const name = /\bkp-notebook-highlight-(yellow|blue|pink|orange)\b/.exec(box.className)?.[1];
  if (!name) throw new PageChanged('a highlight has no color that is known');
  return COLORS[name as keyof typeof COLORS];
}

function need(within: ParentNode, selector: string): Element {
  const found = within.querySelector(selector);
  if (!found) throw new PageChanged(`there is no ${selector}`);
  return found;
}

const valueOf = (input: Element): string | null => input.getAttribute('value')?.trim() || null;

/** The text as the page would show it: line breaks count, line breaks in the source do not. */
function textOf(of: Element | null): string {
  const walk = (node: Node): string => {
    if (node.nodeType === Node.TEXT_NODE) return node.nodeValue!.replace(/[ \t\r\n\f]+/g, ' ');
    return node.nodeName === 'BR' ? '\n' : [...node.childNodes].map(walk).join('');
  };
  return of ? walk(of).replace(/ *\n */g, '\n').replace(/ {2,}/g, ' ').trim() : '';
}

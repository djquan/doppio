// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { ACCOUNT, checkPage, libraryPage, notesPage, signInPage, type NoteBook, type NoteRow } from '../../e2e/support/notebook-pages.ts';
import { barrierIn, libraryPath, notesPath, PageChanged, readLibrary, readNotes } from './notebook.ts';

const page = (html: string) => new DOMParser().parseFromString(html, 'text/html');
const MOBY: NoteBook = { asin: 'B0MOBY', title: 'Moby & Dick', author: 'Herman Melville', annotated: 'Wednesday May 13, 2026', rows: [] };
const html = (rows: NoteRow[], next: string | null = null, first = true) => notesPage(MOBY, rows, next, first);
const notes = (rows: NoteRow[], next: string | null = null, first = true) => readNotes(page(html(rows, next, first)), MOBY.asin, first);

describe('the library', () => {
  it('gives each book with its author, a large cover and the day of its last note', () => {
    const { books, next } = readLibrary(page(libraryPage([MOBY], 'more', true)), true);
    expect(books).toEqual([{ asin: 'B0MOBY', title: 'Moby & Dick', author: 'Herman Melville', cover: 'https://m.media-amazon.com/images/I/51B0MOBY.jpg', annotated: 'Wednesday May 13, 2026' }]);
    expect(next).toBe('more');
  });

  it('reads a later page, which is only a piece of a page, and sees that it is the last', () => {
    const { books, next } = readLibrary(page(libraryPage([MOBY], null, false)), false);
    expect(books).toHaveLength(1);
    expect(next).toBeNull();
  });

  it('drops the word before the author in any language, and nothing else', () => {
    for (const [shown, author] of [
      ['Author: Ada Example', 'Ada Example'],
      ['著者: 架空 太郎', '架空 太郎'],
      ['Von： Ada Example', 'Ada Example'],
      ['Ada Example', 'Ada Example'],
    ]) {
      const changed = libraryPage([MOBY], null, true).replace('By: Herman Melville', shown!);
      expect(readLibrary(page(changed), true).books[0]!.author).toBe(author);
    }
  });

  it('throws when a page with more after it shows no books, or no book has a date', () => {
    expect(() => readLibrary(page(libraryPage([], 'more', true)), true)).toThrow('shows no books');
    const undated = libraryPage([MOBY], null, true).replaceAll('kp-notebook-annotated-date', 'new');
    expect(() => readLibrary(page(undated), true)).toThrow('no book has a date');
  });

  it('is empty for someone without books, which is no error', () => {
    expect(readLibrary(page(libraryPage([], null, true)), true)).toEqual({ books: [], next: null });
  });
});

describe('the notes of a book', () => {
  it('gives quote, note, color and place, and never the customer number', () => {
    const { highlights, rows, next } = notes([
      { offset: 4599, quote: 'Call me <Ishmael>.', note: 'one\ntwo', color: 'blue' },
      { offset: 900_000, quote: 'the pequod', color: 'orange' },
    ]);
    expect(highlights).toEqual([
      { external_id: '4599:HIGHLIGHT:00000000-0000-0000-0000-000000004599', quote: 'Call me <Ishmael>.', truncated: false, note: 'one\ntwo', color: 'blue', position: 31, offset: 4599 },
      { external_id: '900000:HIGHLIGHT:00000000-0000-0000-0000-000000900000', quote: 'the pequod', truncated: false, note: '', color: 'green', position: 6001, offset: 900_000 },
    ]);
    expect(rows.map((row) => row.hidden)).toEqual([false, false]);
    expect(next).toBeNull();
    expect(JSON.stringify(highlights)).not.toContain(ACCOUNT);
  });

  it('keeps a note that has no highlight', () => {
    expect(notes([{ offset: 5, type: 'NOTE', note: 'on its own' }]).highlights).toMatchObject([{ quote: '', note: 'on its own', color: null }]);
  });

  it('counts rows that Amazon shows no text of, and keeps the note on one', () => {
    const { highlights, rows } = notes([
      { offset: 1, quote: 'shown' },
      { offset: 2, without: 'limit' },
      { offset: 3, without: 'picture' },
      { offset: 4, without: 'limit', note: 'my own words' },
    ]);
    expect(rows.map((row) => row.hidden)).toEqual([false, true, true, false]);
    expect(highlights.map((h) => [h.quote, h.note, h.truncated])).toEqual([
      ['shown', '', false],
      ['', 'my own words', true],
    ]);
  });

  it('knows a quote that was cut at the limit', () => {
    expect(notes([{ offset: 1, quote: 'The whale was…' }]).highlights[0]!.truncated).toBe(true);
  });

  it('passes over bookmarks', () => {
    expect(notes([{ offset: 1, type: 'BOOKMARK' }, { offset: 2, quote: 'text' }]).highlights).toHaveLength(1);
  });

  it('gives what the address of the next page needs', () => {
    const { next } = notes([{ offset: 1, quote: 'a' }], 'a+b/c=');
    expect(next).toEqual({ token: 'a+b/c=', limit: 'fixture-limit' });
    expect(Object.fromEntries(new URL(notesPath('B0MOBY', next), 'https://x.test').searchParams)).toEqual({ asin: 'B0MOBY', contentLimitState: 'fixture-limit', token: 'a+b/c=' });
    expect(Object.fromEntries(new URL(libraryPath('a+b'), 'https://x.test').searchParams)).toEqual({ library: 'list', token: 'a+b' });
  });

  it('takes an empty page for the end, but not when it is the first', () => {
    const empty = (first: boolean) => page(html([], null, first).replace('class="a-row " id="empty', 'class="a-row aok-hidden" id="empty'));
    expect(readNotes(empty(false), MOBY.asin, false)).toEqual({ highlights: [], rows: [], next: null });
    expect(() => readNotes(empty(true), MOBY.asin, true)).toThrow('shows none');
  });

  it('reads a book whose notes were all deleted as empty', () => {
    expect(notes([]).highlights).toEqual([]);
  });
});

describe('a page that is not as expected', () => {
  const rows: NoteRow[] = [{ offset: 1, quote: 'one' }, { offset: 2, quote: 'two', note: 'n' }];
  const swap = (from: string | RegExp, to: string, of = html(rows)) => {
    const changed = of.replaceAll(from, to);
    expect(changed, String(from)).not.toBe(of);
    return () => readNotes(page(changed), MOBY.asin, true);
  };

  it.each([
    ['the list is gone', 'id="kp-notebook-annotations"', 'id="new"'],
    ['the paging is gone', 'kp-notebook-annotations-next-page-start', 'new'],
    ['the limit state is gone', 'kp-notebook-content-limit-state', 'new'],
    ['the locations are gone', 'id="kp-annotation-location"', 'id="new"'],
    ['the rows are gone', 'kp-notebook-row-separator', 'new'],
    ['the boxes are gone', 'kp-notebook-highlight kp', 'new kp'],
    ['the note is somewhere else', 'id="note"', 'id="new"'],
    ['the colors have other names', 'kp-notebook-highlight-yellow', 'kp-notebook-highlight-lemon'],
    ['the text is somewhere else', 'id="highlight"', 'id="new"'],
    ['the ids have another form', /a-spacing-base" id="[^"]+"/g, 'a-spacing-base" id="new"'],
    ['it is about another book', 'value="B0MOBY"', 'value="B0OTHER"'],
  ])('throws when %s', (_, from, to) => {
    expect(swap(from, to)).toThrow(PageChanged);
  });

  it('throws on a kind of row that it does not know', () => {
    expect(() => notes([{ offset: 1, type: 'DRAWING' }])).toThrow('a row is a DRAWING');
  });

  it('throws when a row belongs to another book', () => {
    const other = notesPage({ ...MOBY, asin: 'B0OTHER' }, rows, null, true).replace('value="B0OTHER"', 'value="B0MOBY"');
    expect(() => readNotes(page(other), MOBY.asin, true)).toThrow('another book');
  });

  it('throws when a note of its own has no text', () => {
    expect(() => notes([{ offset: 1, type: 'NOTE', note: '' }])).toThrow(PageChanged);
  });

  it('throws when both the rows and their locations are gone, and does not call the book empty', () => {
    const changed = html(rows).replaceAll('kp-notebook-row-separator', 'new').replaceAll('id="kp-annotation-location"', 'id="new"');
    expect(() => readNotes(page(changed), MOBY.asin, true)).toThrow('shows none');
  });

  it('throws when the library or its paging is gone', () => {
    const library = libraryPage([MOBY], null, true);
    expect(() => readLibrary(page(library.replace('id="kp-notebook-library"', 'id="new"')), true)).toThrow(PageChanged);
    expect(() => readLibrary(page(library.replace('kp-notebook-library-next-page-start', 'new')), true)).toThrow(PageChanged);
    expect(() => readLibrary(page(library.replace(/<h2/g, '<h3')), true)).toThrow(PageChanged);
  });
});

it('tells a sign-in and a check from the notebook', () => {
  expect(barrierIn(page(signInPage))).toBe('sign-in');
  expect(barrierIn(page(checkPage))).toBe('check');
  expect(barrierIn(page(libraryPage([MOBY], null, true)))).toBeNull();
});

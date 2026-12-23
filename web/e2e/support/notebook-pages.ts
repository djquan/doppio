/**
 * Pages in the form of Amazon's Kindle notebook. The structure, ids and classes follow what other
 * open programs recorded in public. Every title, text and id here is made up.
 */
export interface NoteRow {
  offset: number;
  type?: 'HIGHLIGHT' | 'NOTE' | 'BOOKMARK' | 'DRAWING';
  quote?: string;
  note?: string;
  color?: 'yellow' | 'blue' | 'pink' | 'orange';
  /** `limit`: over what the publisher lets out. `picture`: Amazon says that it cannot show it. */
  without?: 'limit' | 'picture';
}

export interface NoteBook {
  asin: string;
  title: string;
  author: string;
  annotated: string;
  rows: NoteRow[];
}

/** Stands for the customer number. It must never leave the browser. */
export const ACCOUNT = 'AFIXTUREACCOUNT';

const esc = (text: string) => text.replace(/&/g, '&amp;').replace(/</g, '&lt;');
const input = (attr: string, value: string | null) => `<input ${attr} name="" type="hidden"${value === null ? '' : ` value="${esc(value)}"`}/>`;

const locationOf = ({ offset }: NoteRow) => Math.floor(offset / 150) + 1;
const idOf = (asin: string, { offset, type = 'HIGHLIGHT' }: NoteRow, as = type) =>
  btoa(`${ACCOUNT}:${asin}:${offset}:${as}:00000000-0000-0000-0000-${String(offset).padStart(12, '0')}`).replace(/=+$/, '');

function rowOf(asin: string, row: NoteRow): string {
  const { type = 'HIGHLIGHT', quote, note, color = 'yellow', without } = row;
  const place = `Location: ${locationOf(row).toLocaleString('en-US')}`;
  const noted = note === undefined ? '' : esc(note).replace(/\n/g, '<br>');
  const picture = '<div class="a-box a-alert-inline kp-notebook-highlight-empty-text"><div class="a-alert-content">Sorry, we’re unable to display this type of content.</div></div>';
  const quoted =
    type === 'HIGHLIGHT'
      ? `<span class="a-size-small kp-notebook-metadata" id="annotationHighlightHeader">${color[0]!.toUpperCase()}${color.slice(1)} highlight | ${place}</span>`
      : `<span class="a-size-small kp-notebook-metadata" id="annotationNoteHeader">Note | ${place}</span>`;
  const box =
    type === 'HIGHLIGHT'
      ? `<div class="a-row kp-notebook-highlight kp-notebook-selectable kp-notebook-highlight-${color}" id="highlight-${idOf(asin, row)}">${without === 'picture' ? picture : `<span class="a-size-base-plus a-color-base" id="highlight">${esc(quote ?? '')}</span>`}<div></div>\n</div>
<div class="a-row kp-notebook-note ${note ? '' : 'aok-hidden '}kp-notebook-selectable" id="note-${note ? idOf(asin, row, 'NOTE') : ''}"><span class="a-size-small" id="note-label">Note:<span class="a-letter-space"></span></span><span class="a-size-base-plus" id="note">${noted}</span></div>`
      : type === 'NOTE'
        ? `<div class="a-row kp-notebook-note kp-notebook-selectable" id="note-${idOf(asin, row)}"><span class="a-size-base-plus" id="note">${noted}</span></div>`
        : '';
  return `<div class="a-row a-spacing-base" id="${idOf(asin, row)}"><div class="a-column a-span10 kp-notebook-row-separator"><!-- Header row -->
<div class="a-row">${input('id="kp-annotation-location"', String(locationOf(row)))}<div class="a-column a-span8">${quoted}</div></div>
<div class="a-row a-spacing-top-medium"><div class="a-column a-span10 kp-notebook-print-override"><!-- Highlight text -->
${box}
</div></div></div></div>`;
}

export function notesPage(book: NoteBook, rows: NoteRow[], next: string | null, first: boolean): string {
  const paging = input('class="kp-notebook-content-limit-state"', 'fixture-limit') + input('class="kp-notebook-annotations-next-page-start"', next);
  const list = rows.map((row) => rowOf(book.asin, row)).join('');
  const empty = `<div class="a-row ${rows.length ? 'aok-hidden' : ''}" id="empty-annotations-pane"><p>Would you like to take some notes?</p></div>`;
  if (!first) return paging + list + empty;
  return `<!DOCTYPE html><html class="a-no-js"><body><div id="a-page"><div class="a-section" id="annotation-section"><div class="a-scroller">
<div class="a-row a-spacing-base"><h3 class="a-spacing-top-small kp-notebook-metadata">${esc(book.title)}</h3></div>
<div class="a-row a-spacing-large"><div class="a-column a-span10 kp-notebook-row-separator"><span id="kp-notebook-annotation-count">${rows.length} Highlights | 0 Notes</span>${input('id="kp-notebook-asin"', book.asin)}</div></div>
<div class="a-row" id="kp-notebook-annotations">${paging}${list}${empty}</div></div></div>
<div class="a-row aok-hidden" id="kp-notebook-annotations-load-error">Sorry</div></div></body></html>`;
}

const bookOf = ({ asin, title, author, annotated }: NoteBook) => `<div id="${asin}" class="a-row kp-notebook-library-each-book"><span class="a-declarative"><a class="a-link-normal" href="javascript:void(0);">
<div class="a-row"><img alt="" class="kp-notebook-cover-image kp-notebook-cover-image-border" src="https://m.media-amazon.com/images/I/51${asin}._SY160.jpg"/></div>
<h2 class="a-size-base a-color-base a-text-center kp-notebook-searchable a-text-bold">${esc(title)}</h2>
<p class="a-spacing-base a-size-base a-color-secondary kp-notebook-searchable">By: ${esc(author)}</p></a></span>
${input(`id="kp-notebook-annotated-date-${asin}"`, annotated)}</div>`;

export function libraryPage(books: NoteBook[], next: string | null, first: boolean): string {
  const list = books.map(bookOf).join('\n') + input('class="kp-notebook-library-next-page-start"', next);
  if (!first) return list;
  return `<!DOCTYPE html><html class="a-no-js"><head><title>Kindle: Your Notes and Highlights</title></head><body><div id="a-page">
<div class="a-row" id="kp-notebook-library">${list}</div><div class="a-row aok-hidden" id="kp-notebook-library-load-error">Sorry</div></div></body></html>`;
}

export const checkPage = '<!DOCTYPE html><html><body><form method="get" action="/errors/validateCaptcha"><h4>Enter the characters you see below</h4><input id="captchacharacters" name="field-keywords"></form></body></html>';
export const signInPage = '<!DOCTYPE html><html><body><form name="signIn" method="post"><input id="ap_email" type="email"><input id="ap_password" type="password"></form></body></html>';

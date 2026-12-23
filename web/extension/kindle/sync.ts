import { settle, type ApiFailure, type Result } from '../../src/api/client.ts';
import type { KindleBook, KindleBookResult, KindleHighlight } from '../../src/api/types.ts';
import { apiOf, type Connection } from '../connection.ts';
import { dayOf } from './day.ts';
import { isDue, markerOf } from './marker.ts';
import { barrierIn, libraryPath, notesPath, PageChanged, readLibrary, readNotes, type Book, type NotesAt } from './notebook.ts';
import type { Site } from './sites.ts';
import type { Counts, Outcome, Progress, Stop } from './state.ts';

export interface Job {
  site: Site;
  to: Connection;
  /** Read books too that have not changed since the last time. */
  everything: boolean;
  /** Books that could not be read the last time. They go last, so that they cannot hold up the others. */
  failed: Counts['failed'];
}

/** One request after another, with this between them. Nobody waits for a sync. */
const PAUSE = 2000;
const PATIENCE = 60_000;
const PER_REQUEST = 100;
const TITLE_MAX = 500;
/** This many books in a row that cannot be read mean that the page has changed. */
const CHANGED = 3;

class Stopped extends Error {
  readonly why: Stop;
  constructor(why: Stop, detail = '') {
    super(detail);
    this.why = why;
  }
}

/** Reads the notebook and sends what is new to Doppio, one book at a time. */
export async function syncKindle(job: Job, tell: (progress: Progress) => void): Promise<Outcome> {
  const progress: Progress = { books: 0, read: 0, added: 0, updated: 0, hidden: 0, failed: job.failed, title: '', nth: 0, due: 0 };
  const end = (stop: Stop | null, detail?: string): Outcome => {
    const { title, nth, due, ...counts } = progress;
    return { ...counts, at: Date.now(), stop, detail };
  };
  try {
    await run(job, progress, tell);
    return end(null);
  } catch (e) {
    return e instanceof Stopped ? end(e.why, e.message) : end('page-changed', e instanceof PageChanged ? e.message : String(e));
  }
}

type Get = (path: string) => Promise<Document>;

async function run({ site, to, everything }: Job, progress: Progress, tell: (progress: Progress) => void) {
  const api = apiOf(to);
  const get: Get = (path) => {
    tell(progress);
    return pageFrom(site, path);
  };
  // Doppio first. Without it there is no reason to go to Amazon.
  const listed = await settle<{ books: KindleBook[] }>(api.GET('/api/v1/kindle/books'), { books: 'list' });
  if (!listed.ok && listed.failure.status === 404) throw new Stopped('doppio-old');
  const known = new Map(sent(listed).books.map((book) => [book.asin, book]));

  const library = await readWholeLibrary(get);
  const here = new Set(library.map((book) => book.asin));
  const live = [...known.values()].filter((book) => book.document_id);
  if (live.length && !library.length) throw new PageChanged('the notebook shows no books');
  if (live.length && !everything && !live.some((book) => here.has(book.asin))) throw new Stopped('other-books');

  progress.books = library.length;
  progress.failed = progress.failed.filter((book) => here.has(book.asin));
  const failedBefore = new Set(progress.failed.map((book) => book.asin));
  const due = library
    .filter((book) => known.get(book.asin)?.document_id !== null)
    .filter((book) => everything || failedBefore.has(book.asin) || isDue(book, known.get(book.asin)))
    .sort((a, b) => Number(failedBefore.has(a.asin)) - Number(failedBefore.has(b.asin)));
  progress.due = due.length;

  let failures = 0;
  let inRow = 0;
  for (const book of due) {
    progress.title = book.title;
    progress.nth++;
    const others = progress.failed.filter(({ asin }) => asin !== book.asin);
    try {
      const { highlights, hidden } = await readWholeBook(get, book.asin);
      await store(book, highlights);
      progress.hidden += hidden;
      progress.read++;
      progress.failed = others;
      inRow = 0;
    } catch (e) {
      if (!(e instanceof PageChanged)) throw e;
      progress.failed = [...others, { asin: book.asin, title: book.title }];
      failures++;
      if (++inRow === CHANGED || failures === due.length) throw e;
    }
  }

  async function store(book: Book, highlights: KindleHighlight[]) {
    const at = dayOf(book.annotated ?? '');
    for (let from = 0; from === 0 || from < highlights.length; from += PER_REQUEST) {
      const last = from + PER_REQUEST >= highlights.length;
      const result = sent(
        await settle<KindleBookResult>(
          api.PUT('/api/v1/kindle/books/{asin}', {
            params: { path: { asin: book.asin } },
            body: {
              title: book.title.slice(0, TITLE_MAX),
              author: book.author?.slice(0, TITLE_MAX) ?? null,
              cover_url: book.cover,
              marker: last ? markerOf(book, known.get(book.asin)) : null,
              at: at ?? Date.now(),
              highlights: highlights.slice(from, from + PER_REQUEST),
            },
          }),
          { added: 'number' },
        ),
      );
      progress.added += result.added;
      progress.updated += result.updated;
    }
  }
}

async function readWholeLibrary(get: Get): Promise<Book[]> {
  const books = new Map<string, Book>();
  const seen = new Set<string>();
  for (let token: string | null = null; ; ) {
    const page = readLibrary(await get(libraryPath(token)), token === null);
    for (const book of page.books) books.set(book.asin, book);
    if (!page.next || seen.has(page.next)) return [...books.values()];
    seen.add((token = page.next));
  }
}

/** Amazon can send a page a second time, or go round in circles. Each row counts once. */
async function readWholeBook(get: Get, asin: string): Promise<{ highlights: KindleHighlight[]; hidden: number }> {
  const highlights = new Map<string, KindleHighlight>();
  const seen = new Set<string>();
  const hidden = new Set<string>();
  for (let at: NotesAt | null = null; ; ) {
    const page = readNotes(await get(notesPath(asin, at)), asin, at === null);
    for (const highlight of page.highlights) highlights.set(highlight.external_id, highlight);
    for (const id of page.hidden) hidden.add(id);
    if (!page.next || seen.has(page.next.token)) return { highlights: [...highlights.values()], hidden: hidden.size };
    seen.add((at = page.next).token);
  }
}

let lastRequest = 0;

async function pageFrom(site: Site, path: string): Promise<Document> {
  const wait = lastRequest + PAUSE - Date.now();
  if (wait > 0) await new Promise((go) => setTimeout(go, wait));
  let answer: Response;
  let html: string;
  try {
    // A redirect leads to a sign-in, which is for the person and not for this.
    answer = await fetch(site + path, { credentials: 'include', redirect: 'manual', cache: 'no-store', signal: AbortSignal.timeout(PATIENCE) });
    html = await answer.text();
  } catch {
    throw new Stopped('amazon-unreachable');
  } finally {
    lastRequest = Date.now();
  }
  if (answer.type === 'opaqueredirect' || answer.status === 401) throw new Stopped('sign-in');
  if ([403, 429].includes(answer.status) || answer.status >= 500) throw new Stopped('amazon-busy', `Amazon answered ${answer.status}`);
  const page = new DOMParser().parseFromString(html, 'text/html');
  const barrier = barrierIn(page);
  if (barrier) throw new Stopped(barrier);
  if (!answer.ok) throw new PageChanged(`Amazon answered ${answer.status}`);
  return page;
}

function sent<T>(result: Result<T>): T {
  if (result.ok) return result.data;
  throw stopFor(result.failure);
}

function stopFor({ status, code, message }: ApiFailure): Error {
  if (status === 'network' || status >= 500 || status === 429) return new Stopped('doppio-unreachable');
  if (code === 'unauthorized' || code === 'forbidden') return new Stopped('token', message);
  return new PageChanged(`Doppio refused a book: ${message}`);
}

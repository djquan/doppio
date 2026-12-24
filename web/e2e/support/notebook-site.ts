import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import type { IncomingMessage } from 'node:http';
import { createServer } from 'node:https';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { checkPage, libraryPage, notesPage, type NoteBook } from './notebook-pages.ts';

export const NOTEBOOK = 'https://read.amazon.com/notebook';

export interface NotebookSite {
  /** Chrome takes this site for Amazon's, and so no request of a test reaches the real one. */
  args: string[];
  books: NoteBook[];
  /** Books and rows on one page. */
  perPage: number;
  /** What stands in the way of the notebook. */
  trouble: null | 'check' | 'busy' | 'down' | 'changed';
  /** The books of which the pages are not as they were. */
  oddBooks: Set<string>;
  /** Each page has another after it, the last leads back to the first, and no token comes twice. */
  circles: boolean;
  /** Every session ends, as Amazon's do after a while. */
  signOut(): void;
  /** Requests for the notebook, in order. */
  asked: { url: URL; agent: string; at: number; own: boolean }[];
  stop(): Promise<void>;
}

const from = (req: IncomingMessage) => new URL(req.url!, `https://${req.headers.host}`);

/** Stands in for Amazon: a sign-in with a cookie that scripts cannot see, and the notebook behind it. */
export async function startNotebookSite(books: NoteBook[]): Promise<NotebookSite> {
  const dir = mkdtempSync(join(tmpdir(), 'doppio-notebook-'));
  const [key, cert] = [join(dir, 'key.pem'), join(dir, 'cert.pem')];
  execFileSync('openssl', ['req', '-x509', '-newkey', 'ec', '-pkeyopt', 'ec_paramgen_curve:prime256v1', '-nodes', '-keyout', key, '-out', cert, '-days', '2', '-subj', '/CN=read.amazon.com'], { stdio: 'ignore' });

  let session = 1;
  const server = createServer({ key: readFileSync(key), cert: readFileSync(cert) }, (req, res) => {
    const url = from(req);
    const html = (body: string, status = 200) => void res.writeHead(status, { 'content-type': 'text/html;charset=UTF-8' }).end(body);
    if (url.pathname === '/ap/signin') return html('<title>Amazon Sign-In</title><a href="https://www.amazon.com/ap/done">Sign in</a>');
    if (url.pathname === '/ap/done') return void res.writeHead(302, { 'set-cookie': `at-main=secret${session}; Domain=.amazon.com; Path=/; Secure; HttpOnly`, location: NOTEBOOK }).end();
    if (url.pathname !== '/notebook') return html('', 404);

    site.asked.push({ url, agent: req.headers['user-agent'] ?? '', at: Date.now(), own: req.headers['sec-fetch-mode'] !== 'navigate' });
    if (site.trouble === 'down') return void res.destroy();
    if (site.trouble === 'busy') return html('Service Unavailable', 503);
    if (!req.headers.cookie?.includes(`at-main=secret${session}`)) return void res.writeHead(302, { location: 'https://www.amazon.com/ap/signin' }).end();
    if (site.trouble === 'check') return html(checkPage);
    if (site.trouble === 'changed') return html('<!DOCTYPE html><title>Your notebook, now better</title><main></main>');

    const asin = url.searchParams.get('asin');
    const start = Number(url.searchParams.get('token')?.split('-')[1] ?? 0);
    const end = start + site.perPage;
    const next = (all: unknown[]) => (end < all.length ? `page-${end}-${site.asked.length}` : site.circles ? `page-0-${site.asked.length}` : null);
    const first = !url.searchParams.get('token');
    if (asin === null) return html(libraryPage(site.books.slice(start, end), next(site.books), first));
    const book = site.books.find((b) => b.asin === asin)!;
    const page = notesPage(book, book.rows.slice(start, end), next(book.rows), first);
    html(site.oddBooks.has(asin) ? page.replaceAll('kp-notebook-row-separator', 'new') : page);
  });
  await new Promise<void>((ok) => server.listen(0, '127.0.0.1', ok));
  const at = `127.0.0.1:${(server.address() as AddressInfo).port}`;

  const site: NotebookSite = {
    args: [`--host-resolver-rules=MAP *.amazon.com ${at}, MAP *.media-amazon.com ${at}`, '--ignore-certificate-errors'],
    books,
    perPage: 50,
    trouble: null,
    oddBooks: new Set(),
    circles: false,
    signOut: () => void session++,
    asked: [],
    async stop() {
      server.closeAllConnections();
      await new Promise((ok) => server.close(ok));
      rmSync(dir, { recursive: true, force: true });
    },
  };
  return site;
}

import type { Document, Highlight, PatchDocumentRequest, Subscription } from '../../api/types.ts';
import { fromKindle } from '../../lib/highlight.ts';
import { mergeNote } from '../../lib/notes.ts';

/**
 * A small in-memory model of the server's sync rules, used by tests as the `fetch` the engine
 * talks to. It follows crates/doppio-server/src/store: a value is taken only if `at` is newer than
 * the field's clock, a note sent with the text it started from is merged instead, a rev is spent only
 * when something changed, a deleted id never comes back except a document that is highlighted, saves
 * and follows return the existing row, and a cursor ahead of it gets a 410.
 */

/** `lost-response` and `hang` apply the request first, `refused` does not. A hung one never answers. */
export type Fault = 'none' | 'network' | 'lost-response' | 'hang' | 'refused' | 'server-error' | 'signed-out';

interface Row<T> {
  value: T;
  rev: number;
  clocks: Record<string, number>;
}

type Tomb = { rev: number; kind: 'document' | 'highlight' | 'subscription'; id: string };

export class SimServer {
  rev = 0;
  documents = new Map<string, Row<Document>>();
  highlights = new Map<string, Row<Highlight>>();
  subscriptions = new Map<string, Row<Subscription>>();
  tombs: Tomb[] = [];
  deleted = new Set<string>();
  private removedDocuments = new Map<string, Row<Document>>();
  fault: (req: { method: string; path: string }) => Fault = () => 'none';
  /** Runs after a request was applied and before its response arrives. */
  inFlight: (req: { method: string; path: string }) => Promise<void> | void = () => {};
  /** While true, a saved page stays pending until `external.finishFetch`. */
  fetchesSlowly = false;
  now = 1_000_000;
  requests: string[] = [];

  fetch: typeof fetch = async (input, init) => {
    const req = new Request(input, init);
    const url = new URL(req.url);
    const path = url.pathname.replace(/^\/api\/v1/, '');
    this.requests.push(`${req.method} ${path}`);
    const fault = this.fault({ method: req.method, path });
    if (fault === 'network') throw new TypeError('network down');
    if (fault === 'signed-out') return this.json(401, { error: { code: 'unauthorized', message: 'sign in' } });
    if (fault === 'server-error') return this.json(500, { error: { code: 'internal', message: 'boom' } });
    const body = req.method === 'GET' || req.method === 'DELETE' ? undefined : await req.json().catch(() => undefined);
    const res = fault === 'refused' ? this.err(400, 'invalid') : this.route(req.method, path, url.searchParams, body);
    await this.inFlight({ method: req.method, path });
    if (fault === 'hang') return new Promise(() => {});
    if (fault === 'lost-response') throw new TypeError('connection reset');
    return res;
  };

  private json(status: number, body?: unknown): Response {
    if (status === 204 || body === undefined) return new Response(null, { status });
    return new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
  }
  private err(status: number, code: string): Response {
    return this.json(status, { error: { code, message: code } });
  }

  private bump<T>(row: Row<T>): void {
    row.rev = ++this.rev;
  }

  /** Give each named field its new value if `at` is newer than the field's clock. */
  private lww<T extends object>(row: Row<T>, fields: (keyof T & string)[], body: Partial<T> & { at: number }): void {
    const at = this.clamp(body.at);
    let changed = false;
    for (const field of fields) {
      const value = body[field];
      if (value == null || at <= (row.clocks[field] ?? 0)) continue;
      row.clocks[field] = at;
      row.value = { ...row.value, [field]: value };
      changed = true;
    }
    if (changed) this.bump(row);
  }

  /** Keep both texts if the note changed since `body.note_was`. */
  private merge(row: Row<Highlight>, body: { note: string; note_was: string; at: number }): void {
    const note = mergeNote(row.value.note, body.note_was, body.note);
    if (note === row.value.note) return;
    row.value = { ...row.value, note };
    row.clocks.note = Math.max(row.clocks.note ?? 0, this.clamp(body.at));
    this.bump(row);
  }

  /** A review only moves forward. */
  private review(row: Row<Highlight>, at: number | null | undefined): void {
    if (at == null || this.clamp(at) <= (row.value.reviewed_at ?? -1)) return;
    row.value = { ...row.value, reviewed_at: this.clamp(at) };
    this.bump(row);
  }

  private clamp(at: number): number {
    return Math.min(Math.max(at, 0), this.now);
  }

  private static tags(tags: string[] | null | undefined): string[] {
    return [...new Set((tags ?? []).map((t) => t.trim()).filter(Boolean))];
  }

  /** Why the server refuses this body whatever it is for. */
  private static invalid(body: any): boolean {
    const long = (text: unknown, max: number) => typeof text === 'string' && [...text].length > max;
    return (
      long(body?.note, typeof body?.quote === 'string' ? 200_000 : 20_000) ||
      long(body?.quote, 20_000) ||
      (body?.progress != null && !(body.progress >= 0 && body.progress <= 1)) ||
      (body?.reading_position != null && (body.progress == null || body.reading_position.content_id <= 0 || body.reading_position.offset < 0)) ||
      body?.ids?.length > 1000 ||
      SimServer.tags(body?.tags).some((t) => [...t].length > 64) ||
      SimServer.tags(body?.tags).length > 50
    );
  }

  private route(method: string, path: string, q: URLSearchParams, body: any): Response {
    let m: RegExpMatchArray | null;
    if (SimServer.invalid(body)) return this.err(400, 'invalid');
    if (method === 'GET' && path === '/sync') return this.sync(Number(q.get('cursor') ?? 0), Number(q.get('limit') ?? 200), Number(q.get('bootstrap_rev') ?? 0));
    if (method === 'GET' && path === '/subscriptions') return this.json(200, [...this.subscriptions.values()].map((r) => r.value));
    if (method === 'GET' && path === '/highlights') {
      const doc = q.get('document_id');
      const hs = [...this.highlights.values()].map((r) => r.value).filter((h) => !doc || h.document_id === doc);
      const from = Number(q.get('before') ?? 0);
      const to = from + Math.min(200, Number(q.get('limit') ?? 50));
      return this.json(200, { highlights: hs.slice(from, to), next: to < hs.length ? String(to) : null });
    }
    if (method === 'POST' && path === '/documents/seen') {
      const seen = body.seen ?? true;
      for (const id of body.ids as string[]) {
        this.patchDocument(id, { seen, at: body.at });
        const row = this.documents.get(id);
        if (row && row.value.seen !== seen) this.bump(row);
      }
      return this.json(204);
    }
    if ((m = path.match(/^\/documents\/([^/]+)$/))) {
      const id = m[1]!;
      if (method === 'GET') {
        const r = this.documents.get(id);
        return r ? this.json(200, r.value) : this.err(404, 'not_found');
      }
      if (method === 'PUT') return this.saveDocument(id, body);
      if (method === 'PATCH') {
        const r = this.patchDocument(id, body);
        return r ? this.json(200, r.value) : this.err(404, 'not_found');
      }
      if (method === 'DELETE') return this.remove('document', id, this.documents);
    }
    if (method === 'PUT' && (m = path.match(/^\/books\/([^/]+)$/))) return this.returnBook(m[1]!, body);
    if ((m = path.match(/^\/highlights\/([^/]+)$/))) {
      const id = m[1]!;
      if (method === 'PUT') {
        const have = this.highlights.get(id);
        if (have) {
          this.takeBack(have, body);
          return this.json(200, have.value);
        }
        const document = this.deleted.has(id) ? undefined : this.highlightable(body.document_id);
        if (!document) return this.err(404, 'not_found');
        if (!body.quote.trim() && !fromKindle(document.value)) return this.err(400, 'invalid');
        this.comeBack(document);
        const value: Highlight = {
          id,
          document_id: document.value.id,
          source: 'doppio',
          quote: body.quote,
          note: body.note ?? '',
          color: body.color ?? 'yellow',
          tags: SimServer.tags(body.tags),
          anchor: body.anchor ?? null,
          position: null,
          highlighted_at: this.clamp(body.at),
          reviewed_at: null,
        };
        const at = value.highlighted_at;
        const row: Row<Highlight> = { value, rev: 0, clocks: { note: at, color: at, tags: at } };
        this.bump(row);
        this.highlights.set(id, row);
        return this.json(201, value);
      }
      if (method === 'PATCH') {
        const row = this.highlights.get(id);
        if (!row) return this.err(404, 'not_found');
        const merges = body.note != null && body.note_was != null;
        if (merges) this.merge(row, body);
        this.review(row, body.reviewed_at);
        this.lww(row, merges ? ['color', 'tags'] : ['note', 'color', 'tags'], body.tags ? { ...body, tags: SimServer.tags(body.tags) } : body);
        return this.json(200, row.value);
      }
      if (method === 'DELETE') return this.remove('highlight', id, this.highlights);
    }
    if ((m = path.match(/^\/subscriptions\/([^/]+)$/))) {
      const id = m[1]!;
      if (method === 'PUT') {
        if (String(body.feed_url).includes('dead')) return this.err(502, 'upstream');
        const have = this.subscriptions.get(id) ?? [...this.subscriptions.values()].find((r) => r.value.feed_url === body.feed_url);
        if (this.deleted.has(id)) return this.err(404, 'not_found');
        if (have) return this.json(200, have.value);
        const value: Subscription = {
          id,
          kind: 'feed',
          feed_url: body.feed_url,
          site_url: null,
          title: body.title?.trim() || body.feed_url,
          folder: body.folder?.trim() || null,
          problem: null,
          created_at: this.now,
        };
        const row: Row<Subscription> = { value, rev: 0, clocks: {} };
        this.bump(row);
        this.subscriptions.set(id, row);
        return this.json(201, value);
      }
      if (method === 'PATCH') {
        const row = this.subscriptions.get(id);
        if (!row) return this.err(404, 'not_found');
        const { title, folder } = row.value;
        if (body.title != null) row.value = { ...row.value, title: body.title.trim() || row.value.feed_url };
        if (body.folder != null) row.value = { ...row.value, folder: body.folder.trim() || null };
        if (title !== row.value.title || folder !== row.value.folder) this.bump(row);
        return this.json(200, row.value);
      }
      if (method === 'DELETE') {
        const untouched = (d: Document) =>
          d.subscription_id === id && d.location === 'feed' && !d.tags.length && ![...this.highlights.values()].some((h) => h.value.document_id === d.id);
        if (this.subscriptions.has(id)) {
          for (const { value } of [...this.documents.values()]) if (untouched(value)) this.remove('document', value.id, this.documents);
        }
        return this.remove('subscription', id, this.subscriptions);
      }
    }
    return this.err(404, 'not_found');
  }

  /** A row as Kindle made it takes what a device still has of the person's. */
  private takeBack(row: Row<Highlight>, body: any): void {
    const { value, clocks } = row;
    if (value.source !== 'kindle') return;
    const took: Partial<Highlight> = {};
    if (clocks.note === value.highlighted_at && body.note?.trim() && body.note !== value.note) took.note = body.note;
    if (clocks.color === 0 && body.color !== value.color) took.color = body.color;
    if (clocks.tags === value.highlighted_at && !value.tags.length && body.tags?.length) took.tags = SimServer.tags(body.tags);
    if (!Object.keys(took).length) return;
    for (const field in took) clocks[field] = value.highlighted_at + 1;
    row.value = { ...value, ...took };
    this.bump(row);
  }

  private saveDocument(id: string, body: any): Response {
    if (String(body.url).includes('bad') || body.title?.trim().length > 500 || body.location === 'feed') return this.err(400, 'invalid');
    if (this.deleted.has(id)) return this.err(404, 'not_found');
    const known = this.documents.get(id);
    if (known) return this.json(200, known.value);
    const same = [...this.documents.values()].find((r) => r.value.url === body.url);
    if (same) {
      if (same.value.location === 'feed') {
        const tags = SimServer.tags(body.tags);
        this.lww(same, ['location', 'tags'], { location: body.location ?? 'inbox', tags: tags.length ? tags : undefined, at: body.at });
      }
      return this.json(200, same.value);
    }
    const value: Document = {
      id,
      kind: 'article',
      source: 'saved',
      subscription_id: null,
      url: body.url,
      title: body.title?.trim() || body.url,
      author: null,
      site_name: null,
      image_url: null,
      excerpt: 'Excerpt of ' + body.url,
      word_count: 100,
      published_at: null,
      content_id: 1,
      content_state: this.fetchesSlowly ? 'pending' : 'ready',
      location: body.location ?? 'inbox',
      seen: false,
      progress: 0,
      tags: SimServer.tags(body.tags),
      sort_at: this.clamp(body.at),
    };
    const at = value.sort_at;
    const row: Row<Document> = { value, rev: 0, clocks: { location: at, seen: at, progress: at, tags: at } };
    this.bump(row);
    this.documents.set(id, row);
    return this.json(201, value);
  }

  private returnBook(id: string, body: any): Response {
    if (this.deleted.has(id)) return this.err(404, 'not_found');
    const known = this.documents.get(id);
    if (known) {
      if (!known.value.tags.length && known.clocks.tags === known.value.sort_at && body.tags?.length) {
        known.value = { ...known.value, tags: SimServer.tags(body.tags) };
        this.bump(known);
      }
      return this.json(200, known.value);
    }
    const at = this.clamp(body.at);
    const value: Document = {
      id, kind: 'book', source: 'kindle', subscription_id: null, url: null, title: body.title, author: body.author ?? null, site_name: null,
      image_url: null, excerpt: '', word_count: 0, published_at: null, content_id: 1, content_state: 'none', location: 'archive', seen: false,
      progress: 0, tags: SimServer.tags(body.tags), sort_at: at,
    };
    const row: Row<Document> = { value, rev: 0, clocks: { location: at, seen: at, progress: at, tags: at } };
    this.bump(row);
    this.documents.set(id, row);
    return this.json(201, value);
  }

  patchDocument(id: string, body: PatchDocumentRequest): Row<Document> | undefined {
    const row = this.documents.get(id);
    if (!row) return undefined;
    const before = row.clocks.progress;
    const { location, seen, reading_position } = body;
    const progress = !reading_position || reading_position.content_id === row.value.content_id ? body.progress : undefined;
    this.lww(row, ['location', 'seen', 'progress', 'tags'], {
      at: body.at, location: location ?? undefined, seen: seen ?? undefined, progress: progress ?? undefined,
      tags: body.tags ? SimServer.tags(body.tags) : undefined,
    });
    if (row.clocks.progress !== before) {
      row.value.progress_at = progress ? row.clocks.progress : undefined;
      row.value.reading_position = reading_position ?? undefined;
    }
    return row;
  }

  /** The live document a highlight on `id` belongs to. A removed one comes back, or its newer copy is used. */
  private highlightable(id: string): Row<Document> | undefined {
    const row = this.documents.get(id) ?? this.removedDocuments.get(id);
    if (!row || this.documents.has(id)) return row;
    return [...this.documents.values()].find((r) => r.value.url && r.value.url === row.value.url) ?? row;
  }

  private comeBack(row: Row<Document>): void {
    const { id } = row.value;
    if (this.documents.has(id)) return;
    this.deleted.delete(id);
    this.tombs = this.tombs.filter((t) => t.id !== id);
    this.bump(row);
    this.documents.set(id, row);
  }

  private remove<T>(kind: Tomb['kind'], id: string, rows: Map<string, Row<T>>): Response {
    const row = rows.get(id);
    if (!row) return this.deleted.has(id) ? this.json(204) : this.err(404, 'not_found');
    if (kind === 'document') {
      for (const [hid, h] of [...this.highlights]) if (h.value.document_id === id) this.remove('highlight', hid, this.highlights);
    }
    if (kind === 'document') this.removedDocuments.set(id, this.documents.get(id)!);
    rows.delete(id);
    this.deleted.add(id);
    this.tombs.push({ rev: ++this.rev, kind, id });
    return this.json(204);
  }

  private sync(cursor: number, limit: number, bootstrapRev: number): Response {
    if (cursor > this.rev) return this.err(410, 'cursor_gone');
    type Item = { rev: number; change: unknown };
    const items: Item[] = [];
    for (const r of this.documents.values()) if (r.rev > cursor) items.push({ rev: r.rev, change: { type: 'document', document: r.value } });
    for (const r of this.highlights.values()) if (r.rev > cursor) items.push({ rev: r.rev, change: { type: 'highlight', highlight: r.value } });
    for (const r of this.subscriptions.values()) if (r.rev > cursor) items.push({ rev: r.rev, change: { type: 'subscription', subscription: r.value } });
    const neverHad = cursor === 0 ? this.rev : bootstrapRev;
    for (const t of this.tombs) if (t.rev > cursor && t.rev > neverHad) items.push({ rev: t.rev, change: { type: `${t.kind}_deleted`, id: t.id } });
    items.sort((a, b) => a.rev - b.rev);
    const page = items.slice(0, limit);
    const has_more = items.length > page.length;
    const last = page.at(-1)?.rev ?? cursor;
    return this.json(200, { changes: page.map((i) => i.change), cursor: has_more ? last : this.rev, has_more, rev: this.rev });
  }

  /** What an honest client should end up holding. */
  snapshot() {
    const sort = <T extends { id: string }>(xs: T[]) => xs.sort((a, b) => a.id.localeCompare(b.id));
    return {
      documents: sort([...this.documents.values()].map((r) => r.value)),
      highlights: sort([...this.highlights.values()].map((r) => r.value)),
      subscriptions: sort([...this.subscriptions.values()].map((r) => r.value)),
    };
  }

  /** The other device: change the server directly, as if from a laptop. */
  external = {
    patchDocument: (id: string, body: any) => void this.patchDocument(id, { at: this.now, ...body }),
    patchHighlight: (id: string, body: any) =>
      void this.route('PATCH', `/highlights/${id}`, new URLSearchParams(), { at: this.now, ...body }),
    deleteDocument: (id: string) => void this.remove('document', id, this.documents),
    deleteHighlight: (id: string) => void this.remove('highlight', id, this.highlights),
    saveDocument: (id: string, url: string) => void this.saveDocument(id, { url, at: this.now }),
    follow: (id: string, feed_url: string) => void this.route('PUT', `/subscriptions/${id}`, new URLSearchParams(), { feed_url }),
    finishFetch: (id: string) => {
      const row = this.documents.get(id)!;
      row.value = { ...row.value, content_state: 'ready' };
      this.bump(row);
    },
    book: (id: string, title: string, tags = ['kept']) => void this.returnBook(id, { title, tags, at: this.now }),
    fromKindle: (id: string, document_id: string, note = '') => {
      this.external.highlight(id, document_id, { quote: 'words', note });
      const row = this.highlights.get(id)!;
      row.value = { ...row.value, source: 'kindle' };
      row.clocks.color = 0;
    },
    highlight: (id: string, document_id: string, body: any = {}) =>
      void this.route('PUT', `/highlights/${id}`, new URLSearchParams(), { document_id, quote: id, at: this.now, ...body }),
  };
}

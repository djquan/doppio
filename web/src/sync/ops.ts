import type {
  CreateHighlightRequest,
  Document,
  Highlight,
  MarkSeenRequest,
  PatchDocumentRequest,
  PatchHighlightRequest,
  PatchSubscriptionRequest,
  ReturnBookRequest,
  SaveDocumentRequest,
  Subscription,
  SubscribeRequest,
} from '../api/types.ts';
import type { Expected } from '../api/client.ts';
import { wholeContext } from '../lib/highlight.ts';
import { applyTags } from '../lib/tags.ts';
import { mergeNote } from '../lib/notes.ts';
import { removeDocument, type Key, type Rows } from './rows.ts';

/** One API request waiting to be sent. The outbox is an ordered list of these. */
export type Op =
  | { type: 'saveDocument'; id: string; body: SaveDocumentRequest }
  | { type: 'returnBook'; id: string; body: ReturnBookRequest }
  | { type: 'patchDocument'; id: string; body: PatchDocumentRequest }
  | { type: 'markSeen'; body: MarkSeenRequest }
  | { type: 'deleteDocument'; id: string }
  | { type: 'putHighlight'; id: string; body: CreateHighlightRequest }
  | { type: 'patchHighlight'; id: string; body: PatchHighlightRequest }
  | { type: 'deleteHighlight'; id: string }
  | { type: 'putSubscription'; id: string; at: number; body: SubscribeRequest }
  | { type: 'patchSubscription'; id: string; body: PatchSubscriptionRequest }
  | { type: 'deleteSubscription'; id: string };

export type OpType = Op['type'];
export type OpOf<T extends OpType> = Extract<Op, { type: T }>;

export interface Req {
  method: 'PUT' | 'PATCH' | 'POST' | 'DELETE';
  path: string;
  body?: unknown;
}

interface OpDef<O extends Op> {
  /** How the person names what this request changes, for messages. */
  label: string;
  /** Does a 404 mean the work is already done? */
  gone404: boolean;
  request(op: O): Req;
  /** What the server answers when it took the request. */
  answer: Expected;
  /** The change shown at once, before the server has heard of it. */
  effect(rows: Rows, op: O): void;
  /** Rows the effect reads or writes, so they can be loaded first. */
  touches(op: O): Key[];
  /** Point the request at another row. */
  rewrite(op: O, from: string, to: string): O;
}

type Table = { [T in OpType]: OpDef<OpOf<T>> };

function hostOf(url: string): string | null {
  try {
    return new URL(url).hostname.replace(/^www\./, '');
  } catch {
    return null;
  }
}

function blankDocument(id: string, body: SaveDocumentRequest): Document {
  const host = hostOf(body.url);
  return {
    id,
    kind: 'article',
    source: 'saved',
    subscription_id: null,
    url: body.url,
    title: body.title?.trim() || body.url,
    author: null,
    site_name: host,
    image_url: null,
    excerpt: '',
    word_count: 0,
    published_at: null,
    content_id: 0,
    content_state: 'pending',
    location: body.location ?? 'inbox',
    seen: false,
    progress: 0,
    tags: body.tags ?? [],
    sort_at: body.at,
  };
}

/** Only move a percentage to a later timestamp if that reading reached it too.
 * Another device may have reset the article between the two visits. */
export function foldProgress(previous: PatchDocumentRequest, next: PatchDocumentRequest, article: boolean) {
  const merged = mergeProgress(previous, next, article);
  const later = previous.at > next.at ? previous : next;
  if (merged && previous.at !== next.at && merged.progress !== later.progress) return;
  return merged;
}

function mergeProgress(previous: PatchDocumentRequest, next: PatchDocumentRequest, article: boolean) {
  if (!previous.reading_position && !next.reading_position) return next;
  if (!article || !previous.progress || !next.progress || !next.reading_position ||
      previous.reading_position?.content_id !== next.reading_position.content_id) return;
  const latest = previous.at > next.at || (previous.at === next.at && previous.reading_position.offset > next.reading_position.offset)
    ? previous : next;
  return { ...latest, progress: Math.max(previous.progress, next.progress) };
}

function reading(doc: Document, patch: PatchDocumentRequest) {
  if (patch.progress == null || (patch.reading_position && patch.reading_position.content_id !== doc.content_id)) return {};
  const latest = mergeProgress({
    at: doc.progress_at ?? 0, progress: doc.progress, reading_position: doc.reading_position,
  }, patch, doc.kind === 'article') ?? patch;
  return { progress: latest.progress ?? doc.progress, progress_at: latest.progress ? latest.at : undefined, reading_position: latest.reading_position ?? undefined };
}

function patchedDocument(doc: Document, patch: PatchDocumentRequest): Document {
  return {
    ...doc,
    location: patch.location ?? doc.location,
    seen: patch.seen ?? doc.seen,
    ...reading(doc, patch),
    tags: applyTags(doc.tags, patch),
  };
}

function patchedHighlight(h: Highlight, patch: PatchHighlightRequest): Highlight {
  return {
    ...h,
    note: patch.note != null && patch.note_was != null ? mergeNote(h.note, patch.note_was, patch.note) : (patch.note ?? h.note),
    color: patch.color ?? h.color,
    tags: applyTags(h.tags, patch),
    ...(patch.reviewed_at != null && patch.reviewed_at > (h.reviewed_at ?? -1)
      ? { reviewed_at: patch.reviewed_at, review_interval_days: patch.review_interval_days }
      : {}),
  };
}

export const DOCUMENT = { id: 'string', location: 'string', content_id: 'number' } as const;
const HIGHLIGHT = { id: 'string', document_id: 'string', quote: 'string' } as const;
const SUBSCRIPTION = { id: 'string', feed_url: 'string' } as const;

const doc = (id: string): Key => ({ kind: 'document', id });
const hl = (id: string): Key => ({ kind: 'highlight', id });
const sub = (id: string): Key => ({ kind: 'subscription', id });

export const OPS: Table = {
  saveDocument: {
    label: 'saved page',
    gone404: false,
    answer: DOCUMENT,
    request: (op) => ({ method: 'PUT', path: `/documents/${op.id}`, body: op.body }),
    effect(rows, op) {
      if (!rows.documents.has(op.id)) rows.documents.set(op.id, blankDocument(op.id, op.body));
    },
    touches: (op) => [doc(op.id)],
    rewrite: (op) => op,
  },
  returnBook: {
    label: 'book',
    // A missing book would be created. A 404 means the server remembers a deletion.
    gone404: true,
    answer: DOCUMENT,
    request: (op) => ({ method: 'PUT', path: `/books/${op.id}`, body: op.body }),
    effect: () => {},
    touches: (op) => [doc(op.id)],
    rewrite: (op) => op,
  },
  patchDocument: {
    label: 'change to an article',
    gone404: false,
    answer: DOCUMENT,
    request: (op) => ({ method: 'PATCH', path: `/documents/${op.id}`, body: op.body }),
    effect(rows, op) {
      const d = rows.documents.get(op.id);
      if (d) rows.documents.set(op.id, patchedDocument(d, op.body));
    },
    touches: (op) => [doc(op.id)],
    rewrite: (op, from, to) => (op.id === from ? { ...op, id: to } : op),
  },
  markSeen: {
    label: 'seen marks',
    gone404: false,
    answer: 'nothing',
    request: (op) => ({ method: 'POST', path: '/documents/seen', body: op.body }),
    effect(rows, op) {
      for (const id of op.body.ids) {
        const d = rows.documents.get(id);
        if (d) rows.documents.set(id, { ...d, seen: op.body.seen ?? true });
      }
    },
    touches: (op) => op.body.ids.map(doc),
    rewrite: (op, from, to) => ({
      ...op,
      body: { ...op.body, ids: op.body.ids.map((i) => (i === from ? to : i)) },
    }),
  },
  deleteDocument: {
    label: 'deleted article',
    gone404: true,
    answer: 'nothing',
    request: (op) => ({ method: 'DELETE', path: `/documents/${op.id}` }),
    effect: (rows, op) => removeDocument(rows, op.id),
    touches: (op) => [doc(op.id)],
    rewrite: (op, from, to) => (op.id === from ? { ...op, id: to } : op),
  },
  putHighlight: {
    label: 'highlight',
    gone404: false,
    answer: HIGHLIGHT,
    request(op) {
      // Older readers could queue half a character at either edge of the context.
      const { anchor } = op.body;
      const body = anchor ? { ...op.body, anchor: { ...anchor, ...wholeContext(anchor) } } : op.body;
      return { method: 'PUT', path: `/highlights/${op.id}`, body };
    },
    effect(rows, op) {
      if (rows.highlights.has(op.id) || !rows.documents.has(op.body.document_id)) return;
      rows.highlights.set(op.id, {
        id: op.id,
        document_id: op.body.document_id,
        source: 'doppio',
        quote: op.body.quote,
        note: op.body.note ?? '',
        color: op.body.color ?? 'yellow',
        tags: op.body.tags ?? [],
        anchor: op.body.anchor ?? null,
        position: null,
        highlighted_at: op.body.at,
        reviewed_at: null,
      });
    },
    touches: (op) => [hl(op.id), doc(op.body.document_id)],
    rewrite: (op, from, to) =>
      op.body.document_id === from ? { ...op, body: { ...op.body, document_id: to } } : op,
  },
  patchHighlight: {
    label: 'change to a highlight',
    gone404: false,
    answer: HIGHLIGHT,
    request: (op) => ({ method: 'PATCH', path: `/highlights/${op.id}`, body: op.body }),
    effect(rows, op) {
      const h = rows.highlights.get(op.id);
      if (h) rows.highlights.set(op.id, patchedHighlight(h, op.body));
    },
    touches: (op) => [hl(op.id)],
    rewrite: (op, from, to) => (op.id === from ? { ...op, id: to } : op),
  },
  deleteHighlight: {
    label: 'deleted highlight',
    gone404: true,
    answer: 'nothing',
    request: (op) => ({ method: 'DELETE', path: `/highlights/${op.id}` }),
    effect: (rows, op) => void rows.highlights.delete(op.id),
    touches: (op) => [hl(op.id)],
    rewrite: (op, from, to) => (op.id === from ? { ...op, id: to } : op),
  },
  putSubscription: {
    label: 'followed feed',
    gone404: false,
    answer: SUBSCRIPTION,
    request: (op) => ({ method: 'PUT', path: `/subscriptions/${op.id}`, body: op.body }),
    effect(rows, op) {
      if (rows.subscriptions.has(op.id)) return;
      const s: Subscription = {
        id: op.id,
        kind: 'feed',
        feed_url: op.body.feed_url,
        site_url: null,
        title: op.body.title?.trim() || hostOf(op.body.feed_url) || op.body.feed_url,
        folder: op.body.folder?.trim() || null,
        problem: null,
        created_at: op.at,
      };
      rows.subscriptions.set(op.id, s);
    },
    touches: (op) => [sub(op.id)],
    rewrite: (op) => op,
  },
  patchSubscription: {
    label: 'change to a feed',
    gone404: false,
    answer: SUBSCRIPTION,
    request: (op) => ({ method: 'PATCH', path: `/subscriptions/${op.id}`, body: op.body }),
    effect(rows, op) {
      const s = rows.subscriptions.get(op.id);
      if (!s) return;
      const { title, folder } = op.body;
      rows.subscriptions.set(op.id, {
        ...s,
        title: title === undefined || title === null || title === '' ? s.title : title,
        folder: folder === undefined || folder === null ? s.folder : folder === '' ? null : folder,
      });
    },
    touches: (op) => [sub(op.id)],
    rewrite: (op, from, to) => (op.id === from ? { ...op, id: to } : op),
  },
  deleteSubscription: {
    label: 'unfollowed feed',
    gone404: true,
    answer: 'nothing',
    request: (op) => ({ method: 'DELETE', path: `/subscriptions/${op.id}` }),
    effect: (rows, op) => void rows.subscriptions.delete(op.id),
    touches: (op) => [sub(op.id)],
    rewrite: (op, from, to) => (op.id === from ? { ...op, id: to } : op),
  },
};

type Erased = OpDef<Op>;
const def = (op: Op): Erased => OPS[op.type] as unknown as Erased;

export const requestOf = (op: Op): Req => def(op).request(op);
export const labelOf = (op: Op): string => def(op).label;
export const touchesOf = (op: Op): Key[] => def(op).touches(op);
export const effectOf = (rows: Rows, op: Op): void => def(op).effect(rows, op);
export const rewriteOp = (op: Op, from: string, to: string): Op => def(op).rewrite(op, from, to);
export const answerOf = (op: Op): Expected => def(op).answer;
/** Does the patch change this field and nothing else? */
const changesOnly = (body: object, field: string, companion?: string): boolean =>
  field in body && Object.entries(body).every(([key, v]) => key === 'at' || key === companion || (key === field) === (v !== undefined));
export const isProgressOnly = (op: Op): op is OpOf<'patchDocument'> =>
  op.type === 'patchDocument' && changesOnly(op.body, 'progress', 'reading_position');
const isReviewOnly = (op: Op): boolean => op.type === 'patchHighlight' && changesOnly(op.body, 'reviewed_at', 'review_interval_days');

/** A 404 means the work is done, or that nobody misses it: a person never asked for their place or their review to be kept. */
export const goneIs404 = (op: Op): boolean => def(op).gone404 || isProgressOnly(op) || isReviewOnly(op);

/**
 * Show the server's rows with every pending request applied again on top, in order. A note edit
 * merges, so it must not run on a row that already shows it. `fromServer` names the highlights that
 * now hold the server's row.
 */
export function reapply(rows: Rows, pending: readonly Op[], fromServer: Iterable<string> = []): void {
  const bare = new Set(fromServer);
  for (const op of pending) {
    if (op.type === 'patchHighlight' && !bare.has(op.id)) continue;
    if (op.type === 'putHighlight' && !rows.highlights.has(op.id)) bare.add(op.id);
    effectOf(rows, op);
  }
}

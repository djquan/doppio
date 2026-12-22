import type { Change, Document, Highlight, Subscription } from '../api/types.ts';

/** A working set of replica rows. Pure functions in this folder mutate one of these. */
export interface Rows {
  documents: Map<string, Document>;
  highlights: Map<string, Highlight>;
  subscriptions: Map<string, Subscription>;
}

export function emptyRows(): Rows {
  return { documents: new Map(), highlights: new Map(), subscriptions: new Map() };
}

export type Key =
  | { kind: 'document'; id: string }
  | { kind: 'highlight'; id: string }
  | { kind: 'subscription'; id: string };

export function keyOf(change: Change): Key {
  switch (change.type) {
    case 'document':
      return { kind: 'document', id: change.document.id };
    case 'highlight':
      return { kind: 'highlight', id: change.highlight.id };
    case 'subscription':
      return { kind: 'subscription', id: change.subscription.id };
    case 'document_deleted':
      return { kind: 'document', id: change.id };
    case 'highlight_deleted':
      return { kind: 'highlight', id: change.id };
    case 'subscription_deleted':
      return { kind: 'subscription', id: change.id };
  }
}

export function removeDocument(rows: Rows, id: string): void {
  rows.documents.delete(id);
  for (const [hid, h] of rows.highlights) if (h.document_id === id) rows.highlights.delete(hid);
}

/** The server's word about a row replaces whatever the replica held. */
export function applyChange(rows: Rows, change: Change): void {
  switch (change.type) {
    case 'document':
      rows.documents.set(change.document.id, change.document);
      break;
    case 'highlight':
      rows.highlights.set(change.highlight.id, change.highlight);
      break;
    case 'subscription':
      rows.subscriptions.set(change.subscription.id, change.subscription);
      break;
    case 'document_deleted':
      removeDocument(rows, change.id);
      break;
    case 'highlight_deleted':
      rows.highlights.delete(change.id);
      break;
    case 'subscription_deleted':
      rows.subscriptions.delete(change.id);
      break;
  }
}

export function cloneRows(rows: Rows): Rows {
  return {
    documents: new Map(rows.documents),
    highlights: new Map(rows.highlights),
    subscriptions: new Map(rows.subscriptions),
  };
}

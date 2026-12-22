import type { Document } from '../api/types.ts';
import { app } from '../app/session.svelte.ts';
import { live, type Live } from '../app/live.svelte.ts';
import { getDocuments } from '../replica/queries.ts';
import { frozenOrder } from './frozen.svelte.ts';

export interface FrozenDocs {
  readonly rows: Document[];
  readonly incoming: number;
  refresh(): void;
}

/**
 * The documents of a place, in the order they had when the person arrived. A document that
 * leaves the place stays in its row, now with its new location, so the list never jumps.
 */
export function frozenDocs(members: Live<Document[]>, key: () => unknown): FrozenDocs {
  const frozen = frozenOrder(() => ({ ids: members.value.map((d) => d.id), ready: members.ready && app.status.ready }), key);
  const here = $derived(new Map(members.value.map((d) => [d.id, d])));
  const missing = $derived(frozen.order.filter((id) => !here.has(id)));
  const elsewhere = live(() => missing.join(','), (r) => getDocuments(r.db, missing), [] as Document[]);
  const lastSeen = new Map<string, Document>();
  $effect(() => {
    for (const d of members.value) lastSeen.set(d.id, d);
  });
  const rows = $derived.by(() => {
    const away = new Map(elsewhere.value.map((d) => [d.id, d]));
    return frozen.order.map((id) => here.get(id) ?? away.get(id) ?? lastSeen.get(id)).filter((d): d is Document => !!d);
  });
  return {
    get rows() {
      return rows;
    },
    get incoming() {
      return frozen.incoming;
    },
    refresh: () => frozen.refresh(),
  };
}

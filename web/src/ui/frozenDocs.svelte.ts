import type { Document } from '../api/types.ts';
import { app } from '../app/session.svelte.ts';
import { live, type Live } from '../app/live.svelte.ts';
import { findDocument } from '../replica/queries.ts';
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
  const elsewhere = live(() => missing.join(','), (r) => Promise.all(missing.map(async (id) => [id, await findDocument(r.db, id)] as const)), []);
  const lastSeen = new Map<string, Document>();
  $effect(() => {
    for (const d of members.value) lastSeen.set(d.id, d);
  });
  const rows = $derived.by(() => {
    const away = new Map(elsewhere.value);
    const found = frozen.order.map((id) => here.get(id) ?? away.get(id) ?? lastSeen.get(id)).filter((d): d is Document => !!d);
    // A saved page that turned out to be here already takes its temporary row's place, once.
    return [...new Map(found.map((d) => [d.id, d])).values()];
  });
  return {
    get rows() {
      return rows;
    },
    get incoming() {
      if (frozen.incoming === 0) return 0;
      const shown = new Set(rows.map((d) => d.id));
      return members.value.filter((d) => !shown.has(d.id)).length;
    },
    refresh: () => frozen.refresh(),
  };
}

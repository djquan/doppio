/**
 * Keeps a list in the order it had when the person arrived. Things that arrive later wait
 * behind a "show" button, and things that leave stay in place until the person refreshes.
 */
export interface Frozen {
  readonly order: string[];
  /** Ids that now belong in the list but are not shown yet. */
  readonly incoming: number;
  refresh(): void;
}

export function frozenOrder(ids: () => { ids: string[]; ready: boolean }, key: () => unknown): Frozen {
  let order = $state.raw<string[]>([]);
  let adopted = $state(false);
  let lastKey: unknown = undefined;
  const latest = $derived(ids());

  $effect(() => {
    const k = key();
    if (k !== lastKey) {
      lastKey = k;
      adopted = false;
      order = [];
    }
    const { ids: now, ready } = latest;
    if (!adopted && ready) {
      order = now;
      adopted = true;
    } else if (adopted && order.length === 0 && now.length > 0) {
      order = now;
    }
  });

  const incoming = $derived.by(() => {
    if (!adopted) return 0;
    const shown = new Set(order);
    return latest.ids.filter((id) => !shown.has(id)).length;
  });

  return {
    get order() {
      return order;
    },
    get incoming() {
      return incoming;
    },
    refresh() {
      order = latest.ids;
    },
  };
}

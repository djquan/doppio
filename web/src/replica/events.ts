/** Tells screens that the replica changed, in this tab and in the others. */
export type Scope = 'counts' | 'documents' | 'highlights' | 'subscriptions' | 'content' | 'pins' | 'outbox' | 'recovered' | 'first-sync';

export interface Bus {
  emit(scopes: Scope[]): void;
  listen(fn: (scopes: Scope[]) => void): () => void;
  close(): void;
}

export function createBus(userId: string): Bus {
  const local = new Set<(s: Scope[]) => void>();
  const channel = typeof BroadcastChannel === 'function' ? new BroadcastChannel(`doppio-replica-${userId}`) : null;
  channel?.addEventListener('message', (e: MessageEvent<Scope[]>) => {
    for (const fn of local) fn(e.data);
  });
  return {
    emit(scopes) {
      for (const fn of local) fn(scopes);
      channel?.postMessage(scopes);
    },
    listen(fn) {
      local.add(fn);
      return () => void local.delete(fn);
    },
    close() {
      local.clear();
      channel?.close();
    },
  };
}

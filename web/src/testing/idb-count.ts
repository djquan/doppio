/** What a piece of work asked of IndexedDB. The database itself works as always. */
export interface IdbCount {
  requests: number;
  /** Values that were read, by store. Each one is a copy in memory. */
  read: Record<string, number>;
}

const METHODS = ['get', 'getAll', 'getKey', 'getAllKeys', 'count', 'put', 'add', 'delete', 'openCursor', 'openKeyCursor'] as const;

export async function countIdb(work: () => Promise<unknown>): Promise<IdbCount> {
  const seen: IdbCount = { requests: 0, read: {} };
  const undo: (() => void)[] = [];
  for (const proto of [IDBObjectStore.prototype, IDBIndex.prototype] as unknown as Record<string, unknown>[]) {
    for (const name of METHODS) {
      const plain = proto[name] as ((...args: unknown[]) => IDBRequest) | undefined;
      if (!plain) continue;
      proto[name] = function (this: IDBObjectStore | IDBIndex, ...args: unknown[]) {
        const store = this instanceof IDBIndex ? this.objectStore.name : this.name;
        const request = plain.apply(this, args);
        seen.requests += 1;
        if (['get', 'getAll', 'openCursor'].includes(name)) {
          // A cursor succeeds once for each value.
          request.addEventListener('success', () => {
            const values = Array.isArray(request.result) ? request.result.length : request.result ? 1 : 0;
            seen.read[store] = (seen.read[store] ?? 0) + values;
          });
        }
        return request;
      };
      undo.push(() => void (proto[name] = plain));
    }
  }
  try {
    await work();
  } finally {
    for (const put of undo) put();
  }
  return seen;
}

import type { Db } from '../replica/db.ts';

type Store = Parameters<Db['get']>[0];

/** The same database, which says the store of every read before the read starts. */
export function watched(db: Db, on: (store: Store) => void): Db {
  return new Proxy(db, {
    get(target, name) {
      const member: unknown = Reflect.get(target, name);
      if (typeof member !== 'function') return member;
      return (...args: [Store | Store[], ...unknown[]]) => {
        [args[0]].flat().forEach(on);
        return member.apply(target, args);
      };
    },
  });
}

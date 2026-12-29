import { expect, it } from 'vitest';
import { emptyFilter } from '../lib/filters.ts';
import { uuidv7 } from '../lib/uuid.ts';
import { openReplica } from './db.ts';
import { changeFilter, savedFilters } from './filters.ts';

it('two tabs can save filters independently and a name collision cannot overwrite a search', async () => {
  const id = uuidv7();
  const first = await openReplica(id);
  const second = await openReplica(id);
  const other = await openReplica(uuidv7());
  try {
    await Promise.all([
      changeFilter(first, 'morning', { ...emptyFilter, words: 'coffee' }),
      changeFilter(second, 'evening', { ...emptyFilter, words: 'music' }),
    ]);
    expect(await changeFilter(first, 'morning', { ...emptyFilter, words: 'tea' })).toBeNull();
    const all = await savedFilters(second);
    expect(all.map((v) => v.name).sort()).toEqual(['evening', 'morning']);
    expect(all.find((v) => v.name === 'morning')?.filter.words).toBe('coffee');
    expect(await savedFilters(other)).toEqual([]);
    await changeFilter(second, 'evening', null);
    expect((await savedFilters(first)).map((v) => v.name)).toEqual(['morning']);
    expect(await first.count('outbox')).toBe(0);
  } finally {
    first.close();
    second.close();
    other.close();
  }
});

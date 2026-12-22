import { describe, expect, it } from 'vitest';
import { hrefFor, parseRoute, type Route } from './router.ts';

const samples: Route[] = [
  { name: 'list', place: 'later' },
  { name: 'feed' },
  { name: 'feed', sub: 'abc' },
  { name: 'read', id: 'x1', highlight: 'h1' },
  { name: 'highlights', tag: 'to read' },
  { name: 'search', q: 'a b&c' },
  { name: 'settings', tab: 'account' },
  { name: 'join', code: 'k-1' },
];

describe('routes', () => {
  it.each(samples)('round trips %j', (r) => {
    expect(parseRoute(hrefFor(r))).toEqual(
      r.name === 'feed' && !r.sub ? { name: 'feed', sub: undefined } : r.name === 'read' ? expect.objectContaining(r) : r,
    );
  });
  it('opens a screen for an address with a stray percent sign', () => {
    expect(parseRoute('#/%')).toEqual({ name: 'list', place: 'inbox' });
    expect(parseRoute('#/join/50%')).toEqual({ name: 'join', code: '50%' });
    expect(parseRoute('#/search?q=50%')).toEqual({ name: 'search', q: '50%' });
  });
  it('opens the inbox by default and for unknown places', () => {
    expect(parseRoute('')).toEqual({ name: 'list', place: 'inbox' });
    expect(parseRoute('#/nowhere')).toEqual({ name: 'list', place: 'inbox' });
  });
});

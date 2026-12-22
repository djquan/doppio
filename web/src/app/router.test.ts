import { describe, expect, it } from 'vitest';
import { hrefFor, parseRoute, shareToRoute, type Route } from './router.ts';

const samples: Route[] = [
  { name: 'list', place: 'later' },
  { name: 'feed' },
  { name: 'feed', sub: 'abc' },
  { name: 'read', id: 'x1', highlight: 'h1' },
  { name: 'highlights', tag: 'to read' },
  { name: 'search', q: 'a b&c' },
  { name: 'settings', tab: 'account' },
  { name: 'join', code: 'k-1' },
  { name: 'save', url: 'https://a.test/p?x=1&y=2', title: 'T' },
];

describe('routes', () => {
  it.each(samples)('round trips %j', (r) => {
    expect(parseRoute(hrefFor(r))).toEqual(
      r.name === 'feed' && !r.sub ? { name: 'feed', sub: undefined } : r.name === 'save' || r.name === 'read' ? expect.objectContaining(r) : r,
    );
  });
  it('opens the inbox by default and for unknown places', () => {
    expect(parseRoute('')).toEqual({ name: 'list', place: 'inbox' });
    expect(parseRoute('#/nowhere')).toEqual({ name: 'list', place: 'inbox' });
  });
});

describe('shareToRoute', () => {
  it('takes the address from url, or from text as Android sends it', () => {
    expect(shareToRoute('?url=https%3A%2F%2Fa.test%2F1')).toMatchObject({ url: 'https://a.test/1' });
    expect(shareToRoute('?title=Hello&text=Read%20this%20https%3A%2F%2Fa.test%2F2%20now')).toMatchObject({
      url: 'https://a.test/2',
      title: 'Hello',
    });
    expect(shareToRoute('?title=x')).toBeNull();
  });
});

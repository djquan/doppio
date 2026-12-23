import { expect, it } from 'vitest';
import { pageKey } from './page-key.ts';

it('ignores the fragment, click tracking and the case of the host', () => {
  const key = pageKey('https://a.test/Post?id=1');
  expect(pageKey('https://A.test/Post?id=1#part')).toBe(key);
  expect(pageKey('https://a.test/Post?utm_source=x&id=1&fbclid=y')).toBe(key);
  expect(pageKey('https://a.test/post?id=1')).not.toBe(key);
  expect(pageKey('https://a.test/Post?id=2')).not.toBe(key);
});
it('keeps a fragment that a site routes by', () => {
  for (const route of ['#/notes/7', '#!notes', '#inbox/18c2']) {
    expect(pageKey(`https://a.test/app${route}`)).toBe(`https://a.test/app${route}`);
  }
  expect(pageKey('https://a.test/p#:~:text=and/or')).toBe('https://a.test/p');
});
it('returns what is not an address as it is', () => expect(pageKey('nonsense')).toBe('nonsense'));

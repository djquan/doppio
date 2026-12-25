import { describe, expect, it } from 'vitest';
import { sharedPage } from './share.ts';

const share = (params: Record<string, string>) => sharedPage(`?${new URLSearchParams(params)}`);

describe('sharedPage', () => {
  it('takes the address from url, or from text as Android sends it', () => {
    expect(share({ url: 'https://a.test/1' })).toEqual({ url: 'https://a.test/1', title: undefined });
    expect(share({ title: 'Hello', text: 'Read this https://a.test/2 now' })).toEqual({ url: 'https://a.test/2', title: 'Hello' });
    expect(share({ text: 'https://a.test/3?x=1&y=2#part' })?.url).toBe('https://a.test/3?x=1&y=2#part');
  });
  it('leaves out the punctuation around an address but keeps its own', () => {
    expect(share({ text: '"Ink" (https://a.test/ink).' })?.url).toBe('https://a.test/ink');
    expect(share({ text: 'See https://a.test/Ink_(pen), please' })?.url).toBe('https://a.test/Ink_(pen)');
    expect(share({ text: '\u201chttps://a.test/q\u201d' })?.url).toBe('https://a.test/q');
  });
  it('keeps nested parentheses when a share ends with extra punctuation', () => {
    const url = 'https://a.test/Ink_(pen_(blue))';
    expect(share({ title: `See (${url}${').'.repeat(2048)}` })).toEqual({ url, title: undefined });
    expect(share({ text: `${url}.)]!?` })?.url).toBe(url);
    expect(share({ text: 'https://a.test/unfinished_(word.' })?.url).toBe('https://a.test/unfinished_(word');
  });
  it('does not use an address as the title', () => {
    expect(share({ title: 'https://a.test/4', text: 'https://a.test/4' })).toEqual({ url: 'https://a.test/4', title: undefined });
  });
  it('tells a share without an address from no share at all', () => {
    expect(share({ text: 'just a thought' })?.url).toBe('');
    expect(sharedPage('')).toBeNull();
    expect(sharedPage('?utm_source=x')).toBeNull();
  });
});

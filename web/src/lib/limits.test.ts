import { describe, expect, it } from 'vitest';
import { badTags, clip, countChars, MAX, pageAddress, tooLong } from './limits.ts';

const EMOJI = '\u{1F600}';

describe('limits', () => {
  it('counts an emoji as one character, as the server does', () => {
    expect(countChars(`a${EMOJI}b`)).toBe(3);
    expect(tooLong('tag', EMOJI.repeat(64))).toBe('');
    expect(tooLong('tag', EMOJI.repeat(65))).toBe('A tag can have at most 64 characters. This one has 65.');
  });
  it('takes text of exactly the limit and refuses one more', () => {
    for (const what of ['note', 'quote', 'tag', 'saveTitle', 'feedName', 'folder'] as const) {
      expect(tooLong(what, 'x'.repeat(MAX[what]))).toBe('');
      expect(tooLong(what, 'x'.repeat(MAX[what] + 1))).not.toBe('');
    }
  });
  it('refuses a tag that is too long and a list with too many', () => {
    expect(badTags(['ok', 'x'.repeat(65)])).toContain('at most 64 characters');
    expect(badTags(Array.from({ length: 50 }, (_, i) => `t${i}`))).toBe('');
    expect(badTags(Array.from({ length: 51 }, (_, i) => `t${i}`))).toBe('There can be at most 50 tags.');
  });
  it('clips without cutting an emoji in half', () => {
    expect(clip(EMOJI.repeat(5), 3)).toBe(EMOJI.repeat(3));
    expect(clip('short', 500)).toBe('short');
  });
  it('takes web addresses and nothing else', () => {
    expect(pageAddress(' https://a.test/x ')).toEqual({ href: 'https://a.test/x' });
    for (const bad of ['', 'a.test', 'ftp://a.test', 'javascript:alert(1)', 'https://me:pw@a.test', 'https://me@a.test']) {
      expect(pageAddress(bad), bad).toHaveProperty('problem');
    }
  });
});

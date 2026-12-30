import { describe, expect, it } from 'vitest';
import { age, ago, host, plural, progressLabel, readingTime, siteOf, urlIn } from './format.ts';

describe('format', () => {
  it('never rounds unfinished reading to zero or complete', () => {
    expect(progressLabel(0.001)).toBe('<1% read');
    expect(progressLabel(0.558)).toBe('56% read');
    expect(progressLabel(0.999)).toBe('>99% read');
  });

  it('names ages briefly', () => {
    const now = 10_000_000_000;
    expect(age(now - 5_000, now)).toBe('now');
    expect(age(now - 5 * 60_000, now)).toBe('5 min');
    expect(age(now - 3 * 3_600_000, now)).toBe('3 h');
    expect(age(now - 2 * 86_400_000, now)).toBe('2 d');
  });
  it('says how long ago, or names the date once it is a date', () => {
    const now = Date.UTC(2026, 11, 22, 12);
    expect(ago(now - 5_000, now)).toBe('just now');
    expect(ago(now - 3 * 3_600_000, now)).toBe('3 h ago');
    expect(ago(now - 29 * 86_400_000, now)).toBe('29 d ago');
    expect(ago(Date.UTC(2002, 3, 4, 12), now)).toBe(age(Date.UTC(2002, 3, 4, 12), now));
    expect(ago(Date.UTC(2002, 3, 4, 12), now)).toContain('2002');
  });
  it('reads hosts', () => {
    expect(host('https://www.example.com/a')).toBe('example.com');
    expect(host(null)).toBe('');
    expect(host('nonsense')).toBe('');
  });
  it('names where a document is from, or else what it is', () => {
    expect(siteOf({ site_name: 'A Site', url: 'https://b.test/x', kind: 'pdf' })).toBe('A Site');
    expect(siteOf({ url: 'https://b.test/x.pdf', kind: 'pdf' })).toBe('b.test');
    expect([siteOf({ kind: 'pdf' }), siteOf({ kind: 'book' }), siteOf({ kind: 'article' })]).toEqual(['PDF', 'Book', '']);
  });
  it('estimates reading time and pluralises', () => {
    expect(readingTime(2300)).toBe('10 min read');
    expect(readingTime(0)).toBe('');
    expect(readingTime(90_000)).toBe('7 h read');
    expect(plural(1, 'item')).toBe('1 item');
    expect(plural(3, 'item')).toBe('3 items');
  });
  it('accepts only a bare address when pasting', () => {
    expect(urlIn(' https://a.test/x ')).toBe('https://a.test/x');
    expect(urlIn('see https://a.test')).toBeNull();
  });
});

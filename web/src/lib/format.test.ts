import { describe, expect, it } from 'vitest';
import { age, host, plural, readingTime, urlIn } from './format.ts';

describe('format', () => {
  it('names ages briefly', () => {
    const now = 10_000_000_000;
    expect(age(now - 5_000, now)).toBe('now');
    expect(age(now - 5 * 60_000, now)).toBe('5 min');
    expect(age(now - 3 * 3_600_000, now)).toBe('3 h');
    expect(age(now - 2 * 86_400_000, now)).toBe('2 d');
  });
  it('reads hosts', () => {
    expect(host('https://www.example.com/a')).toBe('example.com');
    expect(host(null)).toBe('');
    expect(host('nonsense')).toBe('');
  });
  it('estimates reading time and pluralises', () => {
    expect(readingTime(2300)).toBe('10 min read');
    expect(readingTime(0)).toBe('');
    expect(plural(1, 'item')).toBe('1 item');
    expect(plural(3, 'item')).toBe('3 items');
  });
  it('accepts only a bare address when pasting', () => {
    expect(urlIn(' https://a.test/x ')).toBe('https://a.test/x');
    expect(urlIn('see https://a.test')).toBeNull();
  });
});

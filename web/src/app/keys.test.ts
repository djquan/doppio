import { describe, expect, it } from 'vitest';
import { BINDINGS, createMatcher } from './keys.ts';

describe('the key table', () => {
  it('has no two bindings for the same keys in one scope', () => {
    const seen = new Set<string>();
    for (const b of BINDINGS) {
      const id = `${b.scope}:${b.keys}`;
      expect(seen.has(id), id).toBe(false);
      seen.add(id);
    }
  });
  it('gives every binding a label for the help screen', () => {
    for (const b of BINDINGS) expect(b.label.length).toBeGreaterThan(3);
  });
});

describe('matcher', () => {
  it('prefers the screen scope over everywhere', () => {
    const m = createMatcher();
    expect((m.press('j', ['list', 'everywhere']) as { label: string }).label).toBe('Next item');
    expect((m.press('j', ['reader', 'everywhere']) as { label: string }).label).toBe('Next paragraph');
  });
  it('waits after g and then goes', () => {
    const m = createMatcher();
    expect(m.press('g', ['list', 'everywhere'])).toBe('wait');
    expect((m.press('l', ['list', 'everywhere']) as { keys: string }).keys).toBe('g l');
  });
  it('forgets the prefix after a pause, and after any other key', () => {
    let t = 0;
    const m = createMatcher(BINDINGS, () => t);
    m.press('g', ['everywhere']);
    t = 5000;
    expect(m.press('a', ['everywhere'])).toBeNull();
    m.press('g', ['everywhere']);
    m.press('x', ['everywhere']);
    expect((m.press('l', ['list', 'everywhere']) as { keys: string }).keys).toBe('l');
  });
  it('does nothing for keys it does not know', () => {
    expect(createMatcher().press('z', ['list', 'everywhere'])).toBeNull();
  });
});

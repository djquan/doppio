import { describe, expect, it } from 'vitest';
import { BINDINGS, createMatcher, keyLabel, keyOf } from './keys.ts';

describe('the key table', () => {
  it('has no two bindings for the same keys in one scope', () => {
    const seen = new Set<string>();
    for (const b of BINDINGS) {
      for (const key of [b.keys, b.also].filter(Boolean)) {
        const id = `${b.scope}:${key}`;
        expect(seen.has(id), id).toBe(false);
        seen.add(id);
      }
    }
  });
  it('gives every binding a label for the help screen', () => {
    for (const b of BINDINGS) expect(b.label.length).toBeGreaterThan(3);
  });
});

describe('key names', () => {
  it('goes by Shift, not by Caps Lock', () => {
    expect(keyOf({ key: 'M', shiftKey: false })).toBe('m');
    expect(keyOf({ key: 'm', shiftKey: true })).toBe('M');
    expect(keyOf({ key: 'M', shiftKey: true })).toBe('M');
    expect(keyOf({ key: '?', shiftKey: true })).toBe('?');
    expect(keyOf({ key: 'ArrowDown', shiftKey: false })).toBe('ArrowDown');
    expect(keyOf({ key: ' ', shiftKey: false })).toBe('Space');
    expect(createMatcher().press(keyOf({ key: ' ', shiftKey: true }), ['reader'])).toBeNull();
  });
  it('spells out Shift and draws the arrows', () => {
    expect(keyLabel('M')).toEqual(['Shift+M']);
    expect(keyLabel('ArrowDown')).toEqual(['↓']);
    expect(keyLabel('g i')).toEqual(['g', 'i']);
  });
});

describe('matcher', () => {
  it('prefers the screen scope over everywhere', () => {
    const m = createMatcher();
    expect((m.press('j', ['list', 'everywhere']) as { label: string }).label).toBe('Next item');
    expect((m.press('j', ['reader', 'everywhere']) as { label: string }).label).toBe('Next article');
    expect((m.press('ArrowDown', ['list', 'everywhere']) as { label: string }).label).toBe('Next item');
    expect((m.press('ArrowDown', ['reader', 'everywhere']) as { label: string }).label).toBe('Next paragraph');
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
    expect(createMatcher().press('x', ['list', 'everywhere'])).toBeNull();
  });
});

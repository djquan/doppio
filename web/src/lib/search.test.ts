import { describe, expect, it } from 'vitest';
import { scanLocal, snippet, terms } from './search.ts';
import { makeDoc, makeHighlight } from '../testing/factories.ts';

const doc = (id: string, title: string, excerpt = '') => makeDoc({ id, title, excerpt });
const hl = (id: string, document_id: string, quote: string, note = '') => makeHighlight({ id, document_id, quote, note });

describe('scanLocal', () => {
  const docs = [doc('1', 'Espresso machines compared', 'Pressure and boilers'), doc('2', 'Tea', 'Leaves')];
  const hs = [hl('h', '2', 'A cup of Espresso is small', 'note about tea')];
  it('needs every word, in any order, ignoring case', () => {
    expect(scanLocal(docs, hs, 'COMPARED espresso').map((h) => h.type)).toEqual(['document']);
  });
  it('finds highlights by quote and by note, with the title of their document', () => {
    const hits = scanLocal(docs, hs, 'espresso');
    expect(hits.map((h) => h.type)).toEqual(['document', 'highlight']);
    expect(hits[1]).toMatchObject({ document_title: 'Tea' });
    expect(scanLocal(docs, hs, 'about tea')).toHaveLength(1);
  });
  it('finds words by their start, as the server does, and not by what is inside them', () => {
    expect(scanLocal(docs, hs, 'press')).toHaveLength(1);
    expect(scanLocal(docs, hs, 'resso')).toEqual([]);
  });
  it('does not mind accents or punctuation', () => {
    const cafe = [doc('3', 'Le Cafe\u0301, d\u2019apr\u00e8s moi')];
    for (const q of ['cafe', 'CAF\u00c9', "d'apres", 'moi!']) expect(scanLocal(cafe, [], q), q).toHaveLength(1);
  });
  it('returns nothing for an empty query', () => {
    expect(scanLocal(docs, hs, '  ')).toEqual([]);
  });
});

describe('snippet', () => {
  it('marks matches and trims long text with ellipses', () => {
    const text = 'x'.repeat(200) + ' needle ' + 'y'.repeat(200);
    const parts = snippet(text, terms('needle'));
    expect(parts.find((p) => p.matched)?.text).toBe('needle');
    expect(parts[0]!.text).toBe('…');
    expect(parts.at(-1)!.text).toBe('…');
  });
  it('marks whole words, and not the letters inside others', () => {
    const parts = snippet('Pulled together, so that the pour is the\u0301 same as theirs', terms('the'));
    expect(parts.filter((p) => p.matched).map((p) => p.text)).toEqual(['the', 'th\u00e9', 'theirs']);
  });
  it('cuts between words', () => {
    const text = 'several words that go on '.repeat(12) + 'needle ' + 'and many more after it '.repeat(12);
    const whole = snippet(text, terms('needle')).map((p) => p.text).join('');
    const inner = whole.replace(/^…|…$/g, '');
    expect(whole).toMatch(/^….*needle.*…$/);
    expect(` ${text} `).toContain(` ${inner} `);
  });
  it('puts together to the text it came from', () => {
    const text = 'Short, and all of it is there.';
    expect(snippet(text, terms('all there')).map((p) => p.text).join('')).toBe(text);
    expect(snippet(text, terms('absent'))).toEqual([{ text, matched: false }]);
  });
});

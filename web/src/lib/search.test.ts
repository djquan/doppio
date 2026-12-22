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
});

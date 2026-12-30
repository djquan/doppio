import { describe, expect, it } from 'vitest';
import { scanLocal, snippet, terms } from './search.ts';
import { makeDoc, makeHighlight } from '../testing/factories.ts';

const doc = (id: string, title: string, excerpt = '') => makeDoc({ id, title, excerpt });
const hl = (id: string, document_id: string, quote: string, note = '') => makeHighlight({ id, document_id, quote, note });

describe('scanLocal', () => {
  const docs = [doc('1', 'Espresso machines compared', 'Pressure and boilers'), doc('2', 'Tea', 'Leaves')];
  const hs = [hl('h', '2', 'A cup of Espresso is small', 'note about tea')];
  it('stops reading as soon as the requested number of hits is reached', async () => {
    function* pages() {
      yield docs;
      throw new Error('read beyond the last result');
    }
    expect(await scanLocal(pages(), [hs], 'espresso', 1)).toMatchObject([{ type: 'document' }]);
    expect(await scanLocal(pages(), [hs], 'espresso', 0)).toEqual([]);
  });

  it('keeps matches from earlier batches when a later highlight matches', async () => {
    const hits = await scanLocal([[docs[1]!], [docs[0]!]], [[], hs], 'espresso');
    expect(hits).toMatchObject([{ type: 'document' }, { type: 'highlight', highlight: { document_id: '2' } }]);
  });

  it('needs every word, in any order, ignoring case', async () => {
    expect((await scanLocal([docs], [hs], 'COMPARED espresso')).map((h) => h.type)).toEqual(['document']);
  });
  it('finds highlights by quote and by note', async () => {
    const hits = await scanLocal([docs], [hs], 'espresso');
    expect(hits.map((h) => h.type)).toEqual(['document', 'highlight']);
    expect(hits[1]).toMatchObject({ highlight: { document_id: '2' } });
    expect(await scanLocal([docs], [hs], 'about tea')).toHaveLength(1);
  });
  it('finds words by their start, as the server does, and not by what is inside them', async () => {
    expect(await scanLocal([docs], [hs], 'press')).toHaveLength(1);
    expect(await scanLocal([docs], [hs], 'resso')).toEqual([]);
  });
  it('does not mind accents or punctuation', async () => {
    const cafe = [doc('3', 'Le Cafe\u0301, d\u2019apr\u00e8s moi')];
    for (const q of ['cafe', 'CAF\u00c9', "d'apres", 'moi!']) expect(await scanLocal([cafe], [], q), q).toHaveLength(1);
  });
  it.each([
    ['हिन्दी', 'मुझे हिन्दी पसंद है', 'सुबह की चाय और नदी के किनारे का दृश्य हमने देखा'],
    ['กิน', 'เขาชอบกินข้าว', 'กาแฟกับน้ำ'],
    ['咖啡', '我喜欢喝咖啡', '我喜欢喝茶'],
    ['コーヒー', '美味しいコーヒーの淹れ方', '美味しいお茶の淹れ方'],
    ['ガイド', '東京ガイド', 'カイト'],
    ['박물관', '국립중앙박물관', '국립중앙도서관'],
    ['iphone', '私はiPhoneを買う', '私はsmartphoneを買う'],
    ['ΦΩΣ', 'ΦΩΣΦΟΡΟΣ', 'ΑΦΩΣ'],
    ['ΛΟΓΟΣ', 'ο λόγος', 'ο διάλογος'],
    ['coffee', '\u2615\ufe0fcoffee break', 'decoffee'],
    ['first', '1\ufe0f\u20e3First step', 'headfirst'],
    ['\u2615\ufe0fcoffee', 'coffee break', 'tea break'],
  ])('finds %s in "%s" and not in "%s"', async (q, title, other) => {
    const hits = await scanLocal([[doc('1', title), doc('2', other)]], [], q);
    expect(hits.map((h) => h.type === 'document' && h.document.id)).toEqual(['1']);
  });
  it('returns nothing for a query of signs only', async () => {
    expect(await scanLocal([docs], [hs], '\u2615\ufe0f ?')).toEqual([]);
  });
  it('returns nothing for an empty query', async () => {
    expect(await scanLocal([docs], [hs], '  ')).toEqual([]);
  });

  it('uses the first twelve words of a pasted passage and keeps whole Unicode characters', async () => {
    const long = '𐐀'.repeat(50_000);
    const word = '𐐀'.repeat(64);
    expect(terms(long)).toEqual([word.toLowerCase()]);
    expect(await scanLocal([[doc('1', word)]], [], long)).toHaveLength(1);
    expect(await scanLocal([docs], [], 'espresso '.repeat(12) + 'absent')).toHaveLength(1);
    expect(await scanLocal([docs], [], 'espresso '.repeat(11) + 'absent')).toEqual([]);
  });
});

describe('snippet', () => {
  it('keeps an entire Unicode character on each edge of a passage without spaces', () => {
    const text = '前🦉' + '木'.repeat(69) + '針' + '川'.repeat(138) + '🔖後';
    const parts = snippet(text, terms('針'));
    expect(parts.map((p) => p.text).join('')).toBe('…' + text.slice(1, -1) + '…');
    expect(parts.filter((p) => p.matched).map((p) => p.text)).toEqual(['針']);
  });
  it('shows the matching tag or author in place of an unrelated excerpt or private note', async () => {
    const paper = makeDoc({ title: 'A river', author: 'Tidal pool', excerpt: 'Another topic' });
    const mark = makeHighlight({ quote: 'A walk', note: 'A personal thought', tags: ['tidal'] });
    const hits = await scanLocal([[paper]], [[mark]], 'tidal');
    expect(hits.map((hit) => hit.snippet.map((part) => part.text).join(''))).toEqual(['Tidal pool', 'tidal']);
    expect(hits.map((hit) => hit.snippet.find((part) => part.matched)?.text)).toEqual(['Tidal', 'tidal']);
  });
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
  it('marks only the words asked for where words have no spaces between them', () => {
    const marked = (text: string, q: string) => snippet(text, terms(q)).filter((p) => p.matched).map((p) => p.text);
    expect(marked('我喜欢喝咖啡和茶', '咖啡')).toEqual(['咖啡']);
    expect(marked('私はiPhoneを買う', 'iph')).toEqual(['iPhone']);
    expect(marked('मुझे हिन्दी पसंद है', 'हिन्')).toEqual(['हिन्दी']);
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

import { expect, it } from 'vitest';
import { makeDoc, makeHighlight } from '../testing/factories.ts';
import { exportHighlights } from './exportHighlights.ts';

it('keeps quotes, tags and personal notes literal in Markdown', async () => {
  const doc = makeDoc({ title: 'Rain\r\n# river', author: 'A & B' });
  const items = [makeHighlight({
    quote: 'One\r\n<img src=x>\n![track](https://example.org)',
    note: 'Look here\n\n1. **two**', tags: ['sea', '[link]'],
  })];
  const md = await exportHighlights([{ doc, items }], 'md', false).text();
  expect(md).toContain('## Rain \\# river\n\nA &amp; B');
  expect(md).toContain('> One  \n> &lt;img src=x&gt;  \n> \\!\\[track\\]\\(https://example.org\\)');
  expect(md).toContain('Look here  \n  \n1\\. \\*\\*two\\*\\*');
  expect(md).toContain('sea, \\[link\\]');
});

it('keeps standalone Kindle notes and highlights with a missing title', async () => {
  const note = makeHighlight({ quote: '', note: 'Find the map', source: 'kindle', position: 5123 });
  const groups = [{ doc: undefined, items: [note] }, { doc: makeDoc(), items: [makeHighlight()] }];
  const md = await exportHighlights(groups, 'md', false).text();
  expect(md).toContain('## Untitled\n\n**Note**\n\nFind the map\n\nLocation 5,123');
  const json = JSON.parse(await exportHighlights(groups, 'json', false).text());
  expect(json).toHaveLength(2);
  expect(json[0].highlights[0]).toMatchObject({ note: note.note, quote: '', position: 5123 });
});

it('leaves out anchor context, private identifiers and cached images', async () => {
  const doc = makeDoc({ url: 'https://example.org/article', image_url: '/api/v1/images/private', excerpt: 'unselected' });
  const items = [makeHighlight({ anchor: { content_id: 1, start: 1, end: 6, prefix: 'private', suffix: 'context' } })];
  const json = JSON.parse(await exportHighlights([{ doc, items }], 'json', false).text());
  expect(json).toEqual([{ title: doc.title, highlights: [{
    quote: 'quote', note: '', source: 'doppio', color: 'yellow', tags: [], position: null, highlighted_at: items[0]!.highlighted_at,
  }] }]);
});

it('includes only web links without credentials when links are requested', async () => {
  const groups = ['https://example.org/', 'not a url', 'file:///path', 'http://reader@example.org/', 'javascript:void(0)']
    .map((url) => ({ doc: makeDoc({ url }), items: [makeHighlight()] }));
  const json = JSON.parse(await exportHighlights(groups, 'json', true).text());
  expect(json.map((g: { url?: string }) => g.url)).toEqual(['https://example.org/', undefined, undefined, undefined, undefined]);
});

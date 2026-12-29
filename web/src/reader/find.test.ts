// @vitest-environment jsdom
import { expect, it } from 'vitest';
import { indexArticle } from './find.ts';

function article(html: string) {
  const el = document.createElement('div');
  el.innerHTML = html;
  return indexArticle(el);
}

it('finds literal punctuation, emoji and words that cross links and saved marks', () => {
  const find = article('<p>🌊 A <a>Riv<mark>er</mark></a> <em>walk</em> (3.5+)</p><p>river Walk (3a5+)</p>');
  expect(find('river walk').count).toBe(2);
  expect(find('river walk').range(1)?.toString()).toBe('river Walk');
  expect(find('  🌊 a river  ').range(0)?.toString()).toBe('🌊 A River');
  expect(find('(3.5+)').count).toBe(1);
  expect(find('[a-z]*').count).toBe(0);
});

it('separates adjacent blocks and table cells without joining words across a break', () => {
  const find = article('<p>Up<br>hill</p><p>Down\n  hill</p><table><tr><td>Left</td><td>Right</td></tr></table>');
  expect(find('uphill').count).toBe(0);
  expect(find('hilldown').count).toBe(0);
  expect(find('leftright').count).toBe(0);
  expect(find('down hill').range(0)?.toString()).toBe('Down\n  hill');
  expect(find('up hill').count).toBe(1);
});

it('returns no range for a missing phrase or an empty query', () => {
  const find = article('<p>Nothing here</p>');
  expect(find('  ').count).toBe(0);
  expect(find('New').range(0)).toBeNull();
  expect(find('nothing').range(1)).toBeNull();
  expect(article('')('empty').count).toBe(0);
});

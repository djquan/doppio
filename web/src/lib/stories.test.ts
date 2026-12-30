import { expect, it } from 'vitest';
import { makeDoc } from '../testing/factories.ts';
import { groupStories, storiesById } from './stories.ts';

const headline = 'How the new train service will change the north coast';
const hour = 3_600_000;
const article = (subscription_id: string, hours: number, title = headline) =>
  makeDoc({ subscription_id, title, location: 'feed', sort_at: hour * hours });

it('keeps every article and puts matching headlines together in the order of the newest copy', () => {
  const first = article('one', 100);
  const other = article('one', 99, 'The history of a historic rail depot and its unusual roof');
  const second = article('two', 97, 'HOW the new train   service will change the north coast');
  const third = article('three', 96);
  const rows = [first, other, second, third];
  expect(groupStories(rows)).toEqual([first, second, third, other]);
  const matches = storiesById(rows);
  expect(matches.get(second.id)).toEqual({ number: 2, articles: [first, second, third] });
  expect(matches.has(other.id)).toBe(false);
  expect(rows[1]).toBe(other);
});

it('keeps short or recurring titles, different headlines, newsletters and same-feed entries separate', () => {
  const rows = [
    article('one', 100),
    article('one', 99),
    article('two', 98, headline + '?'),
    article('one', 97, 'Morning report'),
    article('two', 96, 'Morning report'),
    { ...article('three', 90), source: 'newsletter' as const },
    article('two', 50),
    article('two', 49),
  ];
  expect(storiesById(rows).size).toBe(0);
  expect(groupStories(rows)).toEqual(rows);
});

it('never chains a later edition to a group through an intermediate publication', () => {
  const rows = [article('a', 150), article('b', 120), article('c', 90), article('d', 80)];
  const matches = storiesById(rows);
  expect(matches.get(rows[0]!.id)?.articles).toEqual(rows.slice(0, 2));
  expect(matches.get(rows[2]!.id)?.articles).toEqual(rows.slice(2));
});

it('checks the whole visible set again after filtering out a publication', () => {
  const first = article('one', 100);
  const second = article('two', 99);
  expect(storiesById([first, second]).size).toBe(2);
  expect(storiesById([first]).size).toBe(0);
});

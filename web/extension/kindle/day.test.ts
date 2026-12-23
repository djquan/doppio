import { expect, it } from 'vitest';
import { dayOf } from './day.ts';

it.each([
  ['Wednesday, May 13, 2026', '2026-05-13'],
  ['Sunday October 24, 2021', '2021-10-24'],
  ['24 October 2021', '2021-10-24'],
  ['2021年10月24日日曜日', '2021-10-24'],
  ['2021년 10월 3일 일요일', '2021-10-03'],
  ['Sonntag, 1. März 2026', '2026-03-01'],
  ['mardi 24 août 2021', '2021-08-24'],
  ['martedì 2 marzo 2021', '2021-03-02'],
  ['domingo, 24 de outubro de 2021', '2021-10-24'],
  ['domingo 24 de octubre de 2021', '2021-10-24'],
  ['zondag 7 maart 2021', '2021-03-07'],
])('reads %s', (text, day) => {
  expect(new Date(dayOf(text)!).toISOString()).toBe(`${day}T12:00:00.000Z`);
});

it.each(['', 'yesterday', 'Sunday 24, 2021', 'February 31, 2021', 'neděle 24. října 2021'])('does not guess at %j', (text) => {
  expect(dayOf(text)).toBeNull();
});

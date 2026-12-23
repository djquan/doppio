import { describe, expect, it } from 'vitest';
import { imagesIn, planContent, wantedOffline } from './content.ts';
import { makeDoc } from '../testing/factories.ts';

const doc = makeDoc;

describe('wantedOffline', () => {
  it('puts read later first, then inbox, then unseen feed items, newest first', () => {
    const later = doc({ location: 'later', sort_at: 5 });
    const inbox = doc({ location: 'inbox', sort_at: 9 });
    const feedNew = doc({ location: 'feed', sort_at: 100 });
    const feedOld = doc({ location: 'feed', sort_at: 50 });
    const feedSeen = doc({ location: 'feed', seen: true, sort_at: 200 });
    const archived = doc({ location: 'archive' });
    const fromKindle = doc({ kind: 'book', content_state: 'none', location: 'inbox' });
    expect(wantedOffline([feedOld, archived, feedSeen, inbox, fromKindle, later, feedNew])).toEqual([later, inbox, feedNew, feedOld]);
  });
  it('takes books and PDFs as it takes articles', () => {
    const book = doc({ kind: 'book', source: 'file', url: null, location: 'later' });
    const pdf = doc({ kind: 'pdf', location: 'inbox' });
    expect(wantedOffline([pdf, book])).toEqual([book, pdf]);
  });
});

describe('planContent', () => {
  const wanted = Array.from({ length: 5 }, (_, i) => doc({ id: `w${i}`, content_id: 1 }));
  it('fetches what is missing or out of date, up to the budget', () => {
    const plan = planContent({ wanted, cached: new Map([['w0', 1], ['w1', 0]]), protectedIds: new Set(), budget: 3 });
    expect(plan.fetch).toEqual(['w1', 'w2']);
  });
  it('evicts what fell out of the budget but never what has a pending highlight', () => {
    const plan = planContent({
      wanted,
      cached: new Map([['w0', 1], ['w4', 1], ['old1', 1], ['old2', 1]]),
      protectedIds: new Set(['old2', 'w4']),
      budget: 2,
    });
    expect(plan.evict.sort()).toEqual(['old1']);
  });
  it('keeps the whole set within the budget', () => {
    const plan = planContent({ wanted, cached: new Map(), protectedIds: new Set(), budget: 2 });
    expect(plan.fetch.length).toBe(2);
  });
});

describe('imagesIn', () => {
  it('finds proxied images once each, and ignores the rest', () => {
    const html = '<p><img src="/api/v1/images/sig/https%3A%2F%2Fx%2Fa.png?x=1&amp;y=2" alt=""><img src="/api/v1/images/sig/b"><img src="/api/v1/images/sig/b"><img src="https://evil/c.png"></p>';
    expect(imagesIn(html)).toEqual(['/api/v1/images/sig/https%3A%2F%2Fx%2Fa.png?x=1&y=2', '/api/v1/images/sig/b']);
  });
});

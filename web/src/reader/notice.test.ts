import { describe, expect, it } from 'vitest';
import { noticeFor } from './notice.ts';

describe('what the reader says about a newsletter', () => {
  it('is nothing when its text is here', () => {
    expect(noticeFor({ source: 'newsletter', content_state: 'ready' }, '<p>Hello</p>', 'loading', false)).toBeNull();
  });
  it('is not that it is a book when its text is gone', () => {
    expect(noticeFor({ source: 'newsletter', content_state: 'none' }, undefined, 'loading', false)?.text).toContain('text of this mail');
    expect(noticeFor({ source: 'kindle', content_state: 'none' }, undefined, 'loading', false)?.text).toContain('Kindle');
  });
  it('offers no other try, because there is no page to fetch', () => {
    expect(noticeFor({ source: 'newsletter', content_state: 'ready' }, undefined, 'missing', false)?.failed).toBe(false);
    expect(noticeFor({ source: 'saved', content_state: 'ready' }, undefined, 'missing', false)?.failed).toBe(true);
  });
});

import { describe, expect, it } from 'vitest';
import { noticeFor, type PagesShown } from './notice.ts';
import { makeDoc } from '../testing/factories.ts';

const sent = { kind: 'pdf', source: 'file', url: null } as const;
const says = (patch: Parameters<typeof makeDoc>[0], html?: string, pages: PagesShown = null) => noticeFor(makeDoc(patch), html, 'loading', false, pages);

describe('noticeFor a file', () => {
  it('says nothing when the text is there, with or without the pages', () => {
    expect(says({ ...sent, content_state: 'ready' }, '<p>Text</p>')).toBeNull();
    expect(says({ ...sent, content_state: 'ready' }, '<p>Text</p>', 'shown')).toBeNull();
  });
  it('explains a scan, but only once it is known that there is no text', () => {
    expect(says({ ...sent, content_state: 'ready' }, '', 'shown')?.text).toContain('is a scan');
    expect(says({ ...sent, content_state: 'ready' })?.text).toBe('Loading the article.');
    expect(says({ content_state: 'ready' }, '')?.text).toBe('The server has no text for this article.');
  });
  it('speaks of a file and not of a page while it is read again', () => {
    for (const state of ['pending', 'failed'] as const)
      for (const html of ['<p>Text</p>', '']) {
        const { text } = says({ ...sent, content_state: state }, html)!;
        expect(text).toContain('The file ');
        expect(text).not.toMatch(/page|feed/);
      }
  });
  it('tells pages that are not here from pages that do not exist', () => {
    expect(says({ ...sent, content_state: 'ready' }, '<p>Text</p>', 'offline')?.hint).toContain('reach the server');
    expect(says({ ...sent, content_state: 'ready' }, '<p>Text</p>', 'missing')?.text).toContain('no pages');
  });
});

describe('noticeFor a newsletter', () => {
  it('says nothing when its text is here', () => {
    expect(says({ source: 'newsletter', content_state: 'ready' }, '<p>Hello</p>')).toBeNull();
  });
  it('does not call it a book when its text is gone', () => {
    expect(says({ source: 'newsletter', content_state: 'none' })?.text).toContain('text of this mail');
    expect(says({ source: 'kindle', content_state: 'none' })?.text).toContain('Kindle');
  });
  it('offers no other try, because there is no page to fetch', () => {
    const missing = (source: 'newsletter' | 'saved') => noticeFor(makeDoc({ source, content_state: 'ready' }), undefined, 'missing', false);
    expect(missing('newsletter')?.failed).toBe(false);
    expect(missing('saved')?.failed).toBe(true);
  });
});

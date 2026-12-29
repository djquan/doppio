export interface Captured {
  url: string;
  title: string;
  /** Null when this is not a page, such as a PDF. */
  html: string | null;
}

/**
 * The page as the person sees it. Chrome runs this in the page, so it cannot use anything from
 * outside itself. The address is read here too, because the page may have moved on since the
 * button was pressed.
 */
export function capture(): Captured {
  // A document editor can put the first line of a draft in the tab title too.
  if (document.designMode === 'on' || document.documentElement.isContentEditable || document.body?.isContentEditable) {
    return { url: location.href, title: '', html: null };
  }
  const about = { url: location.href, title: document.title };
  if (!/^(text\/html|application\/xhtml\+xml)$/.test(document.contentType)) return { ...about, html: null };
  const page = document.documentElement.cloneNode(true) as HTMLElement;

  // The address of a picture that was loaded late, or that a <picture> chose, is only known here.
  const copies = page.querySelectorAll('img');
  document.querySelectorAll('img').forEach((img, i) => {
    const copy = copies[i]!;
    if (/^https?:/.test(img.currentSrc)) {
      copy.setAttribute('src', img.currentSrc);
      copy.removeAttribute('srcset');
      // Doppio keeps no pictures written into the page. It does need the place of one to fill it.
    } else if (copy.getAttribute('src')?.startsWith('data:')) copy.setAttribute('src', 'data:,');
  });
  // A picture that has not loaded yet is often only in here.
  for (const el of page.querySelectorAll('noscript')) {
    const inside = new DOMParser().parseFromString(el.textContent, 'text/html');
    const pictures = [...inside.querySelectorAll('img')].map((img) => img.outerHTML);
    if (pictures.length) el.textContent = pictures.join('');
    else el.remove();
  }
  // Scripts and forms can hold what belongs to the login. Doppio keeps none of the rest either.
  const dropped = [
    'script:not([type="application/ld+json"])',
    'style, link, template, svg, canvas, audio, video, object, embed',
    'input, textarea, select, button, doppio-highlighter',
    '[contenteditable=""], [contenteditable="true" i], [contenteditable="plaintext-only" i]',
    'meta[name*="csrf" i], meta[name*="token" i]',
  ];
  for (const el of page.querySelectorAll(dropped.join())) el.remove();
  for (const el of page.querySelectorAll('*'))
    for (const { name } of [...el.attributes]) if (/^on/i.test(name) || name === 'srcdoc') el.removeAttribute(name);
  const notes = document.createTreeWalker(page, NodeFilter.SHOW_COMMENT);
  const comments: Node[] = [];
  while (notes.nextNode()) comments.push(notes.currentNode);
  for (const comment of comments) (comment as Comment).remove();
  return { ...about, html: `<!doctype html>${page.outerHTML}` };
}

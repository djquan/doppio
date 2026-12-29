// Doppio's HTML serializer emits these names and numeric character references in text.
const entities = new Map([['amp', '&'], ['lt', '<'], ['gt', '>'], ['quot', '"'], ['apos', "'"], ['nbsp', ' ']]);
const block = /^<\/?(?:p|br|li|ul|ol|dl|dd|dt|div|article|section|header|footer|aside|address|blockquote|h[1-6]|pre|hr|figure|figcaption|tr|td|th|caption|table)\b/i;

function decode(whole: string, name: string): string {
  if (!name.startsWith('#')) return entities.get(name) ?? whole;
  const code = name[1] === 'x' ? parseInt(name.slice(2), 16) : Number(name.slice(1));
  return code > 0 && code <= 0x10ffff && !(code >= 0xd800 && code <= 0xdfff) ? String.fromCodePoint(code) : '\ufffd';
}

/** Read the server's sanitized HTML in a worker, without a DOM or any image requests. */
export function articleText(html: string): string {
  let text = '';
  let start = 0;
  for (;;) {
    const tag = html.indexOf('<', start);
    if (tag < 0) break;
    text += html.slice(start, tag);
    if (block.test(html.slice(tag, tag + 16))) text += ' ';
    // An attribute such as an image description can contain a literal greater-than sign.
    let at = tag + 1;
    while (at < html.length && html[at] !== '>') {
      const c = html[at]!;
      if (c === '"' || c === "'") {
        const end = html.indexOf(c, at + 1);
        at = end < 0 ? html.length : end;
      }
      at++;
    }
    start = at + 1;
  }
  return (text + html.slice(start)).replace(/&(#[0-9]{1,7}|#x[0-9a-fA-F]{1,6}|[a-z]{2,4});/g, decode).replace(/\s+/g, ' ').trim();
}

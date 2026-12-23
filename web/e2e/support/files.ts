import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { crc32 } from 'node:zlib';
import type { Page } from '@playwright/test';

export interface FileToGive {
  name: string;
  mimeType: string;
  buffer: Buffer;
}

const root = resolve(import.meta.dirname, '../../..');

/** Two pages that Chrome printed, in columns, with a table, a list and a figure. */
export const paper = (name = 'paper.pdf'): FileToGive => ({
  name,
  mimeType: 'application/pdf',
  buffer: readFileSync(join(root, 'crates/doppio-ingest/tests/fixtures/pdf/paper.pdf')),
});

/** Pages with a drawing on them and no letters, as a scanner makes them. */
export function scan(pages = 2): FileToGive {
  const drawing = '0.2 0.4 0.3 rg 80 500 300 120 re f 0.8 g 80 300 420 8 re f 80 280 380 8 re f';
  const kids = Array.from({ length: pages }, (_, i) => i + 4);
  const objects = [
    '<< /Type /Catalog /Pages 2 0 R >>',
    `<< /Type /Pages /Count ${pages} /Kids [${kids.map((n) => `${n} 0 R`).join(' ')}] >>`,
    `<< /Length ${drawing.length} >>\nstream\n${drawing}\nendstream`,
    ...kids.map(() => '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << >> /Contents 3 0 R >>'),
  ];
  let text = '%PDF-1.4\n';
  const at = objects.map((o, i) => {
    const start = text.length;
    text += `${i + 1} 0 obj\n${o}\nendobj\n`;
    return start;
  });
  const xref = text.length;
  text += `xref\n0 ${at.length + 1}\n0000000000 65535 f \n${at.map((n) => `${String(n).padStart(10, '0')} 00000 n \n`).join('')}`;
  text += `trailer\n<< /Size ${at.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return { name: 'scan.pdf', mimeType: 'application/pdf', buffer: Buffer.from(text, 'latin1') };
}

function zip(files: [string, string][]): Buffer {
  const parts: Buffer[] = [];
  const index: Buffer[] = [];
  let at = 0;
  for (const [name, content] of files) {
    const [n, body] = [Buffer.from(name), Buffer.from(content)];
    const about = Buffer.alloc(26);
    about.writeUInt16LE(20, 0);
    about.writeUInt32LE(crc32(body), 10);
    about.writeUInt32LE(body.length, 14);
    about.writeUInt32LE(body.length, 18);
    about.writeUInt16LE(n.length, 22);
    const entry = Buffer.alloc(14);
    entry.writeUInt32LE(at, 10);
    index.push(Buffer.from('PK\x01\x02\x14\x00', 'latin1'), about, entry, n);
    parts.push(Buffer.from('PK\x03\x04', 'latin1'), about, n, body);
    at += 30 + n.length + body.length;
  }
  const directory = Buffer.concat(index);
  const end = Buffer.alloc(18);
  end.writeUInt16LE(files.length, 4);
  end.writeUInt16LE(files.length, 6);
  end.writeUInt32LE(directory.length, 8);
  end.writeUInt32LE(at, 12);
  return Buffer.concat([...parts, directory, Buffer.from('PK\x05\x06', 'latin1'), end]);
}

const WORDS = 'The mill stands at the bend of the river, where the water is slow in summer and loud after rain. '.repeat(4);

/** A novel with a note at the end, long enough that a chapter does not fit on a screen. */
export function book(chapters = 6, paragraphs = 14): FileToGive {
  const names = Array.from({ length: chapters }, (_, i) => `c${i + 1}`);
  const page = (body: string) => `<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>x</title></head><body>${body}</body></html>`;
  const all = [...names, 'notes'];
  const buffer = zip([
    ['mimetype', 'application/epub+zip'],
    ['META-INF/container.xml', '<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>'],
    ['book.opf', `<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="id">mill-${chapters}-${paragraphs}</dc:identifier><dc:title>The Mill at the Bend</dc:title><dc:creator>Ada Quill</dc:creator><dc:language>en</dc:language></metadata><manifest>${all.map((n) => `<item id="${n}" href="${n}.xhtml" media-type="application/xhtml+xml"/>`).join('')}</manifest><spine>${all.map((n) => `<itemref idref="${n}"/>`).join('')}</spine></package>`],
    ...names.map((n, i): [string, string] => [`${n}.xhtml`, page(`<h1>Chapter ${i + 1}</h1><p>This is where chapter ${i + 1} begins.${i === 1 ? ' It has a note<a id="back" href="notes.xhtml#n1">1</a> on the river.' : ''}</p>${`<p>${WORDS}</p>`.repeat(paragraphs)}`)]),
    ['notes.xhtml', page(`<h1>Notes</h1><p id="n1">The river has no name in the book. <a href="c2.xhtml#back">Back</a></p>${`<p>${WORDS}</p>`.repeat(paragraphs)}`)],
  ]);
  return { name: 'the-mill.epub', mimeType: 'application/epub+zip', buffer };
}

/** Choose files in the save dialog, and press one of its buttons. */
export async function saveFiles(page: Page, files: FileToGive | FileToGive[], button = 'Save to inbox') {
  await page.getByRole('button', { name: 'Save a link or file' }).first().click();
  await page.getByLabel('PDF or EPUB files').setInputFiles(files);
  await page.getByRole('dialog', { name: 'Save a link or file' }).getByRole('button', { name: button }).click();
}

/** Drop files on the page, as from the desktop. */
export async function dropFiles(page: Page, files: FileToGive[]) {
  await page.evaluate((given) => {
    const dataTransfer = new DataTransfer();
    for (const f of given) dataTransfer.items.add(new File([Uint8Array.from(atob(f.data), (c) => c.charCodeAt(0))], f.name, { type: f.type }));
    for (const type of ['dragover', 'drop']) document.body.dispatchEvent(new DragEvent(type, { dataTransfer, bubbles: true, cancelable: true }));
  }, files.map((f) => ({ name: f.name, type: f.mimeType, data: f.buffer.toString('base64') })));
}

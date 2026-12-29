/** Seed the private data directory used by scripts/test-encrypted-backup.sh. */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { authed, setupAdmin } from '../e2e/support/api.ts';
import { paper } from '../e2e/support/files.ts';
import { startDoppio } from '../e2e/support/server.ts';
import { uuidv7 } from '../src/lib/uuid.ts';

const folder = process.argv[2];
if (!folder) throw new Error('Expected a private test directory');
const data = join(folder, 'data');
mkdirSync(data, { mode: 0o700 });
const server = await startDoppio({ env: { DOPPIO_DATA_DIR: data, DOPPIO_BACKUP_DIR: join(folder, 'initial') } });
try {
  const owner = await setupAdmin(server.url, server.setupToken, 'reader');
  const id = uuidv7();
  const pdf = paper();
  const response = await fetch(`${server.url}/api/v1/documents/${id}/file?name=paper.pdf&at=${Date.now()}`, {
    method: 'PUT',
    headers: { authorization: `Bearer ${owner.token}`, 'content-type': pdf.mimeType },
    body: new Uint8Array(pdf.buffer),
  });
  if (!response.ok) throw new Error(`PDF upload failed with status ${response.status}`);
  await response.arrayBuffer();
  const mark = await authed(server.url, owner).put(`/highlights/${uuidv7()}`, {
    document_id: id, quote: 'A passage to keep', note: 'Offline note', tags: ['backup'], at: Date.now(),
  });
  writeFileSync(join(folder, 'expected.json'), JSON.stringify([mark]));
  writeFileSync(join(folder, 'document-id'), id);
} finally {
  await server.stop();
}

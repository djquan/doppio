# Check a backup before restoring it

Use a private copy of the snapshot and its `files/` directory. Leave the live data directory alone. An older snapshot may still refer to an original that has since expired. The checks below cover the database and every PDF or EPUB that a live document in that snapshot needs.

On a machine with [the project's Node version](../.tool-versions), set both paths to your copies. The command opens SQLite read-only and reads every referenced file in full. Allow time for a large library.

```sh
snapshot=./backups/doppio-YYYY-MM-DD.db
files=./backups/files
node --input-type=module - "$snapshot" "$files" <<'JS'
import { createHash } from 'node:crypto';
import { createReadStream, lstatSync } from 'node:fs';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';

const [, , snapshot, files] = process.argv;
const db = new DatabaseSync(snapshot, { readOnly: true });
if (db.prepare('PRAGMA integrity_check(1)').get().integrity_check !== 'ok') {
  throw new Error('SQLite found damage in the snapshot');
}
if (db.prepare('PRAGMA foreign_key_check').get()) {
  throw new Error('A database row refers to a missing row');
}
const originals = db.prepare(`
  SELECT DISTINCT f.sha256, f.size FROM files f JOIN documents d ON d.id = f.document_id
  WHERE d.deleted_at IS NULL
`).all();
db.close();
for (const { sha256, size } of originals) {
  if (!/^[a-f0-9]{64}$/.test(sha256)) throw new Error('Invalid file name in the snapshot');
  const path = join(files, sha256);
  const stat = lstatSync(path);
  if (!stat.isFile() || stat.size !== size) throw new Error(`Check ${path}`);
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(path)) hash.update(chunk);
  if (hash.digest('hex') !== sha256) throw new Error(`Damaged file at ${path}`);
}
console.log(`Checked the database. Verified ${originals.length} original ${originals.length === 1 ? 'file' : 'files'}.`);
JS
```

Continue only if the command succeeds. Check the file count against what you expect. Multiple documents can share one file. This check cannot tell whether the snapshot includes your most recent edits.

- If a file is missing or its digest differs, look for the same filename on the original disk or in another backup. Copy it into the staging directory and repeat the check.
- If SQLite reports damage or broken references, try a different snapshot. Keep the damaged copy separate.
- For a rollback, use the snapshot made before upgrading and the matching older image.

Follow [Restore a snapshot](../README.md#restore-a-snapshot). Before discarding the previous data, open a saved article and an uploaded file, check a known note and highlight, and confirm that your devices finish syncing.

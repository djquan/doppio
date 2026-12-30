export const RECOVERY_BYTES = 5 * 1024 * 1024;
export const RECOVERY_ENTRIES = 5_000;

/** A device can accumulate more than one import. Keep each JSON array independently readable. */
export function recoveryParts(rows: readonly object[]): Blob[] {
  const encoder = new TextEncoder();
  const files: Blob[] = [];
  let entries: string[] = [];
  let bytes = 2; // Brackets.
  function finish() {
    files.push(new Blob(['[', entries.join(','), ']'], { type: 'application/json' }));
    entries = [];
    bytes = 2;
  }
  for (const row of rows) {
    const entry = JSON.stringify(row);
    const size = encoder.encode(entry).byteLength;
    if (entries.length && (entries.length === RECOVERY_ENTRIES || bytes + 1 + size > RECOVERY_BYTES)) finish();
    bytes += size + (entries.length ? 1 : 0);
    entries.push(entry);
  }
  if (entries.length) finish();
  return files;
}

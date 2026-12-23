/** What the server refuses. The numbers are in crates/doppio-server/src/files.rs and api/files.rs. */
export const FILE_BYTES = 100 * 1024 * 1024;
const HEAD = 1024;

/** What to tell the person, or an empty string if this looks like a file that Doppio reads. */
export async function fileProblem(file: Blob): Promise<string> {
  if (file.size > FILE_BYTES) return 'This file is larger than 100 MB.';
  let head: string;
  try {
    head = new TextDecoder('latin1').decode(await file.slice(0, HEAD).arrayBuffer());
  } catch {
    return 'This file cannot be opened. It may have been moved or changed.';
  }
  return head.includes('%PDF-') || head.startsWith('PK\x03\x04') ? '' : 'Doppio reads PDF and EPUB files. This is neither.';
}

export function fileSize(bytes: number): string {
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  const mb = bytes / (1024 * 1024);
  return `${mb < 10 ? mb.toFixed(1) : Math.round(mb)} MB`;
}

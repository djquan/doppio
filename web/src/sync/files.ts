import { settle, type Api, type Result } from '../api/client.ts';
import type { Document, Location } from '../api/types.ts';

/** Send a file. The answer comes once the server has read it. The same id again makes nothing new. */
export function sendFile(api: Api, file: File, to: { id: string; location: Location; signal: AbortSignal }): Promise<Result<Document>> {
  return settle<Document>(
    api.PUT('/api/v1/documents/{id}/file', {
      params: { path: { id: to.id }, query: { name: file.name, location: to.location, at: Date.now() } },
      headers: { 'content-type': 'application/octet-stream' },
      body: file as unknown as string,
      bodySerializer: (body) => body,
      signal: to.signal,
    }),
    { id: 'string' },
  );
}

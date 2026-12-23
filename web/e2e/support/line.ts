import { createServer, request } from 'node:http';
import type { AddressInfo } from 'node:net';

/** A line to Doppio that can be slow or cut, and that shows what went over it. */
export async function startLine(to: string) {
  const line = { url: '', delay: 0, open: true, sent: [] as { method: string; path: string; cookie?: string; body: string }[], stop: async () => {} };
  const server = createServer((req, res) => {
    if (!line.open) return void res.destroy();
    const chunks: Buffer[] = [];
    req.on('data', (c) => chunks.push(c)).on('end', () => {
      const body = Buffer.concat(chunks);
      line.sent.push({ method: req.method!, path: req.url!, cookie: req.headers.cookie, body: body.toString() });
      setTimeout(() => {
        const on = request(to + req.url, { method: req.method, headers: { ...req.headers, host: new URL(to).host } }, (answer) => {
          res.writeHead(answer.statusCode!, answer.headers);
          answer.pipe(res);
        });
        on.on('error', () => res.destroy()).end(body);
      }, line.delay);
    });
  });
  await new Promise<void>((ok) => server.listen(0, '127.0.0.1', ok));
  line.url = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
  line.stop = () => new Promise<void>((ok) => (server.closeAllConnections(), server.close(() => ok())));
  return line;
}

export type Line = Awaited<ReturnType<typeof startLine>>;

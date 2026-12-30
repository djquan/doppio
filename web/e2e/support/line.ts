import { createServer, request } from 'node:http';
import type { AddressInfo } from 'node:net';

/** `deaf` lets a request through and loses the answer on its way back. */
type State = 'up' | 'down' | 'deaf';

/** A line to Doppio that can be slow or broken, and that shows what went over it. */
export async function startLine(to: string) {
  /** `delay` holds a request back, and `lag` its answer. */
  const line = {
    url: '', to, delay: 0, lag: 0, state: 'up' as State,
    sent: [] as { method: string; path: string; cookie?: string; body: string }[],
    beforeReply: async (_method: string, _path: string) => {},
    stop: async () => {},
  };
  const server = createServer((req, res) => {
    const chunks: Buffer[] = [];
    req.on('data', (c) => chunks.push(c)).on('end', () => {
      const body = Buffer.concat(chunks);
      const { lag } = line;
      line.sent.push({ method: req.method!, path: req.url!, cookie: req.headers.cookie, body: body.toString() });
      setTimeout(() => {
        if (line.state === 'down') return void res.destroy();
        const on = request(line.to + req.url, { method: req.method, headers: { ...req.headers, host: new URL(line.to).host } }, (answer) => {
          if (line.state === 'deaf') return void answer.resume().on('end', () => res.destroy());
          void line.beforeReply(req.method!, req.url!).then(
            () => setTimeout(() => answer.pipe(res.writeHead(answer.statusCode!, answer.headers)), lag),
            () => { answer.resume(); res.destroy(); },
          );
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

import { spawn, type ChildProcess } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

export const root = resolve(import.meta.dirname, '../../..');

export interface RunningServer {
  url: string;
  setupToken: string;
  stop(): Promise<void>;
}

async function freePort(): Promise<number> {
  return new Promise((ok, fail) => {
    const s: Server = createServer();
    s.once('error', fail);
    s.listen(0, '127.0.0.1', () => {
      const { port } = s.address() as AddressInfo;
      s.close(() => ok(port));
    });
  });
}

interface Options {
  webDir?: string;
  env?: Record<string, string>;
}

/** Starts the real `doppio` binary on a free port with an empty data directory. */
export const startDoppio = async (opts: Options = {}): Promise<RunningServer> =>
  (await launch(process.env.DOPPIO_BIN ?? join(root, 'target/debug/doppio'), ['serve'], opts)).server;

/** Starts a program that is configured like `doppio serve` and prints a setup token. */
export async function launch(bin: string, args: string[], opts: Options = {}): Promise<{ server: RunningServer; child: ChildProcess; printed: () => string }> {
  const dir = mkdtempSync(join(tmpdir(), 'doppio-e2e-'));
  const port = await freePort();
  const child: ChildProcess = spawn(bin, args, {
    env: {
      ...process.env,
      NO_COLOR: '1',
      DOPPIO_DATA_DIR: dir,
      DOPPIO_LISTEN: `127.0.0.1:${port}`,
      DOPPIO_WEB_DIR: opts.webDir ?? join(root, 'web/dist'),
      DOPPIO_ALLOW_PRIVATE_NETWORK: '1',
      ...opts.env,
    },
    stdio: ['pipe', 'pipe', 'pipe'],
  });

  let log = '';
  const token = new Promise<string>((ok, fail) => {
    const onData = (b: Buffer) => {
      log += b.toString();
      const m = log.match(/setup token: (dps_[\w-]+)/);
      if (m) ok(m[1]!);
    };
    child.stdout!.on('data', onData);
    child.stderr!.on('data', onData);
    child.once('exit', (code) => fail(new Error(`doppio exited with ${code}\n${log}`)));
    setTimeout(() => fail(new Error(`doppio did not print a setup token\n${log}`)), 15_000);
  });

  const setupToken = await token;
  const url = `http://127.0.0.1:${port}`;
  const server: RunningServer = {
    url,
    setupToken,
    async stop() {
      if (child.exitCode === null && child.signalCode === null) {
        child.kill('SIGTERM');
        await new Promise((r) => child.once('exit', r));
      }
      rmSync(dir, { recursive: true, force: true });
    },
  };
  return { server, child, printed: () => log };
}

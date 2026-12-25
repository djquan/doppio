import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';

export const root = resolve(import.meta.dirname, '../../..');

export interface RunningServer {
  url: string;
  setupToken: string;
  stop(): Promise<void>;
}

// Let Doppio reserve its own port. Probing a free port first races other test workers.
export const loopback = { DOPPIO_LISTEN: '127.0.0.1:0', NO_COLOR: '1', RUST_LOG: 'info' };

export function listeningPort(line: string): number | undefined {
  const match = /listening addr=127\.0\.0\.1:(\d+)$/.exec(line);
  return match ? Number(match[1]) : undefined;
}

interface Options {
  webDir?: string;
  env?: Record<string, string>;
}

/** Starts the real `doppio` binary on a free port with an empty data directory. */
export const startDoppio = async (opts: Options = {}): Promise<RunningServer> =>
  (await launch(process.env.DOPPIO_BIN ?? join(root, 'target/debug/doppio'), ['serve'], opts)).server;

/** Starts a program that is configured like `doppio serve` and prints a setup token. */
export async function launch(bin: string, args: string[], opts: Options = {}) {
  let port: number | undefined;
  const dir = mkdtempSync(join(tmpdir(), 'doppio-e2e-'));
  const child = spawn(bin, args, {
    env: {
      ...process.env,
      ...loopback,
      DOPPIO_DATA_DIR: dir,
      DOPPIO_WEB_DIR: opts.webDir ?? join(root, 'web/dist'),
      DOPPIO_ALLOW_PRIVATE_NETWORK: '1',
      ...opts.env,
    },
    stdio: ['pipe', 'pipe', 'pipe'],
  });

  const lines = createInterface({ input: child.stdout });
  const closed = new Promise<void>((resolve) => child.once('close', () => resolve()));
  const stop = async () => {
    if (child.exitCode === null && child.signalCode === null) child.kill('SIGTERM');
    await closed;
    rmSync(dir, { recursive: true, force: true });
  };

  // The token can span several writes. Keep it out of diagnostics and discard output after startup.
  let mailPort: number | undefined;
  let timer: NodeJS.Timeout;
  let diagnostic = '';
  const stderr = (chunk: Buffer) => { diagnostic = (diagnostic + chunk.toString()).slice(-2048); };
  child.stderr.on('data', stderr);
  try {
    const setupToken = await new Promise<string>((ok, fail) => {
      timer = setTimeout(() => fail(new Error(`doppio did not print a setup token\n${diagnostic}`)), 15_000);
      child.once('error', fail);
      child.once('exit', (code, signal) => fail(new Error(`doppio exited with ${code ?? signal}\n${diagnostic}`)));
      const startup = (line: string) => {
        port ??= listeningPort(line);
        const mail = /^mail server: (\d+)$/.exec(line);
        if (mail) mailPort = Number(mail[1]);
        const token = /setup token: (dps_[\w-]+)$/.exec(line);
        if (!token) return;
        lines.off('line', startup);
        ok(token[1]!);
      };
      lines.on('line', startup);
    });
    if (!port) throw new Error('doppio did not report its listening port');
    const server: RunningServer = { url: `http://127.0.0.1:${port}`, setupToken, stop };
    return { server, child, mailPort, lines };
  } catch (error) {
    await stop();
    throw error;
  } finally {
    clearTimeout(timer!);
    child.stderr.off('data', stderr);
    child.stderr.resume();
  }
}

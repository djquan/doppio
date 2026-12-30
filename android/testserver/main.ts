/**
 * Runs real Doppio servers for the tests on a device or an emulator, which reach them through
 * `adb reverse`. With a command after `--`, runs that and ends with it:
 *
 *   node testserver/main.ts -- ./gradlew :app:connectedDebugAndroidTest
 */
import { execFileSync, spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { text } from 'node:stream/consumers';
import type { desktopReader } from '../../web/e2e/support/handoff.ts';
import { Doppio, type Way } from '../../web/e2e/support/restartable.ts';
import { root } from '../../web/e2e/support/server.ts';
import { giveBooks, giveFiles, giveNewsletter, PASSWORD, seed } from './seed.ts';
import { startSite } from './site.ts';

/** The port that the device knows. Another one here lets several devices be tested at once. */
const CONTROL = 8099;
const HERE = Number(process.env.DOPPIO_TEST_PORT ?? CONTROL);
const adb = join(process.env.ANDROID_HOME ?? join(homedir(), 'Android/Sdk'), 'platform-tools/adb');
const reverse = (port: string | number, here = port) => execFileSync(adb, ['reverse', `tcp:${port}`, `tcp:${here}`]);

const site = await startSite();
const servers = new Map<string, Doppio>();
const companion = process.argv[2] === '--paired' ? await import('../../web/e2e/support/handoff.ts') : undefined;
const readers = new Map<Doppio, Awaited<ReturnType<typeof desktopReader>>>();

async function close(server: Doppio) {
  servers.delete(new URL(server.url).port);
  const reader = readers.get(server);
  readers.delete(server);
  try {
    await reader?.close();
  } finally {
    await server.close();
  }
}

const actions: Record<string, (server: Doppio, body: string) => unknown> = {
  way: (server, body) => server.connect(body as Way),
  stop: (server) => server.stop(),
  run: (server) => server.run(),
  backup: (server) => server.backUp(),
  restore: (server) => server.restore(),
  sql: (server, body) => server.sql(body),
  seed: (server) => seed(server, site),
  files: (server) => giveFiles(server),
  books: (server) => giveBooks(server, site),
  newsletter: (server) => giveNewsletter(server),
  requests: (server) => server.requests,
  desktop: async (server, body) => {
    if (!companion || readers.has(server)) throw new Error('Start with --paired and open one desktop reader per test.');
    readers.set(server, await companion.desktopReader(server.url, PASSWORD, body === 'scan'));
  },
  resume: (server) => {
    const reader = readers.get(server);
    if (!reader) throw new Error('Open the desktop reader first.');
    return reader.resume();
  },
  close,
};

/** `POST /new` starts a server. `POST /<port>/<action>` does something to it. */
const control = createServer(async (req, res) => {
  try {
    const [, name, action] = req.url!.split('/') as [string, string, string?];
    const body = await text(req);
    let answer: unknown;
    if (name === 'new') {
      const server = await new Doppio(companion ? join(root, 'web/dist') : undefined).open();
      const { port } = new URL(server.url);
      servers.set(port, server);
      reverse(port);
      answer = { url: server.url, setup_token: server.setupToken, site, paired: !!companion };
    } else {
      answer = await actions[action!]!(servers.get(name)!, body);
    }
    res.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify(answer ?? null));
  } catch (e) {
    console.error(e);
    res.writeHead(500).end(String(e));
  }
});

async function end(code: number): Promise<void> {
  await Promise.all([...servers.values()].map(close));
  process.exit(code);
}
process.on('SIGINT', () => void end(130));
process.on('SIGTERM', () => void end(143));

await new Promise<void>((ok) => control.listen(HERE, '127.0.0.1', ok));
reverse(CONTROL, HERE);
const at = process.argv.indexOf('--');
if (at < 0) {
  console.log(`Ready. Start a server with: curl -X POST http://127.0.0.1:${HERE}/new`);
} else {
  const [command, ...args] = process.argv.slice(at + 1);
  spawn(command!, args, { stdio: 'inherit' }).on('exit', (code) => void end(code ?? 1));
}

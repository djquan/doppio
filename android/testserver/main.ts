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
import { Doppio, type Way } from './doppio.ts';
import { seed } from './seed.ts';
import { startSite } from './site.ts';

const CONTROL = 8099;
const adb = join(process.env.ANDROID_HOME ?? join(homedir(), 'Android/Sdk'), 'platform-tools/adb');
const reverse = (port: string | number) => execFileSync(adb, ['reverse', `tcp:${port}`, `tcp:${port}`]);

const site = await startSite();
const servers = new Map<string, Doppio>();

const actions: Record<string, (server: Doppio, body: string) => unknown> = {
  way: (server, body) => void (server.way = body as Way),
  stop: (server) => server.stop(),
  run: (server) => server.run(),
  backup: (server) => server.backUp(),
  restore: (server) => server.restore(),
  sql: (server, body) => server.sql(body),
  seed: (server) => seed(server, site),
  requests: (server) => server.requests,
  close: (server) => (servers.delete(new URL(server.url).port), server.close()),
};

/** `POST /new` starts a server. `POST /<port>/<action>` does something to it. */
const control = createServer(async (req, res) => {
  try {
    const [, name, action] = req.url!.split('/') as [string, string, string?];
    const body = await text(req);
    let answer: unknown;
    if (name === 'new') {
      const server = await new Doppio().open();
      const { port } = new URL(server.url);
      servers.set(port, server);
      reverse(port);
      answer = { url: server.url, setup_token: server.setupToken, site };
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
  await Promise.all([...servers.values()].map((s) => s.close()));
  process.exit(code);
}
process.on('SIGINT', () => void end(130));
process.on('SIGTERM', () => void end(143));

await new Promise<void>((ok) => control.listen(CONTROL, '127.0.0.1', ok));
reverse(CONTROL);
const at = process.argv.indexOf('--');
if (at < 0) {
  console.log(`Ready. Start a server with: curl -X POST http://127.0.0.1:${CONTROL}/new`);
} else {
  const [command, ...args] = process.argv.slice(at + 1);
  spawn(command!, args, { stdio: 'inherit' }).on('exit', (code) => void end(code ?? 1));
}

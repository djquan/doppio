import { spawn, type ChildProcess } from 'node:child_process';
import { cpSync, mkdtempSync, rmSync } from 'node:fs';
import { createServer, request, type IncomingMessage, type ServerResponse } from 'node:http';
import type { AddressInfo } from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { DatabaseSync } from 'node:sqlite';
import { text } from 'node:stream/consumers';

const root = resolve(import.meta.dirname, '../..');

/**
 * What lies between the device and Doppio. `refuse` hangs up, `portal` answers itself like the
 * sign in page of a hotel, and `lose` passes a write on and then loses the answer. `newer` answers
 * writes with a color that this version of the app has never heard of. `undeletable` fails every deletion.
 * `hold_content` keeps article bodies in flight until the connection changes.
 */
export type Way = 'open' | 'refuse' | 'portal' | 'lose' | 'newer' | 'undeletable' | 'hold_content';

const doppio = process.env.DOPPIO_BIN ?? join(root, 'target/debug/doppio');
/** The same server next to a mail server that it trusts. It takes orders for that one on its standard input. */
const withMail = join(dirname(doppio), 'examples/with_mail');
export const MAILBOX = { username: 'reader@example.org', password: 'only-for-the-tests' };

/** The real `doppio` binary with a data folder of its own, reached through a proxy that stays when it stops. */
export class Doppio {
  private way: Way = 'open';
  private readonly held: Array<() => void> = [];

  connect(way: Way): void {
    this.way = way;
    for (const send of this.held.splice(0)) send();
  }

  url = '';
  setupToken = '';
  /** Every request that reached Doppio, as "GET /api/v1/sync". */
  readonly requests: string[] = [];
  private readonly dir = mkdtempSync(join(tmpdir(), 'doppio-android-'));
  private readonly copy = `${this.dir}-copy`;
  private child: ChildProcess | null = null;
  private port = 0;
  private readonly proxy = createServer((req, res) => this.pass(req, res));

  async open(): Promise<this> {
    await new Promise<void>((ok) => this.proxy.listen(0, '127.0.0.1', ok));
    this.url = `http://127.0.0.1:${(this.proxy.address() as AddressInfo).port}`;
    await this.run();
    return this;
  }

  private pass(req: IncomingMessage, res: ServerResponse): void {
    if (this.way === 'refuse') return void req.socket.destroy();
    if (this.way === 'portal') return void res.writeHead(200, { 'content-type': 'text/html' }).end('<!doctype html><title>Sign in to WiFi</title>');
    const { method, url, headers } = req;
    if (this.way === 'undeletable' && method === 'DELETE') {
      return void res.writeHead(500, { 'content-type': 'application/json' }).end('{"error":{"code":"internal","message":"broken"}}');
    }
    if (this.way === 'newer') delete headers['accept-encoding'];
    const onward = request({ host: '127.0.0.1', port: this.port, method, path: url, headers }, (answer) => {
      this.requests.push(`${method} ${url!.split('?')[0]}`);
      if (this.way === 'lose' && method !== 'GET') return void answer.resume().on('end', () => req.socket.destroy());
      if (this.way === 'newer' && method !== 'GET') {
        delete answer.headers['content-length'];
        return void text(answer).then((body) => res.writeHead(answer.statusCode!, answer.headers).end(body.replace('"pink"', '"violet"')));
      }
      const send = () => {
        res.writeHead(answer.statusCode!, answer.headers);
        answer.pipe(res);
      };
      if (this.way === 'hold_content' && url!.endsWith('/content')) this.held.push(send);
      else send();
    });
    onward.on('error', () => req.socket.destroy());
    req.pipe(onward);
  }

  async run(command = [doppio, 'serve']): Promise<void> {
    this.port ||= await freePort();
    const child = spawn(command[0]!, command.slice(1), {
      env: {
        ...process.env,
        NO_COLOR: '1',
        DOPPIO_DATA_DIR: this.dir,
        DOPPIO_LISTEN: `127.0.0.1:${this.port}`,
        DOPPIO_WEB_DIR: join(root, 'web'),
        DOPPIO_ALLOW_PRIVATE_NETWORK: '1',
      },
      stdio: ['pipe', 'pipe', 'inherit'],
    });
    this.child = child;
    this.setupToken = '';
    createInterface({ input: child.stdout! }).on('line', (line) => {
      const match = line.match(/setup token: (dps_[\w-]+)$/);
      if (match) this.setupToken = match[1]!;
    });
    // The status route can answer before the setup line has reached this process.
    for (let i = 0; i < 100; i++) {
      if (child.exitCode !== null || child.signalCode !== null) throw new Error(`doppio ended with ${child.exitCode ?? child.signalCode}`);
      const status = await fetch(`http://127.0.0.1:${this.port}/api/v1/status`).catch(() => null);
      if (status?.ok) {
        const { setup_required } = await status.json();
        if (!setup_required || this.setupToken) return;
      }
      await new Promise((ok) => setTimeout(ok, 100));
    }
    throw new Error('doppio did not start');
  }

  async stop(): Promise<void> {
    const child = this.child;
    this.child = null;
    if (!child || child.exitCode !== null || child.signalCode !== null) return;
    child.kill('SIGTERM');
    await new Promise((ok) => child.once('exit', ok));
  }

  /** Start again with a mail server, and put these mails in the mailbox. Returns the port of that server. */
  async runWithMail(mails: string[]): Promise<number> {
    await this.stop();
    let printed = '';
    const running = this.run([withMail]);
    this.child!.stdout!.on('data', (data: Buffer) => (printed += data));
    await running;
    const orders = [{ add_account: MAILBOX }, ...mails.map((raw) => ({ deliver: { username: MAILBOX.username, folder: 'INBOX', raw, age_ms: 60_000 } }))];
    for (const order of orders) this.child!.stdin!.write(`${JSON.stringify(order)}\n`);
    for (let i = 0; i < 100; i++) {
      if (printed.match(/^done$/gm)?.length === orders.length) return Number(/mail server: (\d+)/.exec(printed)![1]);
      await new Promise((ok) => setTimeout(ok, 50));
    }
    throw new Error('the mail server did not take its orders');
  }

  /** Copy the data folder, as a backup does. */
  async backUp(): Promise<void> {
    await this.stop();
    cpSync(this.dir, this.copy, { recursive: true });
    await this.run();
  }

  async restore(): Promise<void> {
    await this.stop();
    rmSync(this.dir, { recursive: true });
    cpSync(this.copy, this.dir, { recursive: true });
    await this.run();
  }

  /** Change the database behind Doppio's back, for failures that only a broken disk causes otherwise. */
  sql(text: string): void {
    const db = new DatabaseSync(join(this.dir, 'doppio.db'), { timeout: 5_000 });
    db.exec(text);
    db.close();
  }

  async close(): Promise<void> {
    this.connect('open');
    this.proxy.close();
    this.proxy.closeAllConnections();
    await this.stop();
    for (const dir of [this.dir, this.copy]) rmSync(dir, { recursive: true, force: true });
  }
}

async function freePort(): Promise<number> {
  const server = createServer();
  await new Promise<void>((ok) => server.listen(0, '127.0.0.1', ok));
  const { port } = server.address() as AddressInfo;
  await new Promise((ok) => server.close(ok));
  return port;
}

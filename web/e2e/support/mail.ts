import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { launch, root, type RunningServer } from './server.ts';

export const MAILBOX = { username: 'reader@example.org', password: 'only-for-the-tests' } as const;

export interface Mail {
  from: string;
  subject: string;
  html: string;
  folder?: string;
  /** How long ago it arrived. */
  hoursAgo?: number;
}

/** Doppio next to a mail server that has one account, `MAILBOX`. */
export interface Mailroom extends RunningServer {
  mailPort: number;
  deliver(...mails: Mail[]): Promise<void>;
  /** A mail as it came over the wire. It arrives now. */
  deliverRaw(raw: string): Promise<void>;
  setPassword(password: string): Promise<void>;
}

let sent = 0;

const raw = ({ from, subject, html }: Mail) =>
  [`From: ${from}`, `To: ${MAILBOX.username}`, `Subject: ${subject}`, `Message-ID: <${++sent}@example.org>`, 'Content-Type: text/html; charset=utf-8', '', html].join('\r\n');

export async function startMailroom(): Promise<Mailroom> {
  const { server, child, printed } = await launch(join(root, 'target/debug/examples/with_mail'), []);
  const mailPort = Number(/mail server: (\d+)/.exec(printed())![1]);
  const lines = createInterface({ input: child.stdout! });
  const order = (what: object) =>
    new Promise<void>((done) => {
      const onLine = (line: string) => {
        if (line !== 'done') return;
        lines.off('line', onLine);
        done();
      };
      lines.on('line', onLine);
      child.stdin!.write(`${JSON.stringify(what)}\n`);
    });
  await order({ add_account: MAILBOX });
  return {
    ...server,
    mailPort,
    async deliver(...mails) {
      for (const mail of mails) {
        const age_ms = (mail.hoursAgo ?? 1) * 3_600_000;
        await order({ deliver: { username: MAILBOX.username, folder: mail.folder ?? 'INBOX', raw: raw(mail), age_ms } });
      }
    },
    deliverRaw: (raw) => order({ deliver: { username: MAILBOX.username, folder: 'INBOX', raw, age_ms: 0 } }),
    setPassword: (password) => order({ set_password: { username: MAILBOX.username, password } }),
  };
}

import type { Mailbox } from '../api/types.ts';

export interface Provider {
  name: string;
  /** Where to read mail from. */
  server: string;
  /** The provider's own page on app passwords. */
  help: string;
  /** Something the person has to know here and nowhere else. */
  note?: string;
}

const GMAIL: Provider = {
  name: 'Gmail',
  server: 'imap.gmail.com',
  help: 'https://support.google.com/accounts/answer/185833',
  note: 'In Gmail a label is a folder, so you can enter the name of a label.',
};
const FASTMAIL: Provider = { name: 'Fastmail', server: 'imap.fastmail.com', help: 'https://www.fastmail.com/help/articles/360058752854/' };
const ICLOUD: Provider = {
  name: 'iCloud',
  server: 'imap.mail.me.com',
  help: 'https://support.apple.com/en-us/102654',
  note: 'If Apple refuses the address, enter only the part before the @.',
};

const PROVIDERS: Record<string, Provider> = {
  'gmail.com': GMAIL,
  'googlemail.com': GMAIL,
  'fastmail.com': FASTMAIL,
  'fastmail.fm': FASTMAIL,
  'icloud.com': ICLOUD,
  'me.com': ICLOUD,
  'mac.com': ICLOUD,
};

const domainOf = (address: string): string => address.trim().toLowerCase().split('@')[1] ?? '';

export const providerOf = (address: string): Provider | undefined => PROVIDERS[domainOf(address)];

/** Microsoft ended sign-in with a password for its private mailboxes, in every country. */
export const refusesPasswords = (address: string): boolean => /^((outlook|hotmail|live)\.[a-z.]+|msn\.com)$/.test(domainOf(address));

/** Every mailbox has a folder that the protocol calls INBOX, in any case. */
export const folderName = (folder: string): string => (folder === 'INBOX' ? 'Inbox' : folder);

/** What the connection is doing, in a sentence. The reason for trouble is in `problem`. */
export function stateOf({ state, last_checked_at }: Pick<Mailbox, 'state' | 'last_checked_at'>, ago: (ms: number) => string): string {
  const last = last_checked_at ? ` Last checked ${ago(last_checked_at)}.` : '';
  switch (state) {
    case 'checking':
      return 'Checking for new mail.';
    case 'connected':
      return `Connected.${last}`;
    case 'retrying':
      return `The last check did not work. Doppio tries again by itself.${last}`;
    case 'stopped':
      return `Doppio has stopped checking this mailbox.${last}`;
    case 'disconnected':
      return 'Not connected.';
  }
}

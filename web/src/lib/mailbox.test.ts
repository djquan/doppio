import { describe, expect, it } from 'vitest';
import { providerOf, refusesPasswords, stateOf } from './mailbox.ts';

describe('the server of a mailbox', () => {
  it.each([
    ['ann@gmail.com', 'imap.gmail.com'],
    [' Ann@GoogleMail.com ', 'imap.gmail.com'],
    ['ann@fastmail.com', 'imap.fastmail.com'],
    ['ann@icloud.com', 'imap.mail.me.com'],
    ['ann@me.com', 'imap.mail.me.com'],
  ])('is known for %s', (address, server) => expect(providerOf(address)?.server).toBe(server));
  it.each(['', 'ann', 'ann@', '@', 'ann@example.org', 'ann@notgmail.com', 'ann@gmail.com.example.org', 'gmail.com'])('is not guessed for "%s"', (address) =>
    expect(providerOf(address)).toBeUndefined(),
  );
});

describe('a mailbox that takes no password from another program', () => {
  it.each(['a@outlook.com', 'a@Hotmail.co.uk', 'a@live.nl', 'a@msn.com', 'a@outlook.de'])('is %s', (a) => expect(refusesPasswords(a)).toBe(true));
  it.each(['a@gmail.com', 'a@live', 'a@outlook.', 'a@liveworks.com', 'a@my-outlook.com', 'outlook.com', ''])('is not "%s"', (a) => expect(refusesPasswords(a)).toBe(false));
});

describe('the state of a mailbox', () => {
  const ago = () => '5 min ago';
  it('says when it was last checked, if it was', () => {
    expect(stateOf({ state: 'connected', last_checked_at: 1 }, ago)).toBe('Connected. Last checked 5 min ago.');
    expect(stateOf({ state: 'connected', last_checked_at: null }, ago)).toBe('Connected.');
  });
  it('says whether Doppio goes on by itself', () => {
    expect(stateOf({ state: 'retrying', last_checked_at: 1 }, ago)).toContain('tries again by itself');
    expect(stateOf({ state: 'stopped', last_checked_at: 1 }, ago)).toContain('stopped');
  });
});

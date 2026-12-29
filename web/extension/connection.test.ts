import { expect, it } from 'vitest';
import { serverFrom } from './connection.ts';

it.each(['reader@example.org', 'https://reader@example.org', 'http://reader:example@localhost:8080', 'https://:example@example.org/'])(
  'rejects a server address with embedded credentials before requesting access (case %$)',
  (address) => expect(serverFrom(address)).toBeNull(),
);

it.each([
  ['doppio.example.org', 'https://doppio.example.org'],
  [' https://example.org/#/inbox ', 'https://example.org'],
  ['http://[::1]:8080/', 'http://[::1]:8080'],
  ['https://example.org/#/read/someone@example.org', 'https://example.org'],
])('takes only the server origin from %s', (address, origin) => {
  expect(serverFrom(address)).toBe(origin);
});

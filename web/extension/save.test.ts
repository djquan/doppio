import { expect, it } from 'vitest';
import { settle } from '../src/api/client.ts';
import { problem } from './save.ts';

it.each([
  [404, 'needs_newer_app', 'refused'],
  [503, 'not_found', 'refused'],
  [404, 'not_found', 'gone'],
] as const)('a %i with %s tells the highlighter the item is %s', async (status, code, why) => {
  const error = { error: { code, message: 'Could not save the change.' } };
  const result = await settle(Promise.resolve({ response: Response.json(error, { status }), error }));
  if (result.ok) throw new Error('Expected an error response');
  expect(problem(result.failure)).toEqual({ ok: false, why, message: error.error.message });
});

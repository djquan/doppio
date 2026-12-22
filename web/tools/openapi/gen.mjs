// openapi.json references ErrorBody but does not define it (utoipa schema
// registration gap). Until the server registers it, add the definition from
// api/types.rs before generating.
import { readFileSync, writeFileSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { execFileSync } from 'node:child_process';

const here = dirname(fileURLToPath(import.meta.url));
const spec = JSON.parse(readFileSync(join(here, '../../../openapi.json'), 'utf8'));
const schemas = spec.components.schemas;
schemas.ErrorCode ??= {
  type: 'string',
  enum: [
    'invalid', 'unauthorized', 'forbidden', 'not_found', 'conflict',
    'cursor_gone', 'too_large', 'rate_limited', 'upstream', 'internal',
  ],
};
schemas.ErrorBody ??= {
  type: 'object',
  required: ['error'],
  properties: {
    error: {
      type: 'object',
      required: ['code', 'message'],
      properties: {
        code: { $ref: '#/components/schemas/ErrorCode' },
        message: { type: 'string' },
      },
    },
  },
};
const dir = mkdtempSync(join(tmpdir(), 'doppio-openapi-'));
const patched = join(dir, 'openapi.json');
writeFileSync(patched, JSON.stringify(spec));
const out = join(here, '../../src/api/schema.d.ts');
execFileSync(join(here, 'node_modules/.bin/openapi-typescript'), [patched, '-o', out], { stdio: 'inherit' });

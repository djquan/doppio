import { join } from 'node:path';
import { execFileSync } from 'node:child_process';

const here = import.meta.dirname;
execFileSync(
  join(here, 'node_modules/.bin/openapi-typescript'),
  [join(here, '../../../openapi.json'), '-o', join(here, '../../src/api/schema.d.ts')],
  { stdio: 'inherit' },
);

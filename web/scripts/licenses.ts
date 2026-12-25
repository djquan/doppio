import { readFileSync } from 'node:fs';
import type { Plugin } from 'vite';

export function licenses(fonts: ('Literata' | 'SchibstedGrotesk')[]): Plugin {
  return {
    name: 'doppio-licenses',
    generateBundle() {
      for (const path of ['LICENSE', ...fonts.map((font) => `licenses/${font}-OFL.txt`)]) {
        const source = readFileSync(new URL(`../../${path}`, import.meta.url));
        this.emitFile({ type: 'asset', fileName: path === 'LICENSE' ? 'licenses/LICENSE.txt' : path, source });
      }
    },
  };
}

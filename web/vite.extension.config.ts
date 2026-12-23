import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';
import { zipOf } from './scripts/zip.ts';

const root = resolve(import.meta.dirname, 'extension');
const out = resolve(import.meta.dirname, 'dist-extension');

/** The browser extension: a folder to load in Chrome, and the same as a file that Doppio serves. */
export default defineConfig({
  root,
  // An extension has no address of its own while it is built.
  base: './',
  plugins: [
    svelte({ configFile: resolve(import.meta.dirname, 'svelte.config.js') }),
    { name: 'zip', closeBundle: () => writeFileSync(resolve(import.meta.dirname, 'dist/doppio-extension.zip'), zipOf(out, 'doppio-extension')) },
  ],
  build: {
    target: 'chrome144',
    outDir: out,
    emptyOutDir: true,
    modulePreload: false,
    rollupOptions: {
      input: { popup: resolve(root, 'popup.html'), options: resolve(root, 'options.html'), background: resolve(root, 'background.ts'), 'kindle-reader': resolve(root, 'kindle/reader.html'), 'kindle-visit': resolve(root, 'kindle/visit.ts') },
      output: { entryFileNames: '[name].js' },
    },
  },
});

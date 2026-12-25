import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { build, defineConfig } from 'vite';
import { zipOf } from './scripts/zip.ts';
import { licenses } from './scripts/licenses.ts';

const root = resolve(import.meta.dirname, 'extension');
const out = resolve(import.meta.dirname, 'dist-extension');

/** Chrome puts this one into a page as it is, so it is one file that imports nothing. */
const highlighter = () =>
  build({
    configFile: false,
    root,
    logLevel: 'warn',
    build: {
      target: 'chrome144',
      outDir: out,
      emptyOutDir: false,
      copyPublicDir: false,
      rollupOptions: { input: resolve(root, 'page/highlighter.ts'), output: { format: 'iife', entryFileNames: 'highlighter.js' } },
    },
  });

/** The browser extension: a folder to load in Chrome, and the same as a file that Doppio serves. */
export default defineConfig({
  root,
  // An extension has no address of its own while it is built.
  base: './',
  plugins: [
    svelte({ configFile: resolve(import.meta.dirname, 'svelte.config.js') }),
    licenses(['SchibstedGrotesk']),
    {
      name: 'highlighter-and-zip',
      async closeBundle() {
        await highlighter();
        const dist = resolve(import.meta.dirname, 'dist');
        writeFileSync(resolve(dist, 'doppio-extension.zip'), zipOf(out, 'doppio-extension'));
        const { version } = JSON.parse(readFileSync(resolve(out, 'manifest.json'), 'utf8'));
        writeFileSync(resolve(dist, 'doppio-extension.json'), JSON.stringify({ version }));
      },
    },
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

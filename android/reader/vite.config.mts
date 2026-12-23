import { resolve } from 'node:path';

/** One classic script and one style sheet, for the page that shows articles in the app. */
export default {
  root: import.meta.dirname,
  configFile: false,
  publicDir: false,
  logLevel: 'warn',
  build: {
    emptyOutDir: true,
    target: 'chrome124',
    lib: { entry: resolve(import.meta.dirname, 'reader.ts'), formats: ['iife'], name: 'page', fileName: () => 'reader.js', cssFileName: 'reader' },
  },
};

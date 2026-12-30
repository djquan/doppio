import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vitest/config';
import { VitePWA } from 'vite-plugin-pwa';
import { licenses } from './scripts/licenses.ts';

const apiTarget = process.env.DOPPIO_API ?? 'http://127.0.0.1:7380';

export default defineConfig({
  plugins: [
    svelte(),
    licenses(['Literata', 'SchibstedGrotesk']),
    VitePWA({
      registerType: 'prompt',
      injectRegister: false,
      manifest: {
        // What makes this the same app after an update, whatever start_url becomes.
        id: '/',
        name: 'Doppio',
        short_name: 'Doppio',
        description: 'Read feeds and saved pages, and keep what matters.',
        start_url: '/',
        scope: '/',
        display: 'standalone',
        background_color: '#F2F5F4',
        theme_color: '#12463D',
        icons: [
          { src: '/icon-192.png', sizes: '192x192', type: 'image/png' },
          { src: '/icon-512.png', sizes: '512x512', type: 'image/png' },
          { src: '/icon-maskable-512.png', sizes: '512x512', type: 'image/png', purpose: 'maskable' },
          { src: '/icon.svg', sizes: 'any', type: 'image/svg+xml' },
        ],
        share_target: {
          // Only public/share.js answers this address.
          action: '/share',
          method: 'POST',
          enctype: 'multipart/form-data',
          params: {
            title: 'title',
            text: 'text',
            url: 'url',
            files: [{ name: 'file', accept: ['application/pdf', '.pdf', 'application/epub+zip', '.epub'] }],
          },
        },
      },
      workbox: {
        importScripts: ['share.js'],
        globPatterns: ['**/*.{js,css,html,svg,png}', '**/*latin-wght-*.woff2', 'licenses/*.txt'],
        globIgnores: ['share.js'],
        navigateFallback: '/index.html',
        navigateFallbackDenylist: [/^\/api\//, /^\/licenses\//, /\.zip$/],
        cleanupOutdatedCaches: true,
        clientsClaim: true,
        runtimeCaching: [
          {
            // The page stores what it fetches itself, unless the person has signed out meanwhile.
            urlPattern: ({ url, request }) => url.pathname.startsWith('/api/v1/images/') && request.destination === 'image',
            handler: 'CacheFirst',
            options: {
              cacheName: 'doppio-images',
              plugins: [
                {
                  // A proxy may answer with a page, which would then stay in the image's place.
                  cacheWillUpdate: async ({ response }) =>
                    response.status === 200 && response.headers.get('content-length') !== '0' &&
                    response.headers.get('content-type')?.startsWith('image/') ? response : null,
                },
              ],
            },
          },
        ],
      },
    }),
  ],
  server: { port: 5173, proxy: { '/api': apiTarget } },
  build: { target: 'es2023', sourcemap: false },
  test: {
    include: ['{src,extension}/**/*.test.ts'],
    environment: 'node',
    setupFiles: ['src/test-setup.ts'],
  },
});

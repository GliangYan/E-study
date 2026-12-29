import { URL, fileURLToPath } from 'node:url';

import react from '@vitejs/plugin-react';
import { loadEnv } from 'vite';
import { defineConfig } from 'vitest/config';

import { checkListening } from './scripts/check-listening.ts';
import { PREBUNDLED } from './scripts/prebundled.ts';

// The Rust backend during development. Override with VITE_BACKEND_ORIGIN in web/.env.local
// if it listens somewhere else.
const DEFAULT_BACKEND_ORIGIN = 'http://127.0.0.1:8000';

// Paths the development server hands to the backend. Everything the browser requests
// is same-origin, so cookies work without CORS.
const PROXIED_PATHS = ['/api', '/readyz', '/media'];

export default defineConfig(({ mode, command }) => {
  if (command === 'build') checkListening();
  const env = loadEnv(mode, process.cwd(), 'VITE_');
  const proxy = Object.fromEntries(
    PROXIED_PATHS.map((path) => [
      path,
      { target: env.VITE_BACKEND_ORIGIN || DEFAULT_BACKEND_ORIGIN },
    ]),
  );

  return {
    base: mode === 'pages' ? '/E-study/' : '/',
    plugins: [
      react(),
      mode === 'pages' && {
        name: 'estudy-pages-entry',
        transformIndexHtml: {
          order: 'pre',
          handler: (html) =>
            html
              .replace('/src/main.tsx', '/src/demo/main.tsx')
              .replace('<title>E study</title>', '<title>E-study · 英语学习在线体验</title>'),
        },
      },
    ],
    resolve: {
      alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) },
    },
    // Bundled when the server starts, not found late route by route: a
    // dependency found late makes Vite bundle again and reload the page.
    optimizeDeps: { include: [...PREBUNDLED] },
    server: {
      // Opt in to LAN access with VITE_DEV_HOST=0.0.0.0 in web/.env.local.
      // Each host has its own login cookie. Keep API calls on the same host via the proxy.
      host: env.VITE_DEV_HOST || '127.0.0.1',
      port: 5173,
      strictPort: true,
      // Vite clears the terminal when it starts, which would wipe out what the
      // other two services printed when `make dev` runs them together.
      clearScreen: false,
      proxy,
    },
    build: {
      rolldownOptions: {
        output: {
          // Monaco has cyclic module dependencies across its lazy chunks.
          strictExecutionOrder: true,
          // How the build is split. `scripts/check-bundle-size.ts` fails the build
          // when one script goes over 500 kB, so nothing here may quietly grow into one.
          codeSplitting: {
            // A module belongs to the first group that matches it, and to no other:
            // what a library imports is not dragged along into its script.
            includeDependenciesRecursively: false,
            groups: [
              { name: 'monaco', test: /node_modules[\\/]monaco-editor[\\/]/, maxSize: 680000 },
              // Libraries every page runs all of, one script each. Kept apart from the
              // application, so that a change in a page does not make everybody download
              // React again — and apart from each other, so that a new axios is not a new React.
              {
                name: 'react',
                test: /node_modules[\\/](react|react-dom|scheduler|zustand)[\\/]/,
              },
              { name: 'react-router', test: /node_modules[\\/]react-router[\\/]/ },
              { name: 'axios', test: /node_modules[\\/]axios[\\/]/ },
              { name: 'tanstack-query', test: /node_modules[\\/]@tanstack[\\/]/ },
              { name: 'three-core', test: /three[\\/]build[\\/]three\.core/ },
              { name: 'three-renderer', test: /three[\\/]build[\\/]three\.module/ },
              { name: 'dayjs', test: /node_modules[\\/]dayjs[\\/]/ },
              // Everything else from node_modules — the component library above all —
              // is split by which pages use it. The sign-in page gets the form and the
              // button; tables, date pickers and trees are only downloaded by the pages
              // that show them. A group too small to be worth a request joins its neighbour.
              {
                name: 'vendor',
                test: /node_modules/,
                entriesAware: true,
                entriesAwareMergeThreshold: 5_000,
              },
            ],
          },
        },
      },
    },
    test: {
      environment: 'jsdom',
      setupFiles: ['./src/test/setup.ts'],
      // Mock implementations set in one test must not leak into the next.
      restoreMocks: true,
      // A test that types into a real page takes a second or two on an idle machine
      // and four times that on one that is busy with other things (measured: 1.6 s
      // on its own, 6.7 s in a full run under load). Vitest's default of five
      // seconds then reports the load of the machine as a failure of the code. A
      // wrong assertion still fails at once; only a hang takes longer to be called
      // one. Keep it above the wait set in `src/test/setup.ts`, so that an element
      // that never appears is reported as missing, not as a timeout of the test.
      testTimeout: 12_000,
    },
  };
});

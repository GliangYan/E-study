// What the development server bundles before it serves the first page.
//
// Vite looks through what the entry point imports, and finds the rest when a
// request for it arrives. Every route here is lazy, so dependencies of theirs
// were found only when their route was first asked for. Vite then bundled
// again and reloaded the page — in the middle of a first sign-in, once, which
// ended in the error boundary with two copies of a module in the page.
// Naming all of them here has them bundled when the server starts instead.
//
// `prebundled.test.ts` keeps this list equal to the dependencies in
// `package.json`, so that a dependency added later is not found late again.
//
// Node runs this file as it is: it strips the types itself. So only syntax
// that can be stripped is used here, and imports name their extension.

import path from 'node:path';
import { fileURLToPath } from 'node:url';

const web = fileURLToPath(new URL('..', import.meta.url));

export const packageJsonPath = path.join(web, 'package.json');

export const PREBUNDLED: readonly string[] = [
  '@ant-design/icons',
  '@tanstack/react-query',
  'antd',
  'axios',
  'dayjs',
  'gsap',
  'monaco-editor',
  'react',
  'react-dom',
  'react-router',
  'three',
  'ts-fsrs',
  'zustand',
];

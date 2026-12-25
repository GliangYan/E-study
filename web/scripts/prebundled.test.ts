// @vitest-environment node
// Every dependency the application runs is bundled by the development server
// before the first page is served. The server finds what a lazy route imports
// only when that route is first asked for; it then bundles again and reloads
// the page — in the middle of a first sign-in, once, which landed in the error
// boundary. This reads `package.json` from disk, so it runs in Node.

import { readFileSync } from 'node:fs';

import { describe, expect, it } from 'vitest';

import { PREBUNDLED, packageJsonPath } from './prebundled.ts';

/** The names in `dependencies`, when `value` is a `package.json` that has them. */
function dependenciesOf(value: unknown): string[] {
  if (typeof value !== 'object' || value === null || !('dependencies' in value)) return [];
  const { dependencies } = value;
  if (typeof dependencies !== 'object' || dependencies === null) return [];
  return Object.keys(dependencies);
}

describe('what the development server bundles before the first page', () => {
  it('is every dependency the application runs', () => {
    const dependencies = dependenciesOf(JSON.parse(readFileSync(packageJsonPath, 'utf8')));

    // A dependency missing here is one the server finds late, and reloads for.
    expect([...PREBUNDLED].sort()).toEqual(dependencies.sort());
  });
});

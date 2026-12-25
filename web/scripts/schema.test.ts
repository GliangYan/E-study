// @vitest-environment node
// The generated types must come from the snapshot that is committed. A
// snapshot changed without the types being generated again would leave the
// frontend compiling against shapes the backend no longer answers with.
//
// This reads files by their place on disk, so it runs in Node and not in the
// browser-like environment of the page tests: there `import.meta.url` is not
// a `file:` address, and where a module sits cannot be learned from it.

import { readFileSync } from 'node:fs';

import { describe, expect, it } from 'vitest';

import { generatedPath, snapshotPath, stampOf } from './snapshot-stamp.ts';

describe('the generated API types', () => {
  it('come from the committed snapshot of the interface document', () => {
    const firstLine = readFileSync(generatedPath, 'utf8').split('\n')[0] ?? '';

    expect(firstLine).toContain(stampOf(readFileSync(snapshotPath)));
  });

  it('are told apart from another snapshot', () => {
    // The check above is only worth anything if a changed snapshot gives a
    // different stamp.
    expect(stampOf('{"openapi":"3.1.0"}')).not.toBe(stampOf('{"openapi":"3.1.1"}'));
  });
});

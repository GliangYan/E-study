// Generates web/src/shared/api/schema.d.ts, the TypeScript shapes of the API,
// from contracts/openapi.json.
//
//   make openapi        (at the repository root: writes the snapshot)
//   npm run gen:api     (here: writes the types from it)
//
// openapi-typescript builds its output with the compiler API of TypeScript 5,
// which TypeScript 7 — what this project is checked with — does not have. So it
// is not a dependency of this project: it runs through `npm exec` with its own
// TypeScript 5, pinned below, and installs nothing into node_modules. The first
// run needs the network. The result is committed, and neither building nor
// testing needs this script or the network.
//
// Node runs this file as it is, stripping the types itself.

import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';

import { generatedPath, snapshotPath, stampOf } from './snapshot-stamp.ts';

// Both pinned on purpose: a new version of either may generate something else,
// and a diff in a generated file should mean the API changed.
const TOOL_PACKAGES = ['--package=openapi-typescript@7.13.0', '--package=typescript@5.9.3'];

const scratch = path.join(os.tmpdir(), `estudy-schema-${process.pid}.d.ts`);

execFileSync(
  'npm',
  [
    'exec',
    '--yes',
    ...TOOL_PACKAGES,
    '--',
    'openapi-typescript',
    snapshotPath,
    '--output',
    scratch,
  ],
  // The generator's own warnings belong on the screen of whoever runs this.
  { stdio: ['ignore', 'inherit', 'inherit'] },
);

const stamp = stampOf(readFileSync(snapshotPath));
const header =
  `// Generated from contracts/openapi.json (${stamp}) by \`npm run gen:api\`. ` +
  'Do not edit it: change the handlers, run `make openapi`, then run that again.\n';

writeFileSync(generatedPath, header + readFileSync(scratch, 'utf8'));
// The one line this script has to say, and the reason it was run.
process.stdout.write(`schema.d.ts was generated from the snapshot ${stamp}.\n`);

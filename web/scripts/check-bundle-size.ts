// Checks the build that `vite build` just wrote: no script of it may be over
// 500 kB. This is the last step of `npm run build`, so of `make build` too — a
// build with a script that big does not pass.
//
//   node scripts/check-bundle-size.ts [dist 目录]
//
// Exits with 1 when a script is over the limit, and also when there is nothing
// built to check.
//
// Node runs this file as it is, stripping the types itself.

import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { chunksIn, reportOf, reportText } from './bundle-size.ts';

const web = fileURLToPath(new URL('..', import.meta.url));
const dist = process.argv[2] ?? path.join(web, 'dist');

try {
  const report = reportOf(chunksIn(dist));
  process.stdout.write(reportText(report) + '\n');
  if (report.over.length > 0) process.exitCode = 1;
} catch (error) {
  const reason = error instanceof Error ? error.message : String(error);
  process.stderr.write(`The build could not be checked: ${reason}\n`);
  process.exitCode = 1;
}

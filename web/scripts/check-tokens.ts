// The last step of `npm run lint`: the component library is given the colours
// of `src/styles/tokens.css`, and the ink and the pen read on the paper. The
// stylesheet is the one place a colour is written; `src/app/theme.ts` repeats
// the few the library must know, and this holds the two together — a lint
// that passes with the two apart would let a component be a colour of its own.
//
//   node scripts/check-tokens.ts
//
// Exits with 1 when they disagree.
//
// Node runs this file as it is, stripping the types itself.

import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

import { themeConfig } from '../src/app/theme.ts';

import { disagreementsOf } from './tokens.ts';

const stylesheet = fileURLToPath(new URL('../src/styles/tokens.css', import.meta.url));
const disagreements = disagreementsOf(themeConfig, readFileSync(stylesheet, 'utf8'));

if (disagreements.length === 0) {
  process.stdout.write('Theme tokens and contrast ratios verified.\n');
} else {
  for (const line of disagreements) process.stdout.write(`${line}\n`);
  process.exitCode = 1;
}

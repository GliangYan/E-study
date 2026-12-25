// How big one script of the build may be, and the verdict on a build.
//
// `check-bundle-size.ts` runs this after `vite build`, as the last step of
// `npm run build` — so of `make build` too. It is what makes "no script over
// 500 kB" a rule rather than a number in a document.
//
// Node runs these files as they are, stripping the types itself. So only
// syntax that can be stripped is used here, and imports name their extension.

import { readdirSync, statSync } from 'node:fs';
import path from 'node:path';

// 500 kB as Vite counts it: 500,000 bytes, uncompressed. That is the size Vite
// itself warns about, so the two never disagree about what is over. A script
// of exactly this size is within the limit; one byte more is not.
//
// It is a limit to be kept, not moved. When a script goes over, what is to
// change is how the build splits it (vite.config.ts), not this number.
export const CHUNK_LIMIT = 500_000;

// How many of the biggest scripts are listed when all of them are within the limit.
const LISTED = 5;

export type Chunk = {
  // Where the script is, from the root of the build: `assets/index-Dao6pZD7.js`.
  file: string;
  bytes: number;
};

export type SizeReport = {
  // Every script of the build, the biggest first.
  chunks: Chunk[];
  // Those beyond `CHUNK_LIMIT`, the biggest first. Empty when the build passes.
  over: Chunk[];
  // How big the build is altogether.
  total: number;
};

/**
 * The scripts of a built `dist` directory, with their sizes. Only scripts are
 * measured: a style sheet or an image is not what grows when a page comes to
 * depend on a large library.
 *
 * Throws when there is no script there. A build with nothing to check is not a
 * build that passes.
 */
export function chunksIn(dist: string): Chunk[] {
  const assets = path.join(dist, 'assets');
  let names: string[];
  try {
    names = readdirSync(assets, { recursive: true, encoding: 'utf8' });
  } catch {
    names = [];
  }

  const found: Chunk[] = [];
  for (const name of names) {
    if (!name.endsWith('.js')) continue;
    const file = path.join(assets, name);
    found.push({ file: path.join('assets', name), bytes: statSync(file).size });
  }
  if (found.length === 0) {
    throw new Error(
      `${assets} has no scripts in it: nothing was built that could be checked. Build first.`,
    );
  }
  return found;
}

/** The verdict on a build from the sizes of its scripts. */
export function reportOf(chunks: readonly Chunk[]): SizeReport {
  // The biggest first; of the same size, by name, so that two builds of the
  // same thing say the same thing.
  const sorted = [...chunks].sort((a, b) => b.bytes - a.bytes || (a.file < b.file ? -1 : 1));
  return {
    chunks: sorted,
    over: sorted.filter((chunk) => chunk.bytes > CHUNK_LIMIT),
    total: chunks.reduce((sum, chunk) => sum + chunk.bytes, 0),
  };
}

const kilobytes = (bytes: number): string => `${(bytes / 1000).toFixed(1)} kB`;

const counted = (count: number, thing: string): string =>
  `${count} ${thing}${count === 1 ? '' : 's'}`;

/** What the check says of a build: what was measured, and what is over. */
export function reportText(report: SizeReport): string {
  const { chunks, over, total } = report;
  const opening =
    `${counted(chunks.length, 'script')}, ${kilobytes(total)} in all, ` +
    `at most ${kilobytes(CHUNK_LIMIT)} each. `;
  const lines = [
    over.length === 0
      ? `${opening}None goes over. The biggest:`
      : `${opening}${over.length === 1 ? 'One of them goes' : `${over.length} of them go`} over:`,
  ];

  // Every script that is over; otherwise a few of the biggest, to see what the build is made of.
  const shown = Math.max(LISTED, over.length);
  for (const chunk of chunks.slice(0, shown)) {
    const marked = over.includes(chunk) ? '  — over' : '';
    lines.push(`  ${kilobytes(chunk.bytes).padStart(9)}   ${chunk.file}${marked}`);
  }

  if (over.length > 0) {
    lines.push(
      'What is over is to be split smaller in vite.config.ts, not let through by raising the limit.',
    );
  }
  return lines.join('\n');
}

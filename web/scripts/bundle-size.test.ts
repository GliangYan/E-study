// @vitest-environment node
// `npm run build` ends with a check that no script of the build goes beyond
// 500 kB, so that `make build` fails when one does. A limit that nothing
// enforces is a limit that gets quietly left behind. This makes directories
// with files of exact sizes and runs the check as a process, so it runs in
// Node.

import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { afterEach, describe, expect, it } from 'vitest';

import { CHUNK_LIMIT, chunksIn, reportOf, reportText } from './bundle-size.ts';

const script = fileURLToPath(new URL('./check-bundle-size.ts', import.meta.url));

const made: string[] = [];

/** A directory of the given shape, remembered so that it is removed afterwards. */
function directoryOf(shape: Record<string, number | null>): string {
  const root = mkdtempSync(path.join(os.tmpdir(), 'estudy-bundle-'));
  made.push(root);
  for (const [name, bytes] of Object.entries(shape)) {
    const file = path.join(root, name);
    mkdirSync(path.dirname(file), { recursive: true });
    writeFileSync(file, bytes === null ? '<html></html>' : Buffer.alloc(bytes));
  }
  return root;
}

/** A built `dist` directory whose `assets/` holds scripts of the given sizes. */
function distWith(scripts: Record<string, number>): string {
  return directoryOf(
    Object.fromEntries(Object.entries(scripts).map(([name, bytes]) => [`assets/${name}`, bytes])),
  );
}

/** Runs the check on a directory, the way `npm run build` does after `vite build`. */
function check(dist: string) {
  return spawnSync(process.execPath, [script, dist], { encoding: 'utf8' });
}

afterEach(() => {
  for (const root of made.splice(0)) rmSync(root, { recursive: true, force: true });
});

describe('the limit', () => {
  it('is 500 kB as Vite counts it: 500,000 bytes, the size it warns about too', () => {
    expect(CHUNK_LIMIT).toBe(500_000);
  });
});

describe('what is measured', () => {
  it('is the scripts of the build, and nothing else: styles, images and the page are not scripts', () => {
    const dist = directoryOf({
      'index.html': null,
      'assets/index-Dao6pZD7.js': 1200,
      'assets/index-Dao6pZD7.css': 900_000,
      'assets/logo-B1n3xk2V.svg': 700_000,
      'favicon.svg': 600_000,
    });

    expect(chunksIn(dist)).toEqual([{ file: 'assets/index-Dao6pZD7.js', bytes: 1200 }]);
  });

  it('is a script wherever the build put it, in a directory of its own included', () => {
    const dist = distWith({ 'index-Dao6pZD7.js': 100, 'icons/PlusOutlined-CE5Jy_Mr.js': 700_001 });

    const { over } = reportOf(chunksIn(dist));

    expect(over).toEqual([{ file: 'assets/icons/PlusOutlined-CE5Jy_Mr.js', bytes: 700_001 }]);
  });

  it('is not nothing: a build with no scripts is refused, not passed', () => {
    const dist = directoryOf({ 'index.html': null, 'assets/index-Dao6pZD7.css': 10 });

    expect(() => chunksIn(dist)).toThrow(/no scripts/);
    expect(() => chunksIn(path.join(dist, 'not-there'))).toThrow(/no scripts/);
  });
});

describe('the verdict', () => {
  it('passes a script of exactly 500 kB', () => {
    const { over } = reportOf(chunksIn(distWith({ 'antd-D1o5Q8mV.js': 500_000 })));

    expect(over).toEqual([]);
  });

  it('fails one byte more', () => {
    const { over } = reportOf(chunksIn(distWith({ 'antd-D1o5Q8mV.js': 500_001 })));

    expect(over).toEqual([{ file: 'assets/antd-D1o5Q8mV.js', bytes: 500_001 }]);
  });

  it('passes when every script is under the limit, and adds them up', () => {
    const { over, total } = reportOf(
      chunksIn(distWith({ 'index-Dao6pZD7.js': 1200, 'react-vendor-CkqG7x5R.js': 499_999 })),
    );

    expect(over).toEqual([]);
    expect(total).toBe(501_199);
  });

  it('names every script that is over, the biggest first', () => {
    const { over } = reportOf(
      chunksIn(
        distWith({
          'index-Dao6pZD7.js': 814_344,
          'react-vendor-CkqG7x5R.js': 190_000,
          'antd-D1o5Q8mV.js': 612_000,
          'LogsPage-K3t2Yg0e.js': 500_001,
        }),
      ),
    );

    expect(over.map((chunk) => chunk.file)).toEqual([
      'assets/index-Dao6pZD7.js',
      'assets/antd-D1o5Q8mV.js',
      'assets/LogsPage-K3t2Yg0e.js',
    ]);
  });
});

describe('what it says', () => {
  it('lists the biggest scripts with their sizes, and marks the ones that are over', () => {
    const text = reportText(
      reportOf(
        chunksIn(
          distWith({
            'index-Dao6pZD7.js': 814_344,
            'antd-D1o5Q8mV.js': 612_000,
            'react-vendor-CkqG7x5R.js': 190_000,
          }),
        ),
      ),
    );

    expect(text).toContain('814.3 kB');
    expect(text).toContain('assets/index-Dao6pZD7.js');
    expect(text).toContain('assets/antd-D1o5Q8mV.js');
    expect(text).toContain('2 of them go over');
    // A script that is within the limit is listed without a mark.
    expect(text).toContain('190.0 kB   assets/react-vendor-CkqG7x5R.js\n');
  });

  it('says plainly that nothing is over when nothing is', () => {
    const text = reportText(reportOf(chunksIn(distWith({ 'antd-D1o5Q8mV.js': 12_345 }))));

    expect(text).toContain('1 script, 12.3 kB in all');
    expect(text).toContain('None goes over');
    expect(text).not.toContain('go over:');
  });
});

describe('the check that `npm run build` ends with', () => {
  it('passes a build whose scripts are all under the limit', () => {
    const result = check(distWith({ 'index-Dao6pZD7.js': 1200, 'antd-D1o5Q8mV.js': 499_999 }));

    expect(result.status).toBe(0);
    expect(result.stdout).toContain('None goes over');
  });

  it('stops the build when one script is over, and says which', () => {
    const result = check(distWith({ 'index-Dao6pZD7.js': 814_344, 'antd-D1o5Q8mV.js': 12_000 }));

    expect(result.status).toBe(1);
    expect(result.stdout).toContain('assets/index-Dao6pZD7.js');
    expect(result.stdout).toContain('814.3 kB');
  });

  it('does not pass a build that is not there to be checked', () => {
    const result = check(path.join(os.tmpdir(), 'estudy-bundle-never-built'));

    expect(result.status).toBe(1);
    expect(result.stderr).toContain('no scripts');
  });
});

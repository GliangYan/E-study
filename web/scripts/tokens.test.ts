// @vitest-environment node
// `npm run lint` ends with a check that the component library is given the
// colours of `src/styles/tokens.css` — so that no component is a colour of its
// own — and that the ink and the pen read on the paper. The stylesheet is read
// with Node, so the check is a script, and this is its test.

import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

import { describe, expect, it } from 'vitest';

import { colourIn, contrastBetween, disagreementsOf } from './tokens.ts';

const script = fileURLToPath(new URL('./check-tokens.ts', import.meta.url));

const STYLESHEET = `
:root {
  --paper: #f7f4ee;
  --sheet: #fDfBf7;
  --ink: #1f1b16;
  --ink-soft: #5e554a;
  --pen: #2A4F9E;
  --pen-wash: rgb(42 79 158 / 8%);
}
`;

/** The colours of the stylesheet above, as the library is given them when the two agree. */
const AGREED = {
  colorPrimary: '#2a4f9e',
  colorLink: '#2a4f9e',
  colorBgLayout: '#f7f4ee',
  colorBgContainer: '#fdfbf7',
  colorText: '#1f1b16',
  colorTextSecondary: '#5e554a',
};

describe('a colour of the stylesheet', () => {
  it('is read as it is written, in small letters whatever the case it was written in', () => {
    expect(colourIn(STYLESHEET, 'sheet')).toBe('#fdfbf7');
    expect(colourIn(STYLESHEET, 'ink-soft')).toBe('#5e554a');
  });

  it('is nothing where the token is not there, or is given something else than a colour of six digits', () => {
    expect(colourIn(STYLESHEET, 'pen-deep')).toBeNull();
    expect(colourIn(STYLESHEET, 'pen-wash')).toBeNull();
  });
});

describe('the contrast of two colours', () => {
  it('is one between a colour and itself, and is counted as the guidelines count it', () => {
    expect(contrastBetween('#1f1b16', '#1f1b16')).toBeCloseTo(1, 5);
    // Black on white is twenty-one to one.
    expect(contrastBetween('#000000', '#ffffff')).toBeCloseTo(21, 0);
    expect(contrastBetween('#2a4f9e', '#ffffff')).toBeGreaterThan(7);
  });

  it('is the same whichever of the two comes first', () => {
    expect(contrastBetween('#2a4f9e', '#f7f4ee')).toBeCloseTo(
      contrastBetween('#f7f4ee', '#2a4f9e'),
      10,
    );
  });
});

describe('what the theme and the stylesheet disagree about', () => {
  it('is nothing when the library is given the colours of the stylesheet', () => {
    expect(disagreementsOf({ token: AGREED }, STYLESHEET)).toEqual([]);
  });

  it('is said of each colour the library is given that is not the one of the stylesheet', () => {
    const theme = { token: { ...AGREED, colorLink: '#1677ff', colorBgLayout: '#ffffff' } };

    expect(disagreementsOf(theme, STYLESHEET)).toEqual([
      'colorLink is #1677ff; the stylesheet gives --pen #2a4f9e',
      'colorBgLayout is #ffffff; the stylesheet gives --paper #f7f4ee',
    ]);
  });

  it('is said of a theme that leaves a colour out', () => {
    const leftOut: Partial<typeof AGREED> = { ...AGREED };
    delete leftOut.colorLink;

    expect(disagreementsOf({ token: leftOut }, STYLESHEET)).toEqual([
      'colorLink is not given; the stylesheet gives --pen #2a4f9e',
    ]);
  });

  it('is said of a colour too light to be read on what it is laid on, though the theme is given it as it is', () => {
    const pale = STYLESHEET.replace('--ink-soft: #5e554a;', '--ink-soft: #b9b2a8;');

    expect(disagreementsOf({ token: { ...AGREED, colorTextSecondary: '#b9b2a8' } }, pale)).toEqual([
      '--ink-soft on --paper is 1.9 to 1, under the 4.5 it takes to read',
    ]);
  });

  it('is said of a colour of the stylesheet that is not there to be read', () => {
    const without = STYLESHEET.replace('--ink-soft: #5e554a;', '');

    expect(disagreementsOf({ token: AGREED }, without)).toEqual([
      'colorTextSecondary is #5e554a; the stylesheet gives --ink-soft nothing',
      '--ink-soft on --paper is not a colour to read',
    ]);
  });
});

describe('the check as it runs in `npm run lint`', () => {
  it('passes on the stylesheet and the theme as they are', () => {
    const run = spawnSync(process.execPath, [script], { encoding: 'utf8' });

    expect(run.stderr).toBe('');
    expect(run.status).toBe(0);
  });
});

// What the component library is given must be what `src/styles/tokens.css`
// says: the stylesheet is the one place a colour is written. This reads a
// colour out of a stylesheet, counts contrast as the accessibility guidelines
// do, and says where a theme and a stylesheet disagree. `check-tokens.ts`
// runs it on the real ones; nothing here needs Node, so it is tested as it is.

/** Of a theme, the colours that are compared with the stylesheet. */
interface Colours {
  colorPrimary: string;
  colorLink: string;
  colorBgLayout: string;
  colorBgContainer: string;
  colorText: string;
  colorTextSecondary: string;
}

/** The colours the library is given, and the token of the stylesheet each is. */
const GIVEN: ReadonlyArray<[colour: keyof Colours, token: string]> = [
  ['colorPrimary', 'pen'],
  ['colorLink', 'pen'],
  ['colorBgLayout', 'paper'],
  ['colorBgContainer', 'sheet'],
  ['colorText', 'ink'],
  ['colorTextSecondary', 'ink-soft'],
];

/** What must read on what — a token of the stylesheet, or a colour as written — and the contrast it takes. */
const READABLE: ReadonlyArray<[written: string, on: string, least: number]> = [
  ['pen', 'sheet', 4.5],
  ['ink', 'sheet', 7],
  ['pen', 'paper', 4.5],
  ['ink', 'paper', 7],
  ['ink-soft', 'paper', 4.5],
];

/** The colour a token is given in a stylesheet, in small letters; nothing where it is not a colour of six digits. */
export function colourIn(tokens: string, token: string): string | null {
  const found = new RegExp(`--${token}:\\s*(#[0-9a-fA-F]{6});`).exec(tokens);
  return found?.[1]?.toLowerCase() ?? null;
}

/** A token as it is written in a stylesheet; a colour as it is. */
const writtenAs = (token: string): string => (token.startsWith('#') ? token : `--${token}`);

/** How much lighter one colour is than another, as the Web Content Accessibility Guidelines count it. */
export function contrastBetween(one: string, other: string): number {
  const channels = (written: string): number[] =>
    [1, 3, 5].map((at) => parseInt(written.slice(at, at + 2), 16) / 255);
  const lightness = (written: string): number => {
    const [red = 0, green = 0, blue = 0] = channels(written).map((value) =>
      value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4,
    );
    return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
  };
  const [lighter = 0, darker = 0] = [lightness(one), lightness(other)].sort((a, b) => b - a);
  return (lighter + 0.05) / (darker + 0.05);
}

/** Where a theme and a stylesheet disagree, each on a line of its own; nothing where they agree. */
export function disagreementsOf(theme: { token?: Partial<Colours> }, tokens: string): string[] {
  const given = theme.token ?? {};
  const said: string[] = [];

  for (const [colour, token] of GIVEN) {
    const ofTheme = given[colour];
    const ofSheet = colourIn(tokens, token);
    if (ofTheme === undefined) {
      said.push(`${colour} is not given; the stylesheet gives --${token} ${ofSheet ?? 'nothing'}`);
    } else if (ofTheme.toLowerCase() !== ofSheet) {
      said.push(`${colour} is ${ofTheme}; the stylesheet gives --${token} ${ofSheet ?? 'nothing'}`);
    }
  }

  for (const [written, on, least] of READABLE) {
    const writtenIn = written.startsWith('#') ? written : colourIn(tokens, written);
    const onIn = on.startsWith('#') ? on : colourIn(tokens, on);
    if (writtenIn === null || onIn === null) {
      said.push(`${writtenAs(written)} on ${writtenAs(on)} is not a colour to read`);
      continue;
    }
    const contrast = contrastBetween(writtenIn, onIn);
    if (contrast < least) {
      said.push(
        `${writtenAs(written)} on ${writtenAs(on)} is ${contrast.toFixed(1)} to 1, under the ${least} it takes to read`,
      );
    }
  }

  return said;
}

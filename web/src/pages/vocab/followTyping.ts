/**
 * Typing a word after it, letter by letter: how far the word stands, and what
 * the next key pressed comes to.
 *
 * Nothing here touches a keyboard or a page. The page keeps the state and
 * asks about each key as it arrives, so that every rule of the typing can be
 * tried out on its own.
 */

/** Where a word being typed stands. */
export interface TypingState {
  /** The word's own spelling of the letters typed so far: what is shown is what the dictionary spells. */
  typed: string;
  /** The last letter has been typed. Nothing more is taken. */
  done: boolean;
}

/** What a key pressed came to. */
export type Outcome = 'correct' | 'wrong' | 'complete' | 'ignored';

/** The modifiers that turn a key press into a shortcut instead of a letter. */
export interface Modifiers {
  ctrl: boolean;
  meta: boolean;
  alt: boolean;
}

/** The two ways of writing an apostrophe are one letter. */
const APOSTROPHES: ReadonlySet<string> = new Set(["'", '’']);

/** Whether `typed` is the character `expected`: the same mark, or the same letter in either case. */
export function sameChar(typed: string, expected: string): boolean {
  if (typed === expected) return true;
  if (APOSTROPHES.has(typed) && APOSTROPHES.has(expected)) return true;
  return typed.toLowerCase() === expected.toLowerCase();
}

/**
 * What comes of pressing `key` while the word stands at `state`. A character
 * of the word is taken, the last of them completing the word. A wrong key
 * changes nothing: the word goes on waiting for its next letter, wherever
 * that key meant to land. Shortcuts are not the typing's business, and are
 * ignored; so are the keys that are no character, such as `Enter` and
 * `ArrowLeft`.
 */
export function step(
  state: TypingState,
  target: string,
  key: string,
  modifiers: Modifiers,
): { state: TypingState; outcome: Outcome } {
  if (state.done || modifiers.ctrl || modifiers.meta || modifiers.alt) {
    return { state, outcome: 'ignored' };
  }
  // A character is one code point; the name of a key is a word.
  if (Array.from(key).length !== 1) return { state, outcome: 'ignored' };
  const expected = Array.from(target.slice(state.typed.length))[0];
  if (expected === undefined) return { state, outcome: 'ignored' };
  if (!sameChar(key, expected)) return { state, outcome: 'wrong' };
  const typed = state.typed + expected;
  const done = typed.length === target.length;
  return { state: { typed, done }, outcome: done ? 'complete' : 'correct' };
}

/** The word with its last letter taken off. Nothing is below the beginning, and nothing once the word is done. */
export function backspace(state: TypingState): TypingState {
  if (state.done || state.typed === '') return state;
  return { typed: Array.from(state.typed).slice(0, -1).join(''), done: false };
}

/** A word with nothing typed yet. */
export function startState(): TypingState {
  return { typed: '', done: false };
}

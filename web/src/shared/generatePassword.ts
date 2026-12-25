import { PASSWORD_MAX_LENGTH } from './limits';

/**
 * Letters and digits with nothing in them that is easy to mistake for
 * something else when read aloud or typed by somebody who did not choose it:
 * no `0` or `O`, no `1`, `I` or `l`.
 */
export const ALPHABET = 'ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789';
const DIGITS = ALPHABET.replace(/[^0-9]/g, '');

/** Long enough that nobody guesses it, short enough to be typed once and changed. */
export const GENERATED_PASSWORD_LENGTH = 16;

/**
 * A password for an account somebody else will sign in to once and change:
 * the rules of the backend are met by construction — letters, and something
 * that is not letters — so it is never refused for what it is made of.
 *
 * The numbers come from the browser's own source of randomness.
 */
/** The character at `index`, going round the alphabet. */
function characterAt(alphabet: string, index: number): string {
  const character = alphabet[index % alphabet.length];
  // Cannot happen with the alphabets here, and better said than assumed.
  if (character === undefined) throw new Error('an alphabet with nothing in it has no characters');
  return character;
}

export function generatePassword(length = GENERATED_PASSWORD_LENGTH): string {
  const random = new Uint32Array(Math.min(Math.max(length, 2), PASSWORD_MAX_LENGTH));
  globalThis.crypto.getRandomValues(random);

  const characters = Array.from(random, (value) => characterAt(ALPHABET, value));
  // Sometimes nothing but letters comes out, which the backend refuses: one is a digit then.
  if (!characters.some((character) => DIGITS.includes(character))) {
    characters[characters.length - 1] = characterAt(DIGITS, random[random.length - 1] ?? 0);
  }
  return characters.join('');
}

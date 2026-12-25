import { afterEach, describe, expect, it, vi } from 'vitest';

import { ALPHABET, GENERATED_PASSWORD_LENGTH, generatePassword } from './generatePassword';

const samples = (count: number): string[] =>
  Array.from({ length: count }, () => generatePassword());

/** Those of `passwords` that `isWrong` holds for, so that one assertion names every offender. */
const offenders = (passwords: string[], isWrong: (password: string) => boolean): string[] =>
  passwords.filter(isWrong);

afterEach(() => {
  vi.restoreAllMocks();
});

describe('a generated password', () => {
  it('is as long as it says', () => {
    const wrongLength = samples(50).filter(
      (password) => password.length !== GENERATED_PASSWORD_LENGTH,
    );

    expect(wrongLength).toEqual([]);
    expect(generatePassword(12)).toHaveLength(12);
  });

  it('has what the backend insists on: letters, and something that is not letters', () => {
    const passwords = samples(200);

    expect(offenders(passwords, (password) => !/[A-Za-z]/.test(password))).toEqual([]);
    expect(offenders(passwords, (password) => !/[0-9]/.test(password))).toEqual([]);
  });

  it('has a digit even when the random numbers all point at letters', () => {
    // Every random number is 0, which is always the first character of the alphabet.
    vi.spyOn(globalThis.crypto, 'getRandomValues').mockImplementation((array) => {
      new Uint32Array(array.buffer).fill(0);
      return array;
    });

    expect(generatePassword()).toMatch(/[0-9]/);
  });

  it('is made of the alphabet and nothing else', () => {
    expect(
      offenders(samples(200), (password) => new RegExp(`[^${ALPHABET}]`).test(password)),
    ).toEqual([]);
  });

  it('has nothing in it that is easy to mistake for something else', () => {
    // It is read aloud, and typed once by somebody who did not choose it.
    expect(offenders(samples(200), (password) => /[0O1lI]/.test(password))).toEqual([]);
  });

  it('is not the same one twice', () => {
    expect(new Set(samples(200)).size).toBeGreaterThan(190);
  });
});

import { describe, expect, it } from 'vitest';

import { backspace, sameChar, startState, step } from './followTyping';
import type { Outcome, TypingState } from './followTyping';

/** One key pressed with none of the modifiers that turn it into a shortcut. */
function press(state: TypingState, target: string, key: string) {
  return step(state, target, key, { ctrl: false, meta: false, alt: false });
}

/** The state after `typed`, the beginning of a word, has been typed. */
function havingTyped(typed: string): TypingState {
  return { typed, done: false };
}

/** Typing `keys` one after another: what each came to, and where it leaves the word. */
function typeOut(target: string, keys: string[]) {
  let state = startState();
  const outcomes: Outcome[] = [];
  for (const key of keys) {
    const pressed = press(state, target, key);
    outcomes.push(pressed.outcome);
    state = pressed.state;
  }
  return { outcomes, state };
}

/** The keys that spell `word` exactly. */
function spelling(word: string): string[] {
  return Array.from(word);
}

describe('a letter typed', () => {
  it('a right letter is taken', () => {
    expect(press(startState(), 'cancel', 'c')).toEqual({
      state: { typed: 'c', done: false },
      outcome: 'correct',
    });
    expect(press(havingTyped('can'), 'cancel', 'c')).toEqual({
      state: { typed: 'canc', done: false },
      outcome: 'correct',
    });
  });

  it('letters ignore case', () => {
    // The word is shown as the dictionary spells it; what is typed may be either case.
    expect(press(startState(), 'Mr.', 'm').state.typed).toBe('M');
    expect(press(havingTyped('M'), 'Mr.', 'R').state.typed).toBe('Mr');
    expect(press(havingTyped('M'), 'Mr.', 'r').outcome).toBe('correct');
    // A dot is a dot: a comma or a full stop of another script is a mistake.
    expect(press(havingTyped('Mr'), 'Mr.', '.').outcome).toBe('complete');
    expect(press(havingTyped('Mr'), 'Mr.', ',').outcome).toBe('wrong');
    expect(press(havingTyped('Mr'), 'Mr.', '。').outcome).toBe('wrong');
  });

  it.each(['don’t', 'ice cream', 'avant-garde', 'Mr.'])(
    'other characters must match: %s',
    (word) => {
      const { outcomes, state } = typeOut(word, spelling(word));

      expect(outcomes.at(-1)).toBe('complete');
      expect(outcomes.slice(0, -1)).toEqual(
        Array.from({ length: word.length - 1 }, () => 'correct'),
      );
      expect(state).toEqual({ typed: word, done: true });
    },
  );

  it('a wrong letter is refused and nothing is typed', () => {
    const state = havingTyped('can');

    expect(press(state, 'cancel', 'x')).toEqual({ state, outcome: 'wrong' });
    expect(press(state, 'cancel', 'Z')).toEqual({ state, outcome: 'wrong' });
    // The right letter one place too early is wrong too.
    expect(press(state, 'cancel', 'e').outcome).toBe('wrong');
  });

  it('a space, an apostrophe and a hyphen have to be typed where the word has them', () => {
    expect(press(havingTyped('ice'), 'ice cream', ' ').outcome).toBe('correct');
    expect(press(havingTyped('ice'), 'ice cream', 'c').outcome).toBe('wrong');
    expect(press(havingTyped('don'), 'don’t', "'").outcome).toBe('correct');
    expect(press(havingTyped('don'), 'don’t', ' ').outcome).toBe('wrong');
    expect(press(havingTyped('avant'), 'avant-garde', '-').outcome).toBe('correct');
    expect(press(havingTyped('avant'), 'avant-garde', '_').outcome).toBe('wrong');
  });

  it('the typographic apostrophe and the plain one are the same letter', () => {
    expect(sameChar('’', "'")).toBe(true);
    expect(sameChar("'", '’')).toBe(true);
    // The word is shown as the dictionary spells it, whichever was typed.
    expect(press(havingTyped('don'), "don't", '’').state.typed).toBe("don'");
    expect(press(havingTyped('don'), 'don’t', "'").state.typed).toBe('don’');
  });
});

describe('a word typed through', () => {
  it('the last letter completes the word', () => {
    const before = havingTyped('cance');

    expect(press(before, 'cancel', 'l')).toEqual({
      state: { typed: 'cancel', done: true },
      outcome: 'complete',
    });
  });

  it('a whole word, letter by letter', () => {
    const { outcomes, state } = typeOut('cancel', ['C', 'a', 'n', 'c', 'e', 'L']);

    expect(outcomes).toEqual(['correct', 'correct', 'correct', 'correct', 'correct', 'complete']);
    expect(state).toEqual({ typed: 'cancel', done: true });
  });

  it('nothing more is taken once the word is done', () => {
    const done = { typed: 'cancel', done: true };

    expect(press(done, 'cancel', 'c')).toEqual({ state: done, outcome: 'ignored' });
    expect(press(done, 'cancel', 'x')).toEqual({ state: done, outcome: 'ignored' });
    expect(backspace(done)).toEqual(done);
  });
});

describe('a key that is not the next letter', () => {
  it('a shortcut is ignored', () => {
    const state = havingTyped('ca');

    for (const modifier of ['ctrl', 'meta', 'alt'] as const) {
      const modifiers = { ctrl: false, meta: false, alt: false, [modifier]: true };
      // Even the right letter is not taken when it comes with a shortcut.
      expect(step(state, 'cancel', 'n', modifiers)).toEqual({ state, outcome: 'ignored' });
      expect(step(state, 'cancel', 'p', modifiers)).toEqual({ state, outcome: 'ignored' });
    }
  });

  it('a key that is not a character is ignored', () => {
    const state = havingTyped('ca');

    for (const key of [
      'Enter',
      'ArrowLeft',
      'ArrowUp',
      'Tab',
      'Backspace',
      'Delete',
      'Escape',
      'Dead',
      'Unidentified',
      'Process',
    ]) {
      expect(step(state, 'cancel', key, { ctrl: false, meta: false, alt: false })).toEqual({
        state,
        outcome: 'ignored',
      });
    }
  });
});

describe('backspace', () => {
  it('takes the last letter off', () => {
    expect(backspace(havingTyped('can'))).toEqual({ typed: 'ca', done: false });
    expect(backspace(havingTyped('c'))).toEqual({ typed: '', done: false });
    // Nothing is below the beginning.
    expect(backspace(startState())).toEqual({ typed: '', done: false });
  });

  it('what is typed can be taken off and typed again', () => {
    const taken = backspace(havingTyped('cans'));

    expect(press(taken, 'cancel', 'c')).toEqual({
      state: { typed: 'canc', done: false },
      outcome: 'correct',
    });
  });
});

describe('sameChar', () => {
  it('is the same letter in either case, and no other letter', () => {
    expect(sameChar('a', 'A')).toBe(true);
    expect(sameChar('A', 'a')).toBe(true);
    expect(sameChar('a', 'b')).toBe(false);
    expect(sameChar('a', 'á')).toBe(false);
    expect(sameChar('n', 'ñ')).toBe(false);
  });

  it('is a mark only when it is the same mark', () => {
    expect(sameChar('.', '.')).toBe(true);
    expect(sameChar('-', '-')).toBe(true);
    expect(sameChar(' ', ' ')).toBe(true);
    expect(sameChar('.', ',')).toBe(false);
    expect(sameChar('-', ' ')).toBe(false);
  });
});

describe('startState', () => {
  it('is a word with nothing typed', () => {
    expect(startState()).toEqual({ typed: '', done: false });
  });

  it('gives a state of its own every time', () => {
    const first = startState();
    const second = startState();

    expect(first).not.toBe(second);
  });
});

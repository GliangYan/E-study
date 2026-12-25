import { describe, expect, it } from 'vitest';

import { BRIGHT, vocabStudy, vocabTask, vocabWord } from './fixtures.test-data';

import { keysOf, type Try, type Walk } from './setKeys';

const got: Try = { passed: true, mistakes: 0, gaveUp: false, ms: 1000 };
const missed: Try = { passed: false, mistakes: 3, gaveUp: false, ms: 2000 };

/** The three words of the task, nothing typed yet, the first on screen. */
const STARTING: Walk = { current: 11, order: [12, 13], goneBy: 0, second: [] };

describe('the set as a row of keys', () => {
  it('has a key for every word in the order the page takes them up: the one on screen outlined, the rest hollow', () => {
    expect(keysOf(vocabStudy(), STARTING, {})).toEqual(['now', 'todo', 'todo']);
  });

  it('fills the key of a word that was got right, and reddens the key of one that was not', () => {
    const on: Walk = { current: 13, order: [12], goneBy: 2, second: [12] };

    expect(keysOf(vocabStudy(), on, { 11: [got], 12: [missed] })).toEqual([
      'done',
      'missed',
      'now',
    ]);
  });

  it('keeps one red key for a word that was missed, though it is on its way again at the end', () => {
    const on: Walk = { current: 12, order: [13, 11], goneBy: 1, second: [11] };

    expect(keysOf(vocabStudy(), on, { 11: [missed] })).toEqual(['missed', 'now', 'todo']);
  });

  it('goes by what the server kept of the words typed before the page was opened', () => {
    const first = vocabStudy({
      task: vocabTask({ done: 1, remaining: 2 }),
      // "record" was typed clean in an earlier sitting and is through with it; "cancel" was tried there and not got right.
      queue: [vocabWord({ kind: 'relearn' }), BRIGHT],
      tried: [
        { word_id: 12, clean: true },
        { word_id: 11, clean: false },
      ],
    });
    const on: Walk = { current: 13, order: [11], goneBy: 0, second: [11] };

    expect(keysOf(first, on, {})).toEqual(['done', 'now', 'missed']);
  });

  it('has as many keys as the task has words', () => {
    const first = vocabStudy({ task: vocabTask({ new_total: 2, review_total: 1 }) });

    expect(keysOf(first, STARTING, {})).toHaveLength(3);
  });
});

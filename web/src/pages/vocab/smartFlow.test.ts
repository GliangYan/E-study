import { it, expect } from 'vitest';
import { vocabStudy, vocabWord } from './fixtures.test-data';
import { advance, begin, nextMinutes, resume } from './smartFlow';

const success = { mistakes: 0, ms: 100, passed: true, gaveUp: false };
it('follows each seven-word group with a spelling pass, including the short last group', () => {
  const queue = Array.from({ length: 9 }, (_, i) => vocabWord({ word_id: i + 1 }));
  const state = begin([...queue, vocabWord({ word_id: 20, kind: 'review' })]);
  expect(state.rounds.map((r) => r.items[0]?.mode)).toEqual([
    '跟写',
    '听写',
    '默写',
    '自测',
    '听写',
    '默写',
  ]);
  expect(state.rounds[0]?.items.map((p) => p.id)).toEqual([
    1, 2, 3, 4, 5, 6, 7, 1, 2, 3, 4, 5, 6, 7, 8, 9, 8, 9,
  ]);
  expect(state.rounds[0]?.items[7]?.mode).toBe('拼写');
  for (const round of state.rounds.slice(1, 3))
    expect(new Set(round.items.map((p) => p.id))).toEqual(new Set(queue.map((w) => w.word_id)));
});
it('clears mistakes before listening, retains the attempt across reloads and skips known words', () => {
  const study = vocabStudy({ queue: [vocabWord()] });
  let state = advance(begin(study.queue), { ...success, mistakes: 1 }, 'first');
  state = advance(state, success, 'second');
  expect(state.rounds[0]?.retry).toBe(true);
  localStorage.setItem('saved', JSON.stringify(state));
  state = resume(study, 'saved');
  state = advance(advance(state, success, 'a'), success, 'b');
  expect(state.rounds[0]?.items[0]?.mode).toBe('听写');
  expect(state.attempts[11]).toBe('first');
  expect(state.errors[11]).toBe(1);
  expect(advance(state, success, 'skip', true).rounds).toEqual([]);
});
it('uses FSRS-6 for new and review cards with the Type Words rating boundaries', () => {
  const first = vocabStudy({ memory: [] });
  const now = new Date('2026-12-12T10:00:00Z');
  expect([0, 1, 3, 4, 6, 7].map((errors) => nextMinutes(first, 11, errors, now))).toEqual([
    11520, 10, 10, 6, 6, 1,
  ]);
  const again = vocabStudy({
    memory: [{ word_id: 11, at_ms: now.getTime() - 8 * 86400000, mistakes: 0 }],
  });
  expect(nextMinutes(again, 11, 0, now)).toBeGreaterThan(11520);
});

import { expect, it } from 'vitest';
import { position, recommendation, validSettings, defaults } from './types';
it('uses UTF-16 editor columns and rejects misaligned diagnostics', () => {
  const d = { original: 'go', message: '时态', code: 'TENSE_MISMATCH', start: 5, end: 7 };
  expect(position('x\n😀 go', d)).toEqual({ line: 2, column: 4 });
  expect(position('x\n😀 do', d)).toBeUndefined();
});
it('only recommends a single difficulty step with enough attempts', () => {
  expect(recommendation({ count: 4, independent: 0 }, 'normal')).toBeUndefined();
  expect(recommendation({ count: 5, independent: 5 }, 'easy')).toBe('normal');
  expect(recommendation({ count: 5, independent: 1 }, 'hard')).toBe('normal');
  expect(recommendation({ count: 5, independent: 5 }, 'hard')).toBeUndefined();
});
it('keeps vocabulary and difficulty independent and refuses broken saved settings', () => {
  expect(validSettings({ ...defaults, level: 'cet6', difficulty: 'easy' })).toBe(true);
  expect(validSettings({ ...defaults, level: 'B2' })).toBe(false);
  expect(validSettings(null)).toBe(false);
});

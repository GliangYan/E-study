import { describe, expect, it } from 'vitest';

import { durationOf } from './duration';

describe('a length of time', () => {
  it('is in seconds while it is under a minute', () => {
    expect(durationOf(0)).toBe('0 秒');
    expect(durationOf(999)).toBe('0 秒');
    expect(durationOf(45_300)).toBe('45 秒');
  });

  it('is in minutes past a minute, with the seconds beside them when there are any', () => {
    expect(durationOf(60_000)).toBe('1 分');
    expect(durationOf(75_000)).toBe('1 分 15 秒');
    expect(durationOf(1_199_999)).toBe('19 分 59 秒');
  });

  it('is in hours past an hour, with the minutes beside them when there are any', () => {
    expect(durationOf(3_600_000)).toBe('1 小时');
    expect(durationOf(11_520_000)).toBe('3 小时 12 分');
  });

  it('is nothing at all, and not less, when told of a time before the start', () => {
    expect(durationOf(-5000)).toBe('0 秒');
  });
});

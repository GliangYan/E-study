import dayjs from 'dayjs';
import { describe, expect, it } from 'vitest';

import { momentInAddress, textInAddress } from './logTime';

describe('a moment in the address of a page of logs', () => {
  it('is written as RFC 3339 has it, with the offset of the clock it was read from, so that it means one instant', () => {
    const text = textInAddress(dayjs('2026-12-11T09:30:00'));

    expect(text).toMatch(/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})$/);
    expect(text.startsWith('2026-12-11T09:30:00')).toBe(true);
  });

  it('is read back as the same moment, whatever wrote it', () => {
    const written = dayjs('2026-12-01T00:00:00');
    const read = momentInAddress(textInAddress(written));

    expect(read?.format('YYYY-MM-DD HH:mm:ss')).toBe('2026-12-01 00:00:00');
    // A moment written with another clock's offset is the instant it names.
    expect(momentInAddress('2026-12-11T17:30:00+08:00')?.valueOf()).toBe(
      dayjs('2026-12-11T09:30:00Z').valueOf(),
    );
  });

  it('is nothing when the address says nothing, or nothing that is a moment', () => {
    expect(momentInAddress(null)).toBeNull();
    expect(momentInAddress('')).toBeNull();
    expect(momentInAddress('yesterday')).toBeNull();
  });
});

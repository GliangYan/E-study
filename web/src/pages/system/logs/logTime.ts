import dayjs, { type Dayjs } from 'dayjs';

/**
 * A moment as it stands in the address of a page of logs, and so in the
 * request: RFC 3339 with the offset of the clock it was read from —
 * `2026-12-11T09:30:00+08:00`.
 *
 * With the offset it names one instant wherever the address is opened. A
 * bare date would be another day's somewhere else.
 */
export function textInAddress(moment: Dayjs): string {
  return moment.format();
}

/** The moment the address names; nothing when it names nothing that is a moment. */
export function momentInAddress(text: string | null): Dayjs | null {
  if (!text) return null;
  const moment = dayjs(text);
  return moment.isValid() ? moment : null;
}

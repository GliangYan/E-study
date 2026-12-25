/**
 * A month as a calendar lays it out: its days in weeks that begin on Monday,
 * and how long a day was studied, in shades. Pure arithmetic, that the
 * calendar draws from.
 */

/** A month of a year. `month` is 1 to 12, as a calendar writes it. */
export interface YearMonth {
  year: number;
  month: number;
}

const two = (number: number): string => String(number).padStart(2, '0');

/** A day of the month as the backend writes dates: `YYYY-MM-DD`. */
export const dayOf = (month: YearMonth, day: number): string =>
  `${month.year}-${two(month.month)}-${two(day)}`;

export const firstOf = (month: YearMonth): string => dayOf(month, 1);

/** How many days the month has, February of a leap year included. */
export function daysIn({ year, month }: YearMonth): number {
  // The day before the first of the next month is the last of this one.
  return new Date(year, month, 0).getDate();
}

export const lastOf = (month: YearMonth): string => dayOf(month, daysIn(month));

export const monthBefore = ({ year, month }: YearMonth): YearMonth =>
  month === 1 ? { year: year - 1, month: 12 } : { year, month: month - 1 };

export const monthAfter = ({ year, month }: YearMonth): YearMonth =>
  month === 12 ? { year: year + 1, month: 1 } : { year, month: month + 1 };

/**
 * The days of the month in weeks: each row a week, from Monday to Sunday. A
 * day is its number in the month; where a day of another month would fall,
 * there is `null`. No more rows than the last week needs.
 */
export function gridOf(month: YearMonth): (number | null)[][] {
  // Monday is the first column. The date counts the days of the week from
  // Sunday, which is 0 there and the last column here.
  const leading = (new Date(month.year, month.month - 1, 1).getDay() + 6) % 7;
  const cells: (number | null)[] = [
    ...Array.from({ length: leading }, () => null),
    ...Array.from({ length: daysIn(month) }, (_, at) => at + 1),
  ];
  while (cells.length % 7 !== 0) cells.push(null);

  const weeks: (number | null)[][] = [];
  for (let at = 0; at < cells.length; at += 7) weeks.push(cells.slice(at, at + 7));
  return weeks;
}

/** How dark a day is shaded: nothing, a little, some, long, longest. */
export type Shade = 0 | 1 | 2 | 3 | 4;

const MINUTE_MS = 60_000;

/** The shade of a day, by how long was studied in it: under ten minutes, under thirty, under an hour, more. */
export function levelOf(ms: number): Shade {
  if (ms <= 0) return 0;
  const minutes = ms / MINUTE_MS;
  if (minutes < 10) return 1;
  if (minutes < 30) return 2;
  if (minutes < 60) return 3;
  return 4;
}

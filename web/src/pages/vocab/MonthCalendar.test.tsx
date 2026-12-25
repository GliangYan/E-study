import { screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { renderWithProviders } from '@/test/render';

import {
  type YearMonth,
  dayOf,
  firstOf,
  gridOf,
  lastOf,
  levelOf,
  monthAfter,
  monthBefore,
} from './calendarDays';
import { MonthCalendar } from './MonthCalendar';

/** December 2026, whose first day is a Tuesday. */
const DECEMBER: YearMonth = { year: 2026, month: 12 };

/** The calendar of December 2026, today being the 12th, with `studied` studied and `chosen` chosen. */
function mount(studied: Record<string, number> = {}, chosen: string | null = null) {
  const onChoose = vi.fn<(day: string) => void>();
  const onMonth = vi.fn<(month: YearMonth) => void>();
  renderWithProviders(
    <MonthCalendar
      month={DECEMBER}
      today="2026-12-12"
      studied={studied}
      chosen={chosen}
      onChoose={onChoose}
      onMonth={onMonth}
    />,
  );
  return { onChoose, onMonth };
}

/** In which column of its row a day sits, the week beginning on Monday. */
function columnOf(day: HTMLElement): number {
  const row = day.closest('tr');
  const cell = day.closest('td');
  if (row === null || cell === null) throw new Error('the day is in no cell of any row');
  return Array.from(row.children).indexOf(cell);
}

describe('how long a day was studied', () => {
  it.each([
    [0, 0],
    [9 * 60_000, 1],
    [10 * 60_000, 2],
    [29 * 60_000, 2],
    [30 * 60_000, 3],
    [59 * 60_000, 3],
    [60 * 60_000, 4],
    [4 * 3_600_000, 4],
  ])('%i milliseconds is shade %i', (ms, level) => {
    expect(levelOf(ms)).toBe(level);
  });
});

describe('a month as the calendar lays it out', () => {
  it('begins on the weekday of its first day, the week beginning on Monday', () => {
    const weeks = gridOf(DECEMBER);

    expect(weeks[0]).toEqual([null, 1, 2, 3, 4, 5, 6]);
    expect(weeks.at(-1)).toEqual([28, 29, 30, 31, null, null, null]);
  });

  it('has as many weeks as the month takes, and not one more', () => {
    // Tuesday: five weeks. A February beginning on a Monday: four. A month beginning on a Saturday: six.
    expect(gridOf(DECEMBER)).toHaveLength(5);
    expect(gridOf({ year: 2027, month: 2 })).toHaveLength(4);
    const august = gridOf({ year: 2026, month: 8 });
    expect(august).toHaveLength(6);
    expect(august.flat().filter((day) => day !== null)).toHaveLength(31);
  });

  it('names the first and the last day of a month, and any day between', () => {
    expect(firstOf(DECEMBER)).toBe('2026-12-01');
    expect(lastOf(DECEMBER)).toBe('2026-12-31');
    expect(lastOf({ year: 2028, month: 2 })).toBe('2028-02-29');
    expect(dayOf(DECEMBER, 5)).toBe('2026-12-05');
  });

  it('goes from one month to the next, over the end of the year', () => {
    expect(monthBefore({ year: 2027, month: 1 })).toEqual({ year: 2026, month: 12 });
    expect(monthAfter({ year: 2026, month: 12 })).toEqual({ year: 2027, month: 1 });
    // And from any other month to the one beside it, in the same year.
    expect(monthBefore(DECEMBER)).toEqual({ year: 2026, month: 11 });
    expect(monthAfter(DECEMBER)).toEqual({ year: 2027, month: 1 });
    expect(monthAfter({ year: 2026, month: 11 })).toEqual({ year: 2026, month: 12 });
    expect(monthBefore({ year: 2027, month: 2 })).toEqual({ year: 2027, month: 1 });
  });
});

describe('the calendar on screen', () => {
  it('is headed by its month, and its weeks begin on Monday', () => {
    mount();

    expect(screen.getByRole('heading', { level: 3, name: '2026 年 12 月' })).toBeInTheDocument();
    const table = screen.getByRole('table', { name: '2026 年 12 月' });
    expect(
      within(table)
        .getAllByRole('columnheader')
        .map((day) => day.textContent),
    ).toEqual(['一', '二', '三', '四', '五', '六', '日']);
    expect(within(table).getAllByRole('row')).toHaveLength(6);
  });

  it('puts the first of the month on its weekday, in the column of that day', () => {
    mount();

    // The 1st of December 2026 is a Tuesday; the 12th is a Saturday.
    expect(columnOf(screen.getByRole('button', { name: '12 月 1 日' }))).toBe(1);
    expect(columnOf(screen.getByRole('button', { name: '12 月 12 日' }))).toBe(5);
  });

  it('has a day for every day of the month, and not one more', () => {
    mount();

    expect(screen.getAllByRole('button', { name: /^12 月 \d+ 日/ })).toHaveLength(31);
  });

  it('shades a day by how long was studied, and says how long', () => {
    mount({
      '2026-12-03': 5 * 60_000,
      '2026-12-08': 45 * 60_000,
      '2026-12-10': 2 * 3_600_000,
    });

    expect(screen.getByRole('button', { name: '12 月 3 日，5 分' })).toHaveAttribute(
      'data-level',
      '1',
    );
    expect(screen.getByRole('button', { name: '12 月 8 日，45 分' })).toHaveAttribute(
      'data-level',
      '3',
    );
    expect(screen.getByRole('button', { name: '12 月 10 日，2 小时' })).toHaveAttribute(
      'data-level',
      '4',
    );
    // A day with no study is named by its date alone, and is not shaded.
    expect(screen.getByRole('button', { name: '12 月 4 日' })).toHaveAttribute('data-level', '0');
  });

  it('frames today, and no other day', () => {
    mount();

    const framed = screen
      .getAllByRole('button', { name: /^12 月/ })
      .filter((day) => day.getAttribute('aria-current') === 'date');
    expect(framed.map((day) => day.getAttribute('aria-label'))).toEqual(['12 月 12 日']);
  });

  it('says which day is chosen', () => {
    mount({}, '2026-12-08');

    expect(screen.getByRole('button', { name: '12 月 8 日' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    expect(screen.getByRole('button', { name: '12 月 7 日' })).toHaveAttribute(
      'aria-pressed',
      'false',
    );
  });

  it('tells of the day that was chosen', async () => {
    const { onChoose } = mount();

    await userEvent.click(screen.getByRole('button', { name: '12 月 20 日' }));

    expect(onChoose).toHaveBeenCalledWith('2026-12-20');
  });

  it('asks for the month before, and for the month after', async () => {
    const { onMonth } = mount();

    await userEvent.click(screen.getByRole('button', { name: '上一个月' }));
    await userEvent.click(screen.getByRole('button', { name: '下一个月' }));

    expect(onMonth.mock.calls).toEqual([[{ year: 2026, month: 11 }], [{ year: 2027, month: 1 }]]);
  });
});

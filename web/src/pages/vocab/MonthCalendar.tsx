import { LeftOutlined, RightOutlined } from '@ant-design/icons';
import { useId } from 'react';

import { durationOf } from '@/shared/duration';

import { type YearMonth, dayOf, gridOf, levelOf, monthAfter, monthBefore } from './calendarDays';

/** The days of the week as the calendar heads its columns, Monday first. */
const WEEKDAYS = ['一', '二', '三', '四', '五', '六', '日'];

interface MonthCalendarProps {
  /** The month on screen. */
  month: YearMonth;
  /** Today, as `YYYY-MM-DD`: it is framed. */
  today: string;
  /**
   * How long was studied on each day that had study, in milliseconds, by
   * its date. A day left out had none.
   */
  studied: Readonly<Record<string, number>>;
  /** The day chosen, if any. */
  chosen: string | null;
  onChoose: (day: string) => void;
  /** Asks for the month before this one, or the one after. */
  onMonth: (month: YearMonth) => void;
}

/**
 * One month as a calendar, drawn by hand: a table whose every row is a week
 * and every column a weekday. A day that had study is shaded by how long,
 * today is framed, and a day is chosen by pressing it. Its date, and how
 * long was studied in it, are what it is called for whoever does not see it.
 */
export function MonthCalendar({
  month,
  today,
  studied,
  chosen,
  onChoose,
  onMonth,
}: MonthCalendarProps) {
  const title = `${month.year} 年 ${month.month} 月`;
  const titleId = useId();

  return (
    <div className="month-calendar">
      <div className="month-calendar-bar">
        <button
          type="button"
          className="month-calendar-turn"
          aria-label="上一个月"
          onClick={() => onMonth(monthBefore(month))}
        >
          <LeftOutlined aria-hidden="true" />
        </button>
        <h3 id={titleId} className="month-calendar-title">
          {title}
        </h3>
        <button
          type="button"
          className="month-calendar-turn"
          aria-label="下一个月"
          onClick={() => onMonth(monthAfter(month))}
        >
          <RightOutlined aria-hidden="true" />
        </button>
      </div>
      <table className="month-calendar-table" aria-labelledby={titleId}>
        <thead>
          <tr>
            {WEEKDAYS.map((weekday) => (
              <th key={weekday} scope="col">
                {weekday}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {gridOf(month).map((week) => {
            // A week is known to React by the date of its first day: no two weeks of a month begin the same day.
            const first = week.find((day) => day !== null) ?? 1;
            return (
              <tr key={dayOf(month, first)}>
                {week.map((day, on) =>
                  day === null ? (
                    <td
                      key={`none-${WEEKDAYS[on]}`}
                      className="month-calendar-none"
                      aria-hidden="true"
                    />
                  ) : (
                    <Day
                      key={dayOf(month, day)}
                      month={month}
                      day={day}
                      today={today}
                      studied={studied[dayOf(month, day)] ?? 0}
                      chosen={chosen === dayOf(month, day)}
                      onChoose={onChoose}
                    />
                  ),
                )}
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

interface DayProps {
  month: YearMonth;
  day: number;
  today: string;
  /** How long was studied in it, in milliseconds; nothing, when nothing was. */
  studied: number;
  chosen: boolean;
  onChoose: (day: string) => void;
}

function Day({ month, day, today, studied, chosen, onChoose }: DayProps) {
  const date = dayOf(month, day);
  const named = `${month.month} 月 ${day} 日`;

  return (
    <td>
      <button
        type="button"
        className="month-calendar-day"
        data-level={levelOf(studied)}
        aria-pressed={chosen}
        aria-current={date === today ? 'date' : undefined}
        aria-label={studied > 0 ? `${named}，${durationOf(studied)}` : named}
        onClick={() => onChoose(date)}
      >
        {day}
      </button>
    </td>
  );
}

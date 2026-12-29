import type { ReactNode } from 'react';

import { useQuery } from '@tanstack/react-query';
import { App, Typography } from 'antd';
import { useId, useState } from 'react';
import { Link } from 'react-router';

import { usePermission } from '@/auth/usePermission';
import { getErrorMessage } from '@/shared/api/envelope';
import { fetchVocabDay, fetchVocabDays, fetchVocabStats } from '@/shared/api/vocab';
import { VOCAB_STATS_KEY, vocabDayKey, vocabDaysKey } from '@/shared/api/keys';
import { now } from '@/shared/clock';
import { durationOf } from '@/shared/duration';
import { LoadFailure } from '@/shared/ui/LoadFailure';

import { type YearMonth, firstOf, lastOf } from './calendarDays';
import { MonthCalendar } from './MonthCalendar';
import { useStudyDictionary } from './useStudyDictionary';
import { ListeningStats } from '../listening/Records';
import './stats.css';

/** A day in words: `12 月 8 日`. */
const saidDay = (date: string): string =>
  `${Number(date.slice(5, 7))} 月 ${Number(date.slice(8, 10))} 日`;

/**
 * The study counted up: four numbers over everything, the dialogues beside
 * them, a month of days that each is shaded by how long was studied in it,
 * and how far each dictionary has got. A day pressed on the calendar is
 * listed under it, a row for each dictionary that was studied that day.
 *
 * Today is the browser's day; the backend counts by its own. A page open
 * across midnight of one of them says what it read when it was opened.
 */
export default function StudyStats({ currentId }: { currentId: string | undefined }) {
  const permission = usePermission();
  const { message } = App.useApp();
  const study = useStudyDictionary((error) => {
    message.error(getErrorMessage(error));
  });
  const canStudy = permission.has('vocab:study:view');
  const canSwitch = permission.has('vocab:dictionary:view');
  // Read once, as the page opens: which day is framed, and which month is shown first.
  const [today] = useState(() => {
    const day = now();
    return {
      date: day.format('YYYY-MM-DD'),
      month: { year: day.year(), month: day.month() + 1 } satisfies YearMonth,
    };
  });
  const [month, setMonth] = useState<YearMonth>(today.month);
  const [chosen, setChosen] = useState<string | null>(null);
  const calendarId = useId();
  const progressId = useId();

  // Returning from even a short practice session can change today's numbers.
  const stats = useQuery({
    refetchOnMount: 'always',
    queryKey: VOCAB_STATS_KEY,
    queryFn: ({ signal }) => fetchVocabStats(signal),
  });
  const from = firstOf(month);
  const to = lastOf(month);
  const days = useQuery({
    refetchOnMount: 'always',
    queryKey: vocabDaysKey(from, to),
    queryFn: ({ signal }) => fetchVocabDays(from, to, signal),
  });

  if (stats.isPending) {
    return (
      <div className="stats">
        <Typography.Text type="secondary">正在加载…</Typography.Text>
      </div>
    );
  }
  if (stats.isError) {
    return (
      <div className="stats">
        <LoadFailure of={stats} />
      </div>
    );
  }

  const { today: ofToday, total, total_days, words_learned, dialogue, dictionaries } = stats.data;
  const studied: Record<string, number> = Object.fromEntries(
    (days.data ?? []).map((day) => [day.date, day.study_ms]),
  );

  return (
    <div className="stats">
      <section className="stats-totals" aria-label="合计">
        <Figure name="今日时长">{durationOf(ofToday.study_ms)}</Figure>
        <Figure name="累计天数">{total_days} 天</Figure>
        <Figure name="累计时长">{durationOf(total.study_ms)}</Figure>
        <Figure name="学过的词">{words_learned} 个</Figure>
      </section>
      <p className="stats-dialogue">
        对话：今天完成 {dialogue.completed_today} 局，累计 {dialogue.completed_total} 局。
      </p>
      {permission.has('practice:listening:view') && <ListeningStats />}
      <div className="stats-columns">
        <section className="stats-panel stats-calendar" aria-labelledby={calendarId}>
          <Typography.Title level={2} id={calendarId}>
            月历
          </Typography.Title>
          <LoadFailure of={days} />
          <MonthCalendar
            month={month}
            today={today.date}
            studied={studied}
            chosen={chosen}
            onChoose={(date) => setChosen(date === chosen ? null : date)}
            onMonth={(next) => {
              // A day of the month that is left is no longer on screen to be chosen.
              setMonth(next);
              setChosen(null);
            }}
          />
          <div className="month-calendar-legend">
            <span>金框表示今天</span>
            <span className="month-calendar-scale">
              用时短
              {[1, 2, 3, 4].map((level) => (
                <i key={level} data-level={level} aria-hidden="true" />
              ))}
              长
            </span>
          </div>
          {chosen === null ? (
            <p className="stats-instructions">点一天，看那天的记录。</p>
          ) : (
            <DayRows date={chosen} />
          )}
        </section>
        <section className="stats-panel" aria-labelledby={progressId}>
          <div className="stats-books-heading">
            <Typography.Title level={2} id={progressId}>
              词典进度
            </Typography.Title>
            {canSwitch && (
              <Link className="stats-add" to="/vocab/dictionaries">
                <span aria-hidden="true">＋</span>添加词典
              </Link>
            )}
          </div>
          {dictionaries.length === 0 ? (
            <p className="stats-hint">还没有加入词典。</p>
          ) : (
            <ul className="stats-books" aria-labelledby={progressId}>
              {dictionaries.map(
                ({ dictionary_id, dictionary_name, learned, word_count, due_today }) => (
                  <li key={dictionary_id}>
                    <div className="stats-book-head">
                      <strong>{dictionary_name}</strong>
                      {canStudy && (canSwitch || dictionary_id === currentId) && (
                        <button
                          type="button"
                          className="stats-study"
                          disabled={study.isPending}
                          aria-label={`去学习《${dictionary_name}》`}
                          onClick={() =>
                            study.mutate({
                              id: dictionary_id,
                              current: dictionary_id === currentId,
                            })
                          }
                        >
                          {study.isPending && study.variables.id === dictionary_id
                            ? '正在进入…'
                            : '去学习'}
                          <span aria-hidden="true"> ↗</span>
                        </button>
                      )}
                    </div>
                    <progress
                      aria-label={`${dictionary_name}学习进度`}
                      aria-valuenow={learned}
                      aria-valuemax={word_count}
                      aria-valuetext={`学过 ${learned} 个，共 ${word_count} 个词`}
                      value={learned}
                      max={word_count || 1}
                    />
                    <div className="stats-book-counts">
                      <span>
                        学过{' '}
                        <b>
                          {learned} / {word_count}
                        </b>
                      </span>
                      <span>
                        今天到期 <b>{due_today}</b>
                      </span>
                    </div>
                  </li>
                ),
              )}
            </ul>
          )}
        </section>
      </div>
    </div>
  );
}

/** One of the numbers at the top: what it counts, and how much. */
function Figure({ name, children }: { name: string; children: ReactNode }) {
  return (
    <div className="stat">
      <span className="stat-name">{name}</span>
      <span className="stat-value">{children}</span>
    </div>
  );
}

/** What each dictionary added up to on one day, asked for when the day is chosen. */
function DayRows({ date }: { date: string }) {
  const rows = useQuery({
    queryKey: vocabDayKey(date),
    refetchOnMount: 'always',
    queryFn: ({ signal }) => fetchVocabDay(date, signal),
  });
  const done = rows.data ?? [];

  return (
    <section className="stats-day" aria-label={`${saidDay(date)}的记录`}>
      <Typography.Title level={3}>{saidDay(date)}</Typography.Title>
      <LoadFailure of={rows} />
      {rows.isError ? null : rows.isPending ? (
        <output>正在加载…</output>
      ) : done.length === 0 ? (
        <p className="stats-hint">这一天没有学习记录。</p>
      ) : (
        <table className="day-rows">
          <thead>
            <tr>
              {['词典', '用时', '学会', '新学', '复习', '错误'].map((text) => (
                <th key={text} scope="col">
                  {text}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {done.map((row) => (
              <tr key={row.dictionary_id}>
                <td>{row.dictionary_name}</td>
                <td>{durationOf(row.study_ms)}</td>
                <td>{row.words_done}</td>
                <td>{row.new_count}</td>
                <td>{row.review_count}</td>
                <td>{row.wrong_count}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </section>
  );
}

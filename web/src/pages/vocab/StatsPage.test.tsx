import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import * as api from '@/shared/api/vocab';
import { ApiError } from '@/shared/api/envelope';
import { vocabDay, vocabDayRow, vocabStats } from './fixtures.test-data';
import { profile, vocabMenus } from '@/test/fixtures';
import { renderApp } from '@/test/render';

// The 12th of December 2026, a Saturday: the tests say what day it is.
vi.mock('@/shared/clock', async () => {
  const { default: dayjs } = await import('dayjs');
  return { now: () => dayjs('2026-12-12T10:00:00') };
});

vi.mock('@/shared/api/vocab', async (original) => ({
  ...(await original<typeof api>()),
  fetchVocabStats: vi.fn<typeof api.fetchVocabStats>(),
  fetchVocabDays: vi.fn<typeof api.fetchVocabDays>(),
  fetchVocabDay: vi.fn<typeof api.fetchVocabDay>(),
}));

const VIEW = 'vocab:stats:view';

/** Opens the page for someone who may see it. The numbers are there when this resolves. */
async function open() {
  const view = renderApp('/vocab/stats', {
    user: profile({ permissions: [VIEW], menus: vocabMenus() }),
  });
  await screen.findByRole('region', { name: '合计' });
  return view;
}

/** A part of the page, once it is there: its element. */
const part = (name: string) => screen.getByRole('region', { name });

/** The queries on one element of the page. */
const queriesOn = (element: HTMLElement) => within(element);

/** What stands under a name among the numbers, as "12 分" stands under "今日时长". */
function numberOf(inPart: ReturnType<typeof queriesOn>, name: string): string | null {
  return inPart.queryByText(name)?.nextElementSibling?.textContent ?? null;
}

/** What one row of a table says, by the name of the column it stands in. */
function saidOfRow(row: HTMLElement, table: HTMLElement): Record<string, string> {
  const heads = within(table)
    .getAllByRole('columnheader')
    .map((head) => head.textContent ?? '');
  const cells = within(row)
    .getAllByRole('cell')
    .map((cell) => cell.textContent ?? '');
  return Object.fromEntries(heads.map((head, at) => [head, cells[at] ?? '']));
}

/** The row of the day's records that is named for a dictionary. */
function rowOf(day: HTMLElement, dictionary: string): Record<string, string> {
  const row = within(day).getByText(dictionary).closest('tr');
  if (row === null) throw new Error(`no row for ${dictionary}`);
  return saidOfRow(row, within(day).getByRole('table'));
}

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(api.fetchVocabStats).mockReset().mockResolvedValue(vocabStats());
  vi.mocked(api.fetchVocabDays)
    .mockReset()
    .mockResolvedValue([
      vocabDay('2026-12-03', { study_ms: 5 * 60_000 }),
      vocabDay('2026-12-08', { study_ms: 45 * 60_000 }),
      vocabDay('2026-12-11', { study_ms: 2 * 3_600_000 }),
    ]);
  vi.mocked(api.fetchVocabDay)
    .mockReset()
    .mockResolvedValue([
      vocabDayRow({
        new_count: 10,
        review_count: 4,
        study_ms: 20 * 60_000,
        words_done: 14,
        wrong_count: 3,
      }),
    ]);
});

describe('the page of statistics', () => {
  it('requires the permission to see it', async () => {
    renderApp('/vocab/stats', { user: profile({ permissions: [] }) });

    expect(await screen.findByText(/没有权限/)).toBeInTheDocument();
    expect(api.fetchVocabStats).not.toHaveBeenCalled();
  });

  it('keeps the legacy statistics address pointed at the report on home', async () => {
    const view = await open();
    expect(view.router.state.location).toMatchObject({ pathname: '/home', hash: '#stats' });
    expect(screen.queryByRole('link', { name: '学习统计' })).not.toBeInTheDocument();
  });

  it('shows the four numbers, and the line of the dialogues', async () => {
    await open();

    const totals = within(part('合计'));
    expect(numberOf(totals, '今日时长')).toBe('12 分');
    expect(numberOf(totals, '累计天数')).toBe('4 天');
    expect(numberOf(totals, '累计时长')).toBe('3 小时 12 分');
    expect(numberOf(totals, '学过的词')).toBe('86 个');
    expect(screen.getByText('对话：今天完成 1 局，累计 6 局。')).toBeInTheDocument();
  });

  it('shows how far each dictionary has got, and what is due today', async () => {
    await open();

    const progress = part('词典进度');
    expect(within(progress).queryByRole('link', { name: '添加词典' })).not.toBeInTheDocument();
    const meter = within(progress).getByRole('progressbar', { name: /大学英语四级/ });
    expect(meter).toHaveAttribute('aria-valuenow', '40');
    expect(meter).toHaveAttribute('aria-valuemax', '3849');
    expect(within(progress).getByText('40 / 3849')).toBeInTheDocument();
    expect(within(progress).getByText('12')).toBeInTheDocument();
  });

  it('says so when no dictionary has been joined yet', async () => {
    vi.mocked(api.fetchVocabStats).mockResolvedValue(vocabStats({ dictionaries: [] }));
    await open();

    expect(within(part('词典进度')).getByText('还没有加入词典。')).toBeInTheDocument();
  });

  it('asks for the days of the month it opens on', async () => {
    await open();

    expect(api.fetchVocabStats).toHaveBeenCalledTimes(1);
    expect(api.fetchVocabDays).toHaveBeenCalledWith(
      '2026-12-01',
      '2026-12-31',
      expect.any(AbortSignal),
    );
  });

  it('shades the days that had study by how long, and frames today', async () => {
    await open();

    const calendar = part('月历');
    expect(within(calendar).getByRole('button', { name: '12 月 3 日，5 分' })).toHaveAttribute(
      'data-level',
      '1',
    );
    expect(within(calendar).getByRole('button', { name: '12 月 11 日，2 小时' })).toHaveAttribute(
      'data-level',
      '4',
    );
    expect(within(calendar).getByRole('button', { name: '12 月 12 日' })).toHaveAttribute(
      'aria-current',
      'date',
    );
  });

  it('the month can be changed', async () => {
    const user = userEvent.setup();
    await open();

    await user.click(screen.getByRole('button', { name: '上一个月' }));
    expect(
      await screen.findByRole('heading', { level: 3, name: '2026 年 11 月' }),
    ).toBeInTheDocument();
    expect(api.fetchVocabDays).toHaveBeenLastCalledWith(
      '2026-11-01',
      '2026-11-30',
      expect.any(AbortSignal),
    );

    await user.click(screen.getByRole('button', { name: '下一个月' }));
    await user.click(screen.getByRole('button', { name: '下一个月' }));
    expect(
      await screen.findByRole('heading', { level: 3, name: '2027 年 1 月' }),
    ).toBeInTheDocument();
    expect(api.fetchVocabDays).toHaveBeenLastCalledWith(
      '2027-01-01',
      '2027-01-31',
      expect.any(AbortSignal),
    );
    // Asked four times over: December as it opened, November, December again on the
    // way forward, and January.
    expect(api.fetchVocabDays).toHaveBeenCalledTimes(4);
  });

  it('says nothing of a day until one is chosen', async () => {
    await open();

    expect(screen.getByText('点一天，看那天的记录。')).toBeInTheDocument();
    expect(api.fetchVocabDay).not.toHaveBeenCalled();
  });

  it('clicking a day lists one row per dictionary', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchVocabDay).mockResolvedValue([
      vocabDayRow({
        new_count: 10,
        review_count: 4,
        study_ms: 20 * 60_000,
        words_done: 14,
        wrong_count: 3,
      }),
      vocabDayRow({
        dictionary_id: 'dic-gk',
        dictionary_name: '高考词汇',
        new_count: 6,
        review_count: 7,
        study_ms: 5 * 60_000,
        words_done: 6,
        wrong_count: 1,
      }),
    ]);
    await open();

    await user.click(screen.getByRole('button', { name: '12 月 8 日，45 分' }));

    const day = await screen.findByRole('region', { name: '12 月 8 日的记录' });
    expect(api.fetchVocabDay).toHaveBeenCalledWith('2026-12-08', expect.any(AbortSignal));
    // Each column of a row is read off that row's own field.
    expect(rowOf(day, '大学英语四级')).toEqual({
      词典: '大学英语四级',
      用时: '20 分',
      学会: '14',
      新学: '10',
      复习: '4',
      错误: '3',
    });
    expect(rowOf(day, '高考词汇')).toEqual({
      词典: '高考词汇',
      用时: '5 分',
      学会: '6',
      新学: '6',
      复习: '7',
      错误: '1',
    });
    // The head of the table, and a row for each dictionary.
    expect(within(day).getAllByRole('row')).toHaveLength(3);
    // The day is marked as the one chosen.
    expect(screen.getByRole('button', { name: '12 月 8 日，45 分' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
  });

  it('one day chosen after another is given its own records', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchVocabDay)
      .mockResolvedValueOnce([vocabDayRow({ study_ms: 20 * 60_000 })])
      .mockResolvedValueOnce([
        vocabDayRow({ dictionary_id: 'dic-gk', dictionary_name: '高考词汇', study_ms: 5 * 60_000 }),
      ]);
    await open();

    await user.click(screen.getByRole('button', { name: '12 月 3 日，5 分' }));
    const third = await screen.findByRole('region', { name: '12 月 3 日的记录' });
    expect(within(third).getByText('20 分')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: '12 月 8 日，45 分' }));

    const eighth = await screen.findByRole('region', { name: '12 月 8 日的记录' });
    expect(within(eighth).getByText('高考词汇')).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: '12 月 3 日的记录' })).not.toBeInTheDocument();
    expect(api.fetchVocabDay).toHaveBeenNthCalledWith(1, '2026-12-03', expect.any(AbortSignal));
    expect(api.fetchVocabDay).toHaveBeenNthCalledWith(2, '2026-12-08', expect.any(AbortSignal));
  });

  it('a day chosen is left behind when the month is turned', async () => {
    const user = userEvent.setup();
    await open();
    await user.click(screen.getByRole('button', { name: '12 月 8 日，45 分' }));
    await screen.findByRole('region', { name: '12 月 8 日的记录' });

    await user.click(screen.getByRole('button', { name: '上一个月' }));
    expect(
      await screen.findByRole('heading', { level: 3, name: '2026 年 11 月' }),
    ).toBeInTheDocument();
    // The day is no longer on screen to be chosen: its records are not either.
    expect(screen.queryByRole('region', { name: '12 月 8 日的记录' })).not.toBeInTheDocument();
    expect(screen.getByText('点一天，看那天的记录。')).toBeInTheDocument();

    // Back in December, the day is as it was before it was pressed.
    await user.click(screen.getByRole('button', { name: '下一个月' }));
    expect(await screen.findByRole('button', { name: '12 月 8 日，45 分' })).toHaveAttribute(
      'aria-pressed',
      'false',
    );
    expect(screen.getByText('点一天，看那天的记录。')).toBeInTheDocument();
  });

  it('a day without study says so', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchVocabDay).mockResolvedValue([]);
    await open();

    await user.click(screen.getByRole('button', { name: '12 月 4 日' }));

    expect(await screen.findByText('这一天没有学习记录。')).toBeInTheDocument();
    expect(api.fetchVocabDay).toHaveBeenCalledWith('2026-12-04', expect.any(AbortSignal));
  });

  it('says when the statistics cannot be loaded, and offers to try again', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchVocabStats)
      .mockRejectedValueOnce(
        new ApiError({
          code: 'INTERNAL_ERROR',
          message: '服务内部出错了，请稍后再试',
          status: 500,
          requestId: 'req-81',
        }),
      )
      .mockResolvedValue(vocabStats());
    // Not through `open`: the numbers never come at first, and `open` waits for them.
    renderApp('/vocab/stats', {
      user: profile({ permissions: [VIEW], menus: vocabMenus() }),
    });

    expect(await screen.findByText('服务内部出错了，请稍后再试')).toBeInTheDocument();
    expect(screen.getByText('请求编号：req-81')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: '重试' }));

    expect(await screen.findByRole('region', { name: '合计' })).toBeInTheDocument();
  });

  it('says when the days of the month cannot be loaded, and offers to try again', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchVocabDays)
      .mockRejectedValueOnce(
        new ApiError({
          code: 'INTERNAL_ERROR',
          message: '服务内部出错了，请稍后再试',
          status: 500,
          requestId: 'req-82',
        }),
      )
      .mockResolvedValue([]);
    await open();

    const calendar = part('月历');
    expect(await within(calendar).findByText('服务内部出错了，请稍后再试')).toBeInTheDocument();
    await user.click(within(calendar).getByRole('button', { name: '重试' }));

    await waitFor(() => expect(within(calendar).queryByRole('alert')).not.toBeInTheDocument());
    expect(api.fetchVocabDays).toHaveBeenCalledTimes(2);
  });

  it('says when a day cannot be loaded, and offers to try again', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchVocabDay)
      .mockRejectedValueOnce(
        new ApiError({
          code: 'INTERNAL_ERROR',
          message: '服务内部出错了，请稍后再试',
          status: 500,
          requestId: 'req-83',
        }),
      )
      .mockResolvedValue([]);
    await open();
    await user.click(screen.getByRole('button', { name: '12 月 8 日，45 分' }));

    const day = await screen.findByRole('region', { name: '12 月 8 日的记录' });
    expect(await within(day).findByText('服务内部出错了，请稍后再试')).toBeInTheDocument();
    // It could not be read: that is not the same as there being nothing to read.
    expect(within(day).queryByText('这一天没有学习记录。')).not.toBeInTheDocument();
    await user.click(within(day).getByRole('button', { name: '重试' }));

    expect(await within(day).findByText('这一天没有学习记录。')).toBeInTheDocument();
  });
});

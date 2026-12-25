import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import * as api from '@/shared/api/vocab';
import { API_CODES, ApiError } from '@/shared/api/envelope';
import { fetchBackendHealth } from '@/shared/api/health';
import {
  CET4,
  CET6,
  ofMine,
  vocabStudy,
  vocabOverview,
  vocabStats,
  vocabTask,
  vocabTotals,
} from '@/pages/vocab/fixtures.test-data';
import { profile, vocabMenus } from '@/test/fixtures';
import { renderApp } from '@/test/render';

vi.mock('@/shared/api/health');
// The 12th of December 2026, a Saturday: the tests say what day it is.
vi.mock('@/shared/clock', async () => {
  const { default: dayjs } = await import('dayjs');
  return { now: () => dayjs('2026-12-12T10:00:00') };
});
vi.mock('@/shared/api/vocab', async (original) => ({
  ...(await original<typeof api>()),
  patchMine: vi.fn<typeof api.patchMine>(),
  fetchStudy: vi.fn<typeof api.fetchStudy>(async () => vocabStudy()),
  fetchVocabStats: vi.fn<typeof api.fetchVocabStats>(async () => vocabStats()),
  fetchVocabDays: vi.fn<typeof api.fetchVocabDays>(async () => []),
  fetchVocabOverview: vi.fn<typeof api.fetchVocabOverview>(),
}));

const fetchBackendHealthMock = vi.mocked(fetchBackendHealth);

/** Every way the home page leads: to study, to the catalogue, to the statistics, to the dialogues. */
const WAYS = [
  'vocab:study:view',
  'vocab:dictionary:view',
  'vocab:stats:view',
  'practice:dialogue:view',
];

/** The queries on one element of the page. */
const queriesOn = (element: HTMLElement) => within(element);
type Block = ReturnType<typeof queriesOn>;

/** The home page with a healthy backend, signed in as someone who holds `permissions`. The heading is there when this resolves. */
async function open(permissions: string[] = WAYS) {
  fetchBackendHealthMock.mockResolvedValue({
    status: 'ok',
    checks: { mysql: 'ok', redis: 'ok' },
  });
  const view = renderApp('/home', {
    user: profile({ permissions, menus: vocabMenus() }),
  });
  await screen.findByRole('heading', { level: 1, name: '今日任务' });
  return view;
}

/** A block of the page, once its numbers have come. */
const block = async (name: string | RegExp): Promise<Block> =>
  queriesOn(await screen.findByRole('region', { name }));

/** The block of the words, whatever dictionary it names. */
const words = () => block(/^单词/);
const dialogues = () => block('对话');

/** What is said under a name among the figures of a block, as "7 / 20" is under "新词". */
function figureOf(inBlock: Block, name: string): string | null {
  const label = inBlock.queryByText(name, { selector: 'dt' });
  return label?.nextElementSibling?.textContent ?? null;
}

// A test that stops halfway must not leave an answer queued up for the next one.
beforeEach(() => {
  vi.clearAllMocks();
  fetchBackendHealthMock.mockReset();
  vi.mocked(api.fetchVocabOverview).mockReset();
  vi.mocked(api.fetchVocabOverview).mockResolvedValue(vocabOverview());
});

describe('the home page', () => {
  it('shares the permission-filtered roots with the text fallback and opens the study directory', async () => {
    const user = userEvent.setup();
    await open();
    const nav = within(screen.getByRole('navigation', { name: '主导航' }));
    expect(screen.queryByRole('complementary')).not.toBeInTheDocument();
    expect(nav.getByRole('link', { name: '情景对话' })).toHaveAttribute('href', '/practice');
    await user.click(nav.getByRole('button', { name: '单词学习' }));
    expect(await screen.findByRole('link', { name: '去学习' })).toHaveAttribute(
      'href',
      '/vocab/study',
    );
    expect(screen.getByRole('link', { name: '单词复习' })).toHaveAttribute('href', '/vocab/review');
    expect(screen.queryByRole('link', { name: '学习统计' })).not.toBeInTheDocument();
    expect(screen.getByRole('link', { name: '词典库' })).toHaveAttribute(
      'href',
      '/vocab/dictionaries',
    );
  });

  it('shows the report without an empty dropdown for stats-only users', async () => {
    await open(['vocab:stats:view']);
    expect(await screen.findByText('12 分')).toBeInTheDocument();
    expect(api.fetchVocabOverview).not.toHaveBeenCalled();
    expect(api.fetchVocabDays).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('navigation', { name: '主导航' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /去学习/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: '去学习' })).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: '单词复习' })).not.toBeInTheDocument();
  });

  it('shows the not-found page for an address that matches no route', async () => {
    renderApp('/no-such-page');

    expect(await screen.findByRole('heading', { name: '页面不存在' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '返回首页' })).toBeInTheDocument();
  });
});

describe('today’s task', () => {
  it('says what day it is', async () => {
    await open();

    expect(screen.getByText('12 月 12 日，星期六')).toBeInTheDocument();
  });

  it('says to pick a dictionary when none is picked, and leads to the catalogue', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchVocabOverview).mockResolvedValue(
      vocabOverview({ current: null, mine: [], new_words_left: 0 }),
    );
    const view = await open();
    const blockOfWords = await words();

    expect(screen.getByRole('region', { name: '单词' })).toBeInTheDocument();
    expect(blockOfWords.getByText('先选一本词典，加入后就能开始学。')).toBeInTheDocument();
    expect(blockOfWords.queryByRole('button', { name: '开始学习' })).not.toBeInTheDocument();

    await user.click(blockOfWords.getByRole('button', { name: '去选词典' }));
    await waitFor(() => expect(view.router.state.location.pathname).toBe('/vocab/dictionaries'));
  });

  it('before starting, it shows the daily goal and what is due, and offers to begin', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchVocabOverview).mockResolvedValue(
      vocabOverview({ per_day: 20, due_review_count: 12, new_words_left: 30 }),
    );
    const view = await open();
    const blockOfWords = await words();

    expect(figureOf(blockOfWords, '新词')).toBe('0 / 20');
    expect(figureOf(blockOfWords, '复习')).toBe('0 / 12');
    expect(blockOfWords.queryByText('今日目标完成')).not.toBeInTheDocument();

    await user.click(blockOfWords.getByRole('button', { name: '开始学习' }));
    await waitFor(() => expect(view.router.state.location.pathname).toBe('/vocab/study'));
  });

  it('before starting, it says the lesser of the daily goal and the words that are left', async () => {
    // A dictionary of nine words cannot hold a set of twenty: the set it opens is of nine.
    vi.mocked(api.fetchVocabOverview).mockResolvedValue(
      vocabOverview({ per_day: 20, due_review_count: 0, new_words_left: 9 }),
    );
    await open();
    const blockOfWords = await words();

    expect(figureOf(blockOfWords, '新词')).toBe('0 / 9');
  });

  it('shows the reviews alone when the dictionary has no new word left', async () => {
    vi.mocked(api.fetchVocabOverview).mockResolvedValue(
      vocabOverview({ new_words_left: 0, due_review_count: 5 }),
    );
    await open();
    const blockOfWords = await words();

    expect(figureOf(blockOfWords, '新词')).toBeNull();
    expect(figureOf(blockOfWords, '复习')).toBe('0 / 5');
    expect(blockOfWords.getByText('这本词典的新词学完了，只剩下复习。')).toBeInTheDocument();
    expect(blockOfWords.getByRole('button', { name: '开始复习' })).toBeInTheDocument();
  });

  it('half way through a set, it shows how far it is and goes on where it was left', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchVocabOverview).mockResolvedValue(
      vocabOverview({
        task: vocabTask({
          new_total: 20,
          new_done: 7,
          review_total: 12,
          review_done: 3,
          done: 10,
          remaining: 22,
          wrong: 5,
        }),
      }),
    );
    const view = await open();
    const blockOfWords = await words();

    // The block is named after the dictionary it speaks of.
    expect(screen.getByRole('region', { name: '单词 · 大学英语四级' })).toBeInTheDocument();
    expect(figureOf(blockOfWords, '新词')).toBe('7 / 20');
    expect(figureOf(blockOfWords, '复习')).toBe('3 / 12');
    expect(figureOf(blockOfWords, '错误')).toBe('5');
    expect(figureOf(blockOfWords, '剩余')).toBe('22 个');
    expect(blockOfWords.getByText('10 / 32')).toBeInTheDocument();
    expect(blockOfWords.queryByRole('button', { name: '开始学习' })).not.toBeInTheDocument();

    await user.click(blockOfWords.getByRole('button', { name: '继续学习' }));
    await waitFor(() => expect(view.router.state.location.pathname).toBe('/vocab/study'));
  });

  it('fills the bar of the set to the nearest percent, and says how far to whoever hears', async () => {
    // One of eight is 12.5 percent: said as 13, not cut to 12.
    vi.mocked(api.fetchVocabOverview).mockResolvedValue(
      vocabOverview({ task: vocabTask({ new_total: 8, new_done: 1, done: 1, remaining: 7 }) }),
    );
    await open();
    const blockOfWords = await words();

    expect(blockOfWords.getByRole('progressbar', { name: '这一组学了多少' })).toHaveAttribute(
      'aria-valuenow',
      '13',
    );
  });

  it('half way through a set, it shows a key for every word of the set, filled for those that are done', async () => {
    vi.mocked(api.fetchVocabOverview).mockResolvedValue(
      vocabOverview({
        task: vocabTask({
          new_total: 8,
          new_done: 2,
          review_total: 4,
          review_done: 1,
          done: 3,
          remaining: 9,
          wrong: 2,
        }),
      }),
    );
    await open();
    const blockOfWords = await words();
    const row = blockOfWords.getByRole('progressbar', { name: '这一组学了多少' });

    expect(row.querySelectorAll('[data-key]')).toHaveLength(12);
    expect(row.querySelectorAll('[data-key="done"]')).toHaveLength(3);
    expect(row.querySelectorAll('[data-key="todo"]')).toHaveLength(9);
  });

  it('before starting, it shows the set that will open as a row of hollow keys', async () => {
    vi.mocked(api.fetchVocabOverview).mockResolvedValue(
      vocabOverview({ per_day: 20, due_review_count: 12, new_words_left: 30 }),
    );
    await open();
    const blockOfWords = await words();
    const row = blockOfWords.getByRole('progressbar', { name: '这一组学了多少' });

    expect(row).toHaveAttribute('aria-valuenow', '0');
    expect(row.querySelectorAll('[data-key]')).toHaveLength(32);
    expect(row.querySelectorAll('[data-key="todo"]')).toHaveLength(32);
  });

  it('a set finished today shows every word done as a filled key', async () => {
    vi.mocked(api.fetchVocabOverview).mockResolvedValue(
      vocabOverview({
        sets_finished_today: 1,
        today_for_current: vocabTotals({ words_done: 29 }),
      }),
    );
    await open();
    const blockOfWords = await words();
    const row = blockOfWords.getByRole('progressbar', { name: '这一组学了多少' });

    expect(row).toHaveAttribute('aria-valuenow', '100');
    expect(row.querySelectorAll('[data-key]')).toHaveLength(29);
    expect(row.querySelectorAll('[data-key="done"]')).toHaveLength(29);
  });

  it('a set finished today says so, says what will come again, and offers another', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchVocabOverview).mockResolvedValue(
      vocabOverview({
        sets_finished_today: 1,
        unpassed_today: 3,
        due_review_count: 4,
        today_for_current: vocabTotals({
          new_count: 17,
          review_count: 12,
          words_done: 29,
          wrong_count: 5,
        }),
      }),
    );
    const view = await open();
    const blockOfWords = await words();

    expect(blockOfWords.getByText('今日目标完成')).toBeInTheDocument();
    expect(blockOfWords.getByText('今天学了 29 个词，错了 5 次。')).toBeInTheDocument();
    expect(blockOfWords.getByText('有 3 个词会在下一组里再出现。')).toBeInTheDocument();
    expect(blockOfWords.queryByRole('button', { name: '继续学习' })).not.toBeInTheDocument();

    await user.click(blockOfWords.getByRole('button', { name: '再学一组' }));
    await waitFor(() => expect(view.router.state.location.pathname).toBe('/vocab/study'));
  });

  it('says nothing of words that will come again when every word was remembered', async () => {
    vi.mocked(api.fetchVocabOverview).mockResolvedValue(
      vocabOverview({ sets_finished_today: 1, unpassed_today: 0 }),
    );
    await open();
    const blockOfWords = await words();

    expect(blockOfWords.getByText('今日目标完成')).toBeInTheDocument();
    expect(blockOfWords.queryByText(/会在下一组里再出现/)).not.toBeInTheDocument();
  });

  it('a dictionary with nothing left to learn says so, and offers to change it', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchVocabOverview).mockResolvedValue(
      vocabOverview({ new_words_left: 0, due_review_count: 0 }),
    );
    const view = await open();
    const blockOfWords = await words();

    expect(
      blockOfWords.getByText('这本词典学完了，可以换一本，过几天再来复习。'),
    ).toBeInTheDocument();
    expect(blockOfWords.queryByRole('button', { name: '开始学习' })).not.toBeInTheDocument();

    await user.click(blockOfWords.getByRole('button', { name: '换词典' }));
    await waitFor(() => expect(view.router.state.location.pathname).toBe('/vocab/dictionaries'));
  });

  it('after the set that finished the dictionary, it says both, and offers no other set', async () => {
    vi.mocked(api.fetchVocabOverview).mockResolvedValue(
      vocabOverview({ sets_finished_today: 1, new_words_left: 0, due_review_count: 0 }),
    );
    await open();
    const blockOfWords = await words();

    expect(blockOfWords.getByText('今日目标完成')).toBeInTheDocument();
    expect(
      blockOfWords.getByText('这本词典学完了，可以换一本，过几天再来复习。'),
    ).toBeInTheDocument();
    expect(blockOfWords.queryByRole('button', { name: '再学一组' })).not.toBeInTheDocument();
    expect(blockOfWords.getByRole('button', { name: '换词典' })).toBeInTheDocument();
  });
});

describe('the other blocks', () => {
  it('the block of dialogues counts today’s sessions and all of them, and leads to the practice', async () => {
    const user = userEvent.setup();
    const view = await open();
    const blockOfDialogues = await dialogues();

    expect(figureOf(blockOfDialogues, '今天完成')).toBe('0 / 1 局');
    expect(figureOf(blockOfDialogues, '累计')).toBe('6 局');

    await user.click(blockOfDialogues.getByRole('button', { name: '去练习' }));
    await waitFor(() => expect(view.router.state.location.pathname).toBe('/practice'));
  });

  it('shows the complete report in the hero immediately, separate from the task below', async () => {
    const user = userEvent.setup();
    const view = await open();
    const hero = within(screen.getByRole('region', { name: '语言，通向世界的阶梯' }));
    const stats = within(await hero.findByRole('region', { name: '学习统计' }));
    await stats.findByRole('region', { name: '合计' });
    expect(stats.getByText('12 分')).toBeInTheDocument();
    expect(stats.getByText('4 天')).toBeInTheDocument();
    expect(stats.getByText('3 小时 12 分')).toBeInTheDocument();
    expect(stats.getByText('86 个')).toBeInTheDocument();
    expect(stats.getByRole('region', { name: '月历' })).toBeInTheDocument();
    const books = within(stats.getByRole('region', { name: '词典进度' }));
    expect(books.getByRole('link', { name: '添加词典' })).toHaveAttribute(
      'href',
      '/vocab/dictionaries',
    );
    expect(api.fetchVocabStats).toHaveBeenCalledTimes(1);
    expect(api.fetchVocabDays).toHaveBeenCalledTimes(1);
    expect(view.router.state.location.hash).toBe('');
    const toggle = hero.getByText('学习统计', { selector: 'summary' });
    await user.click(toggle);
    expect(toggle.closest('details')).not.toHaveAttribute('open');
    await user.click(toggle);
    expect(toggle.closest('details')).toHaveAttribute('open');
    expect(api.fetchVocabStats).toHaveBeenCalledTimes(1);
    await words();
  });
});

describe('studying from the home report', () => {
  it('opens the current dictionary without changing it', async () => {
    const user = userEvent.setup();
    const view = await open(['vocab:study:view', 'vocab:stats:view']);
    await user.click(await screen.findByRole('button', { name: '去学习《大学英语四级》' }));
    await waitFor(() => expect(view.router.state.location.pathname).toBe('/vocab/study'));
    expect(api.patchMine).not.toHaveBeenCalled();
  });

  it('waits for a dictionary switch and stays on the report if switching fails', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchVocabStats).mockResolvedValueOnce(
      vocabStats({
        dictionaries: [CET4, CET6].map((d) => ({
          dictionary_id: d.id,
          dictionary_name: d.name,
          word_count: d.word_count,
          learned: 3,
          due_today: 1,
        })),
      }),
    );
    vi.mocked(api.patchMine)
      .mockRejectedValueOnce(new Error('切换词典失败'))
      .mockResolvedValueOnce(ofMine(CET6, { is_current: true }));
    const view = await open();
    const button = await screen.findByRole('button', { name: '去学习《大学英语六级》' });
    await user.click(button);
    expect(await screen.findByText('切换词典失败')).toBeInTheDocument();
    expect(view.router.state.location.pathname).toBe('/home');
    expect(api.fetchStudy).not.toHaveBeenCalled();
    await user.click(button);
    await waitFor(() => expect(view.router.state.location.pathname).toBe('/vocab/study'));
    expect(api.patchMine).toHaveBeenLastCalledWith(CET6.id, { make_current: true });
  });
});

describe('who may do what', () => {
  it('offers each way only to whoever may take it', async () => {
    await open(['vocab:study:view']);
    const blockOfWords = await words();

    expect(blockOfWords.getByRole('button', { name: '开始学习' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '换词典' })).not.toBeInTheDocument();
    expect(screen.queryByRole('region', { name: '学习统计' })).not.toBeInTheDocument();
    expect(api.fetchVocabStats).not.toHaveBeenCalled();
    expect(screen.queryByRole('button', { name: '去练习' })).not.toBeInTheDocument();
  });

  it('somebody who may not study words sees the backend status alone', async () => {
    await open([]);

    expect(screen.getByRole('heading', { level: 1, name: '今日任务' })).toBeInTheDocument();
    expect(await screen.findByText('后端连接正常')).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: /^单词/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('region', { name: '对话' })).not.toBeInTheDocument();
    expect(screen.queryByRole('region', { name: '学习统计' })).not.toBeInTheDocument();
    expect(api.fetchVocabOverview).not.toHaveBeenCalled();
  });
});

describe('the backend status', () => {
  it('is still shown, at the foot of the page, as a line and not an alarm', async () => {
    await open();

    const status = await screen.findByText('后端连接正常');
    expect(status).toBeInTheDocument();
    // The backend being well is how things usually are: said in a line, in no box of a colour that means "look here".
    expect(status.closest('.ant-alert')).toBeNull();
    expect(status.closest('[role="alert"]')).toBeNull();
    const last = await dialogues();
    expect(
      last.getByRole('heading', { name: '对话' }).compareDocumentPosition(status) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
  });

  it('explains why the backend is unreachable, quotes the request id and retries on request', async () => {
    fetchBackendHealthMock.mockRejectedValueOnce(
      new ApiError({
        code: API_CODES.INTERNAL_ERROR,
        message: '服务内部出错了，请稍后再试',
        status: 500,
        requestId: 'req-7',
      }),
    );
    fetchBackendHealthMock.mockResolvedValueOnce({
      status: 'ok',
      checks: { mysql: 'ok', redis: 'ok' },
    });
    renderApp('/home');

    expect(await screen.findByText('后端连接异常')).toBeInTheDocument();
    expect(screen.getByText('服务内部出错了，请稍后再试')).toBeInTheDocument();
    expect(screen.getByText('请求编号：req-7')).toBeInTheDocument();

    await userEvent.click(screen.getByRole('button', { name: '重试' }));

    expect(await screen.findByText('后端连接正常')).toBeInTheDocument();
    expect(screen.queryByText('后端连接异常')).not.toBeInTheDocument();
    expect(fetchBackendHealthMock).toHaveBeenCalledTimes(2);
  });

  it('names the dependencies that keep the backend from being ready, in the same line', async () => {
    fetchBackendHealthMock.mockResolvedValue({
      status: 'degraded',
      checks: { mysql: 'ok', redis: 'fail' },
    });
    renderApp('/home');

    expect(await screen.findByText('后端未就绪')).toBeInTheDocument();
    expect(screen.getByText('mysql: 正常')).toBeInTheDocument();
    expect(screen.getByText('redis: 不可用')).toBeInTheDocument();
    expect(screen.queryByText('后端连接正常')).not.toBeInTheDocument();
    // Which check failed is named, and that is the whole of it: the backend does answer.
    expect(screen.getByText('后端未就绪').closest('.ant-alert')).toBeNull();
    expect(screen.queryByRole('button', { name: '重试' })).not.toBeInTheDocument();
  });
});

describe('when the numbers cannot be loaded', () => {
  it('says what the backend said, quotes the request, and offers to try again', async () => {
    const user = userEvent.setup();
    vi.mocked(api.fetchVocabOverview)
      .mockRejectedValueOnce(
        new ApiError({
          code: API_CODES.INTERNAL_ERROR,
          message: '服务内部出错了，请稍后再试',
          status: 500,
          requestId: 'req-8',
        }),
      )
      .mockResolvedValue(vocabOverview());
    await open();

    expect(await screen.findByText('服务内部出错了，请稍后再试')).toBeInTheDocument();
    expect(screen.getByText('请求编号：req-8')).toBeInTheDocument();
    expect(await screen.findByRole('region', { name: '合计' })).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: '重试' }));

    await words();
    expect(screen.queryByText('服务内部出错了，请稍后再试')).not.toBeInTheDocument();
  });
});

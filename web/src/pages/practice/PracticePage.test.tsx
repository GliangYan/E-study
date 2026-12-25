import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, expect, it, vi } from 'vitest';

import * as api from '@/shared/api/practice';
import { ApiError } from '@/shared/api/envelope';
import { profile } from '@/test/fixtures';
import { renderApp } from '@/test/render';
import { practiceSession, practiceTurn } from './fixtures.test-data';

vi.mock('@/shared/api/practice', async (original) => ({
  ...(await original<typeof api>()),
  fetchHistory: vi.fn<typeof api.fetchHistory>(),
  fetchSuggestions: vi.fn<typeof api.fetchSuggestions>(),
  startPractice: vi.fn<typeof api.startPractice>(),
  fetchPractice: vi.fn<typeof api.fetchPractice>(),
  answerPractice: vi.fn<typeof api.answerPractice>(),
  hintPractice: vi.fn<typeof api.hintPractice>(),
  revealPractice: vi.fn<typeof api.revealPractice>(),
  abandonPractice: vi.fn<typeof api.abandonPractice>(),
  reviewPractice: vi.fn<typeof api.reviewPractice>(),
}));

function open(url = '/practice', permissions = ['practice:dialogue:view']) {
  return renderApp(url, { user: profile({ permissions }) });
}

/**
 * jsdom lays nothing out and so has nothing to scroll: this records what the
 * page asks to bring into view, and on which element.
 */
function recordScrolling() {
  const intoView = vi.fn<Element['scrollIntoView']>();
  Element.prototype.scrollIntoView = intoView;
  return intoView;
}

/** The box an element is laid out in, `top` pixels down the window and of no size. */
function boxAt(top: number): DOMRect {
  return {
    x: 0,
    y: top,
    width: 0,
    height: 0,
    top,
    right: 0,
    bottom: top,
    left: 0,
    toJSON: () => ({}),
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(api.fetchSuggestions).mockResolvedValue([{ title: '餐厅点餐', category: '餐饮' }]);
  vi.mocked(api.fetchPractice).mockResolvedValue(practiceSession());
  vi.mocked(api.startPractice).mockResolvedValue(practiceSession());
});

it('requires the dialogue permission', async () => {
  open('/practice', []);
  expect(await screen.findByText(/没有权限/)).toBeInTheDocument();
  expect(api.fetchSuggestions).not.toHaveBeenCalled();
});

it('starts with a selected suggestion and difficulty, then keeps the session in the URL', async () => {
  const user = userEvent.setup();
  open();
  await user.click(await screen.findByRole('button', { name: '餐厅点餐' }));
  expect(screen.getByRole('textbox', { name: /想练习什么场景/ })).toHaveValue('餐厅点餐');
  await user.click(screen.getByRole('radio', { name: /B2/ }));
  await user.click(screen.getByRole('button', { name: '开始练习' }));
  const dialogue = await screen.findByRole('region', { name: '当前对话' });
  expect(within(dialogue).getByText('Are you ready to order?')).toBeInTheDocument();
  expect(api.startPractice).toHaveBeenCalledWith(
    { topic: '餐厅点餐', difficulty: 'B2' },
    expect.any(AbortSignal),
  );
  expect(window.location.pathname).toBe('/practice/test-session');
  expect(screen.getByText('演示')).toBeInTheDocument();
  expect(api.fetchPractice).not.toHaveBeenCalled();
});

it('sends no topic for a random scene and permits cancelling preparation', async () => {
  vi.mocked(api.startPractice).mockReturnValue(new Promise(() => {}));
  const user = userEvent.setup();
  open();
  await user.click(await screen.findByRole('button', { name: '开始练习' }));
  expect(screen.getByRole('status')).toHaveTextContent(/准备/);
  // Measured with the real models: about twenty seconds for a four-turn scene.
  expect(screen.getByText(/通常要二十秒左右/)).toBeInTheDocument();
  expect(api.startPractice).toHaveBeenCalledWith({ difficulty: 'B1' }, expect.any(AbortSignal));
  await user.click(screen.getByRole('button', { name: '取消' }));
  expect(vi.mocked(api.startPractice).mock.calls[0]?.[1].aborted).toBe(true);
  expect(screen.getByRole('button', { name: '开始练习' })).toBeEnabled();
});

it('restores a round, handles a wrong choice, a hint, and a correct choice before continuing', async () => {
  const user = userEvent.setup();
  vi.mocked(api.answerPractice)
    .mockResolvedValueOnce({
      correct: false,
      why: '这句话没有回答点餐的问题',
      turn: practiceTurn({ attempts: [1] }),
      session: practiceSession({ turn: null }),
    })
    .mockResolvedValueOnce({
      correct: true,
      why: '礼貌地询问菜单',
      session: practiceSession({ current_turn: 2, score: 4, turn: null }),
      turn: practiceTurn({
        attempts: [1, 0],
        result: {
          solved_on_try: 2,
          hint_used: true,
          points: 4,
          expressions: [],
        },
      }),
    });
  vi.mocked(api.hintPractice).mockResolvedValue({
    turn: practiceTurn({ attempts: [1], hint: '先礼貌地要一份菜单' }),
    session: practiceSession({ turn: null }),
  });
  open('/practice/test-session');
  await user.click(await screen.findByRole('button', { name: /B.*It was yesterday/ }));
  expect(await screen.findByText('这句话没有回答点餐的问题')).toBeInTheDocument();
  expect(screen.getByRole('button', { name: /B.*It was yesterday/ })).toBeDisabled();
  // Said out loud too: the option just clicked lost its focus with the verdict under it.
  expect(screen.getByRole('status')).toHaveTextContent(
    '不对。这句话没有回答点餐的问题。还可以尝试 2 次。',
  );
  await user.click(screen.getByRole('button', { name: /提示/ }));
  expect(await screen.findByText('先礼貌地要一份菜单')).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: /A.*Could I see/ }));
  expect(await screen.findByText('回答正确')).toBeInTheDocument();
  vi.mocked(api.fetchPractice).mockResolvedValue(
    practiceSession({
      current_turn: 2,
      score: 4,
      turn: practiceTurn({ turn_no: 2, other_line: 'What would you like?' }),
    }),
  );
  // The verdict speaks for itself; the status has nothing more to add.
  expect(screen.getByRole('status')).toHaveTextContent('');
  await user.click(screen.getByRole('button', { name: '继续' }));
  expect(await screen.findByText('What would you like?')).toBeInTheDocument();
  expect(api.answerPractice).toHaveBeenCalledWith('test-session', 1, 0);
});

it('reads out a reason as one sentence, however the model ended it', async () => {
  const user = userEvent.setup();
  vi.mocked(api.answerPractice).mockResolvedValue({
    correct: false,
    why: '答非所问：对方在问你要不要现在点餐。',
    turn: practiceTurn({ attempts: [1] }),
    session: practiceSession({ turn: null }),
  });
  open('/practice/test-session');
  await user.click(await screen.findByRole('button', { name: /B.*It was yesterday/ }));
  expect(await screen.findByText('答非所问：对方在问你要不要现在点餐。')).toBeInTheDocument();
  expect(screen.getByRole('status')).toHaveTextContent(
    '不对。答非所问：对方在问你要不要现在点餐。还可以尝试 2 次。',
  );
});

it('brings the verdict into view, which sits under the last option', async () => {
  const intoView = recordScrolling();
  const user = userEvent.setup();
  vi.mocked(api.answerPractice).mockResolvedValue({
    correct: true,
    why: '礼貌地询问菜单',
    turn: practiceTurn({
      attempts: [0],
      result: { solved_on_try: 1, hint_used: false, points: 10, expressions: [] },
      options: practiceTurn().options.map((option, index) => ({
        ...option,
        correct: index === 0,
        why: '礼貌地询问菜单',
      })),
    }),
    session: practiceSession({ score: 10, turn: null }),
  });
  open('/practice/test-session');
  await user.click(await screen.findByRole('button', { name: /A.*Could I see/ }));
  expect(await screen.findByText('回答正确')).toBeInTheDocument();
  // Nothing is asked for while the turn is still open.
  expect(intoView).toHaveBeenCalledTimes(1);
  expect(intoView.mock.contexts[0]).toBe(
    screen.getByText('回答正确').closest('.practice-feedback'),
  );
  expect(intoView).toHaveBeenCalledWith({ block: 'nearest', behavior: 'smooth' });
});

it('takes the reader back up to the opening line when the next turn begins', async () => {
  const intoView = recordScrolling();
  const scrollBy = vi.fn<typeof window.scrollBy>();
  vi.spyOn(window, 'scrollBy').mockImplementation(scrollBy);
  const user = userEvent.setup();
  vi.mocked(api.answerPractice).mockResolvedValue({
    correct: true,
    why: '礼貌地询问菜单',
    turn: practiceTurn({
      attempts: [0],
      result: { solved_on_try: 1, hint_used: false, points: 10, expressions: [] },
      options: practiceTurn().options.map((option, index) => ({
        ...option,
        correct: index === 0,
        why: '礼貌地询问菜单',
      })),
    }),
    session: practiceSession({ score: 10, turn: null }),
  });
  vi.mocked(api.fetchPractice).mockResolvedValue(
    practiceSession({
      current_turn: 2,
      score: 10,
      turn: practiceTurn({ turn_no: 2, other_line: 'What would you like?' }),
    }),
  );
  open('/practice/test-session');
  await user.click(await screen.findByRole('button', { name: /A.*Could I see/ }));
  expect(await screen.findByText('回答正确')).toBeInTheDocument();
  // jsdom lays nothing out: from here on whatever is measured begins 300px
  // above the top of the window, which is where the last turn left the page.
  const geometry = vi
    .spyOn(HTMLElement.prototype, 'getBoundingClientRect')
    .mockImplementation(() => boxAt(-300));
  await user.click(screen.getByRole('button', { name: '继续' }));
  await screen.findByText('What would you like?');
  geometry.mockRestore();
  // Only on the turn's account: the verdict needed no second word.
  expect(scrollBy).toHaveBeenCalledExactlyOnceWith({ top: -300, behavior: 'smooth' });
  expect(intoView).toHaveBeenCalledTimes(1);
});

it('starts the summary from the top when it takes the place of the round', async () => {
  const intoView = recordScrolling();
  const user = userEvent.setup();
  const completed = practiceSession({
    status: 'completed',
    current_turn: 4,
    turn: null,
    score: 26,
    summary: { score: 26, max_score: 40, rating: '继续加油', first_try_turns: 2, hints_used: 1 },
  });
  vi.mocked(api.revealPractice).mockResolvedValue({
    session: completed,
    turn: practiceTurn({
      result: { solved_on_try: null, hint_used: false, points: 0, expressions: [] },
    }),
  });
  vi.mocked(api.reviewPractice).mockResolvedValue({ session: completed, turns: [] });
  open('/practice/test-session');
  await user.click(await screen.findByRole('button', { name: '看答案' }));
  await user.click(await screen.findByRole('button', { name: '查看总结' }));
  await screen.findByRole('region', { name: '本局总结' });
  const asked = intoView.mock.calls.map(([where]) => where);
  expect(asked.at(-1)).toEqual({ block: 'start', behavior: 'smooth' });
  const last = intoView.mock.contexts.at(-1);
  expect(last).toBe(screen.getByRole('main', { name: '情景对话' }));
});

it('leaves the page where it is when it opens straight onto the summary', async () => {
  const intoView = recordScrolling();
  vi.mocked(api.fetchPractice).mockResolvedValue(
    practiceSession({
      status: 'completed',
      current_turn: 4,
      turn: null,
      score: 30,
      summary: {
        score: 30,
        max_score: 40,
        rating: '良好',
        first_try_turns: 3,
        hints_used: 0,
      },
    }),
  );
  open('/practice/test-session');
  await screen.findByRole('region', { name: '本局总结' });
  expect(intoView).not.toHaveBeenCalled();
});

it('shows the server score and review after revealing the last answer', async () => {
  const user = userEvent.setup();
  const completed = practiceSession({
    status: 'completed',
    current_turn: 4,
    turn: null,
    score: 26,
    summary: { score: 26, max_score: 40, rating: '继续加油', first_try_turns: 2, hints_used: 1 },
  });
  const turn = practiceTurn({
    result: {
      solved_on_try: null,
      hint_used: false,
      points: 0,
      expressions: [{ text: 'Could I', meaning: '我可以……吗' }],
    },
    options: practiceTurn().options.map((option, index) => ({
      ...option,
      correct: index === 0,
      why: '礼貌地询问菜单',
    })),
  });
  vi.mocked(api.revealPractice).mockResolvedValue({ session: completed, turn });
  vi.mocked(api.reviewPractice).mockResolvedValue({ session: completed, turns: [turn] });
  open('/practice/test-session');
  await user.click(await screen.findByRole('button', { name: '看答案' }));
  await user.click(await screen.findByRole('button', { name: '查看总结' }));
  expect(
    within(await screen.findByRole('region', { name: '本局总结' })).getByText('26'),
  ).toBeInTheDocument();
  expect(screen.getByText('继续加油')).toBeInTheDocument();
  expect(await screen.findByText('我可以……吗')).toBeInTheDocument();
  expect(screen.queryByRole('button', { name: /朗读短语/ })).not.toBeInTheDocument();
  await waitFor(() => expect(api.reviewPractice).toHaveBeenCalled());
});

it('marks every option once the turn is over, and none before', async () => {
  const user = userEvent.setup();
  const turn = practiceTurn({
    attempts: [0],
    result: { solved_on_try: 1, hint_used: false, points: 10, expressions: [] },
    options: practiceTurn().options.map((option, index) => ({
      ...option,
      correct: index === 0,
      why: '礼貌地询问菜单',
    })),
  });
  vi.mocked(api.answerPractice).mockResolvedValue({
    correct: true,
    why: '礼貌地询问菜单',
    turn,
    session: practiceSession({ score: 10, turn: null }),
  });
  open('/practice/test-session');
  await screen.findByRole('button', { name: /A.*Could I see/ });
  expect(screen.queryByRole('img', { name: /^(正确|错误)选项$/ })).not.toBeInTheDocument();
  await user.click(await screen.findByRole('button', { name: /A.*Could I see/ }));
  expect(await screen.findByText('回答正确')).toBeInTheDocument();
  expect(screen.getAllByRole('img', { name: '正确选项' })).toHaveLength(1);
  expect(screen.getAllByRole('img', { name: '错误选项' })).toHaveLength(3);
});

it('follows the server when it says this page is behind the session', async () => {
  // Another tab played the turn: the backend answers 409 TURN_NOT_CURRENT,
  // and the page reads the session again instead of insisting on its own.
  const user = userEvent.setup();
  vi.mocked(api.fetchPractice)
    .mockResolvedValueOnce(practiceSession())
    .mockResolvedValue(
      practiceSession({
        current_turn: 2,
        score: 6,
        turn: practiceTurn({ turn_no: 2, other_line: 'What would you like to drink?' }),
      }),
    );
  vi.mocked(api.answerPractice).mockRejectedValue(
    new ApiError({
      code: 'TURN_NOT_CURRENT',
      message: '这一轮已经过去了',
      status: 409,
      requestId: '',
    }),
  );
  open('/practice/test-session');
  await user.click(await screen.findByRole('button', { name: /A.*Could I see/ }));
  expect(await screen.findByText('What would you like to drink?')).toBeInTheDocument();
  expect(screen.getByText('第 2 / 4 轮')).toBeInTheDocument();
  // Caught up: nothing is left to say about it.
  await waitFor(() => expect(screen.queryByText('这一轮已经过去了')).not.toBeInTheDocument());
});

it('shows the end of the session when the server says it is over', async () => {
  const user = userEvent.setup();
  vi.mocked(api.fetchPractice)
    .mockResolvedValueOnce(practiceSession())
    .mockResolvedValue(
      practiceSession({
        status: 'completed',
        current_turn: 4,
        score: 30,
        turn: null,
        summary: {
          score: 30,
          max_score: 40,
          rating: '良好',
          first_try_turns: 3,
          hints_used: 0,
        },
      }),
    );
  vi.mocked(api.answerPractice).mockRejectedValue(
    new ApiError({
      code: 'SESSION_FINISHED',
      message: '这一局已经结束了',
      status: 409,
      requestId: '',
    }),
  );
  vi.mocked(api.reviewPractice).mockResolvedValue({ session: practiceSession(), turns: [] });
  open('/practice/test-session');
  await user.click(await screen.findByRole('button', { name: /A.*Could I see/ }));
  expect(await screen.findByText('良好')).toBeInTheDocument();
});

it('draws the scene and the portrait from the files the backend kept', async () => {
  const file = (letter: string) => `/media/images/${letter.repeat(64)}`;
  vi.mocked(api.fetchPractice).mockResolvedValue(
    practiceSession({ scene_image: file('a'), portrait_image: file('b') }),
  );
  open('/practice/test-session');
  expect(await screen.findByRole('img', { name: '对话场景插画' })).toHaveAttribute(
    'src',
    file('a'),
  );
  expect(screen.getByRole('img', { name: 'Daniel 的角色插画' })).toHaveAttribute('src', file('b'));
});

it('stands in for a scene and a portrait that are not there, or not from this site', async () => {
  open('/practice/test-session');
  await screen.findByText('Are you ready to order?');
  expect(screen.queryByRole('img', { name: '对话场景插画' })).not.toBeInTheDocument();
  expect(document.querySelector('.practice-monogram')).toHaveTextContent('D');

  // An address from somewhere else is nobody's picture.
  vi.mocked(api.fetchPractice).mockResolvedValue(
    practiceSession({
      scene_image: 'https://elsewhere.test/scene.png',
      portrait_image: '/media/images/../secret',
    }),
  );
  open('/practice/test-session');
  await screen.findByText('Are you ready to order?');
  expect(screen.queryByRole('img', { name: '对话场景插画' })).not.toBeInTheDocument();
  expect(screen.queryByRole('img', { name: 'Daniel 的角色插画' })).not.toBeInTheDocument();
});

it('opens a saved dialogue without starting another generation', async () => {
  const user = userEvent.setup();
  vi.mocked(api.fetchHistory).mockResolvedValue([
    {
      id: 'test-session',
      title: '老街餐馆',
      finished: '2026-12-12 10:01',
      difficulty: 'B1',
      score: 26,
      turns: 4,
      completed: true,
    },
  ]);
  open();
  await user.click(await screen.findByRole('button', { name: '练习记录' }));
  const link = await screen.findByRole('link', { name: /老街餐馆/ });
  expect(link).toHaveAttribute('href', '/practice/test-session');
  expect(api.startPractice).not.toHaveBeenCalled();
});

it('keeps the selected history page in the URL and hides the extra lookahead row', async () => {
  const user = userEvent.setup();
  const rows = Array.from({ length: 21 }, (_, i) => ({
    id: String(i),
    title: '场景' + (i + 1),
    finished: '2026-12-12 10:01',
    difficulty: 'B1',
    score: 26,
    turns: 4,
    completed: true,
  }));
  vi.mocked(api.fetchHistory).mockImplementation(async (page) =>
    page === 1 ? rows : rows.slice(20),
  );
  const view = open('/practice?difficulty=B1');
  await user.click(await screen.findByRole('button', { name: '练习记录' }));
  await screen.findByRole('link', { name: /场景20/ });
  expect(screen.queryByText('场景21')).not.toBeInTheDocument();
  expect(screen.getByRole('button', { name: '上一页' })).toBeDisabled();
  await user.click(screen.getByRole('button', { name: '下一页' }));
  await screen.findByText('场景21');
  expect(view.router.state.location.search).toBe('?difficulty=B1&history=2');
  expect(screen.getByRole('button', { name: '下一页' })).toBeDisabled();
  await user.click(screen.getByRole('button', { name: '上一页' }));
  await screen.findByText('场景20');
});

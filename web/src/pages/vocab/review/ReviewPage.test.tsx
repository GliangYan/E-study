import { act, fireEvent, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { expect, it, vi, beforeEach } from 'vitest';
import { profile } from '@/test/fixtures';
import { renderApp } from '@/test/render';
import { ApiError } from '@/shared/api/envelope';
import * as api from '@/shared/api/vocab';
import { vocabStudy, vocabTask, vocabWord, vocabResult } from '../fixtures.test-data';
import { fastAndClean, onMistake, SHOO_MS } from './reactions';

vi.mock('@/shared/api/vocab', async (original) => ({
  ...(await original<typeof api>()),
  fetchReview: vi.fn<typeof api.fetchReview>(),
  postResult: vi.fn<typeof api.postResult>(),
}));
beforeEach(() => {
  vi.clearAllMocks();
});
function open() {
  renderApp('/vocab/review', { user: profile({ permissions: ['vocab:study:view'] }) });
  return screen.findByRole('textbox', { name: '拼写英文' });
}
it('uses strict boundaries and rewards only fast clean answers', () => {
  expect([5, 6, 8, 9].map((n) => onMistake(n, 10))).toEqual(['angry', 'fire', 'fire', 'smash']);
  expect(fastAndClean('cat', 3000, 0)).toBe(true);
  expect(fastAndClean('cat', 3001, 0)).toBe(false);
  expect(fastAndClean('keyboard', 5000, 0)).toBe(true);
  expect(fastAndClean('cat', 100, 1)).toBe(false);
});
it('mirrors typing, reacts to touch, counts each missed word once and keeps practice local', async () => {
  vi.mocked(api.fetchReview).mockRejectedValue(
    new ApiError({ code: 'NO_DUE_REVIEWS', message: '暂无', status: 409, requestId: '' }),
  );
  const user = userEvent.setup();
  const input = await open();
  const desk = await screen.findByRole('img', { name: '灰白猫和电脑' });
  const cat = desk.querySelector('.rv-flat-cat');
  if (!cat) throw new Error('missing cat');
  fireEvent.pointerEnter(cat);
  expect(desk.parentElement).toHaveAttribute('data-mood', 'annoyed');
  await user.type(input, 'ca');
  expect(desk).toHaveTextContent('ca');
  await user.keyboard('t');
  expect(desk.parentElement).toHaveAttribute('data-mood', 'praise');
  await screen.findByRole('button', { name: /下一词/ });
  await user.keyboard('{Enter}xx');
  expect(desk.parentElement).toHaveAttribute('data-mood', 'angry');
  expect(screen.getByText('错词')).toHaveTextContent('错词 1');
  fireEvent.pointerEnter(cat);
  expect(desk.parentElement).toHaveAttribute('data-mood', 'annoyed');
  expect(desk.parentElement).toHaveAttribute('data-base-mood', 'angry');
  await user.keyboard('desk');
  await screen.findByRole('button', { name: /下一词/ });
  expect(api.postResult).not.toHaveBeenCalled();
});
it('can shoo repeatedly after giving up without resetting the broken screen or saving again', async () => {
  vi.mocked(api.fetchReview).mockResolvedValue(
    vocabStudy({
      task: vocabTask({ new_total: 0, review_total: 1, remaining: 1 }),
      tried: [],
      memory: [],
      queue: [vocabWord({ kind: 'review', headword: 'cat' })],
    }),
  );
  vi.mocked(api.postResult).mockResolvedValue(vocabResult());
  const user = userEvent.setup();
  await open();
  await user.click(await screen.findByRole('button', { name: /看答案/ }));
  await screen.findByRole('button', { name: /下一词/ });
  const desk = screen.getByRole('img', { name: '灰白猫和电脑' });
  const cat = desk.querySelector('.rv-flat-cat');
  if (!cat) throw new Error('missing cat');
  expect(desk.parentElement).toHaveAttribute('data-mood', 'smash');
  vi.useFakeTimers();
  try {
    fireEvent.pointerEnter(cat, { clientX: 25, clientY: 30 });
    expect(desk.parentElement).toHaveAttribute('data-mood', 'annoyed');
    expect(desk.parentElement).toHaveAttribute('data-base-mood', 'smash');
    act(() => {
      vi.advanceTimersByTime(SHOO_MS + 1);
    });
    expect(desk.parentElement).toHaveAttribute('data-mood', 'smash');
    fireEvent.pointerMove(cat, { clientX: 50, clientY: 30 });
    expect(desk.parentElement).toHaveAttribute('data-mood', 'annoyed');
    act(() => {
      vi.advanceTimersByTime(SHOO_MS + 1);
    });
    fireEvent.pointerDown(cat);
    expect(desk.parentElement).toHaveAttribute('data-mood', 'annoyed');
    expect(api.postResult).toHaveBeenCalledTimes(1);
  } finally {
    vi.useRealTimers();
  }
});
it('retries the same review attempt after a save failure', async () => {
  vi.mocked(api.fetchReview).mockResolvedValue(
    vocabStudy({
      task: vocabTask({ new_total: 0, review_total: 1, remaining: 1 }),
      tried: [],
      memory: [],
      queue: [vocabWord({ kind: 'review', headword: 'cat' })],
    }),
  );
  vi.mocked(api.postResult)
    .mockRejectedValueOnce(new Error('offline'))
    .mockResolvedValue(vocabResult());
  const user = userEvent.setup();
  await user.type(await open(), 'cat');
  await user.click(await screen.findByRole('button', { name: '重试保存' }));
  await user.click(await screen.findByRole('button', { name: /下一词/ }));
  expect(api.postResult).toHaveBeenCalledTimes(2);
  expect(vi.mocked(api.postResult).mock.calls[0]).toEqual(vi.mocked(api.postResult).mock.calls[1]);
  expect(screen.getByText(/本轮完成/)).toBeVisible();
});

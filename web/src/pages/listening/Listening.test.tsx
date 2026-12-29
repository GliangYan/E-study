import { act, fireEvent, render, screen, renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import * as api from '@/shared/api/listening';
import { listening } from '@/demo/listening';
import { Player } from './Player';
import { command, read, reconcile, useProgress } from './progress';

beforeEach(() => localStorage.clear());
afterEach(() => {
  vi.unstubAllGlobals();
  localStorage.clear();
});

function player() {
  const el = document.createElement('audio');
  const play = vi.spyOn(el, 'play').mockResolvedValue();
  const pause = vi.spyOn(el, 'pause').mockImplementation(() => {});
  vi.spyOn(el, 'load').mockImplementation(() => {});
  vi.stubGlobal(
    'Audio',
    vi.fn(function () {
      return el;
    }),
  );
  return { el, play, pause };
}
const props = { auto: true, heard: false, storage: 'test', src: '1.wav', disabled: false };
it('waits for real playback, handles blocking and load errors without submitting', async () => {
  const { el, play } = player();
  play.mockRejectedValueOnce(new DOMException('blocked', 'NotAllowedError'));
  const end = vi.fn<() => void>();
  render(<Player {...props} onEnd={end} onChoice={vi.fn<() => void>()} />);
  fireEvent.click(await screen.findByText('点击播放'));
  expect(screen.queryByText('播放中')).toBeNull();
  fireEvent.error(el);
  fireEvent.click(screen.getByText('切换备用音源'));
  expect(el.src).toMatch(/1\.m4a$/);
  expect(end).not.toHaveBeenCalled();
  fireEvent.playing(el);
  expect(screen.getByText('播放中')).toBeVisible();
  fireEvent.ended(el);
  expect(end).toHaveBeenCalledTimes(1);
});

it('pauses in the background, distinguishes resume from replay and ignores repeated keys', () => {
  const { el, play, pause } = player();
  const choose = vi.fn<(i: number) => void>();
  const { unmount } = render(<Player {...props} onEnd={vi.fn<() => void>()} onChoice={choose} />);
  fireEvent.playing(el);
  const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
  fireEvent(document, new Event('visibilitychange'));
  expect(pause).toHaveBeenCalledOnce();
  hidden.mockReturnValue(false);
  fireEvent(document, new Event('visibilitychange'));
  expect(play).toHaveBeenCalledOnce();
  fireEvent.keyDown(window, { code: 'Space' });
  fireEvent.playing(el);
  fireEvent.click(screen.getByText('原速'));
  expect(el.playbackRate).toBe(0.8);
  fireEvent.click(screen.getByText('重听'));
  fireEvent.playing(el);
  expect(read('test.1.wav', null)).toEqual({ plays: 2, slow: true });
  fireEvent.keyDown(window, { key: '1', repeat: true });
  fireEvent.keyDown(screen.getByRole('slider'), { key: '2' });
  fireEvent.keyDown(window, { key: '3' });
  expect(choose).toHaveBeenCalledExactlyOnceWith(2);
  unmount();
  expect(pause).toHaveBeenCalledTimes(2);
});
async function fresh() {
  const result = await listening('/listening/generate', {});
  if (!('id' in result)) throw Error();
  return result;
}
it('reconciles a lost acknowledgement before retrying the same request', async () => {
  const s = { ...(await fresh()), heard: true };
  const pending = command(s, 'answer', 'main-1');
  const scored = { ...s, answered: true, revision: 1 };
  const send = vi.spyOn(api, 'request').mockResolvedValueOnce(s).mockResolvedValue(scored);
  expect(await reconcile(s.id, pending)).toEqual(scored);
  expect(send.mock.calls).toEqual([[s.id], [s.id, pending]]);
  send.mockClear();
  expect(await reconcile(s.id, pending)).toEqual(scored);
  expect(send.mock.calls).toEqual([[s.id]]);
});
it('keeps the demo script private until submission, with fixed order after either choice', async () => {
  let previous = '';
  for (const choice of ['main-1', 'main-2']) {
    const s = await fresh();
    expect(JSON.stringify(s)).not.toContain('chicken');
    expect(s.prompt.audio).not.toBe(previous);
    previous = s.prompt.audio;
    const path = '/listening/sessions/' + s.id;
    await listening(path, command(s, 'heard'));
    const answer = command(s, 'answer', choice);
    const result = await listening(path, answer);
    if (!('answers' in result)) throw Error();
    expect(result.score).toBe(choice === result.answers[0]?.line.correct ? 10 : 0);
    expect(await listening(path, answer)).toEqual(result);
    const next = await listening(path, command(result, 'next'));
    expect(next).toMatchObject({ prompt: { field: { id: 'side' } } });
  }
});
it('does not share a pending answer across accounts', async () => {
  const s = await fresh();
  const send = vi.spyOn(api, 'request').mockResolvedValue({ ...s, heard: true });
  const account = vi.spyOn(api, 'useAccount').mockReturnValue(1);
  const view = renderHook(() => useProgress(s.id, false));
  await waitFor(() => expect(view.result.current.session).toBeDefined());
  send.mockRejectedValueOnce(Error('offline'));
  act(() => view.result.current.submit(command(s, 'answer', 'main-2')));
  await waitFor(() => expect(view.result.current.error).toBe('offline'));
  expect(view.result.current.pending?.choice).toBe('main-2');
  view.unmount();
  account.mockReturnValue(2);
  const other = renderHook(() => useProgress(s.id, false));
  await waitFor(() => expect(other.result.current.session).toBeDefined());
  expect(other.result.current.pending).toBeNull();
});

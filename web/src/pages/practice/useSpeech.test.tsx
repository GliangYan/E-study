import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { mediaPath } from '@/shared/api/practice';
import { useSpeech } from './useSpeech';

const speak = vi.fn<(utterance: SpeechSynthesisUtterance) => void>();
const cancel = vi.fn<() => void>();
const play = vi.fn<() => Promise<void>>().mockResolvedValue();
const pause = vi.fn<() => void>();
const players: FakeAudio[] = [];
class FakeAudio {
  play = play;
  pause = pause;
  currentTime = 0;
  preload = '';
  onended: (() => void) | null = null;
  onerror: (() => void) | null = null;
  onplaying: (() => void) | null = null;
  constructor() {
    players.push(this);
  }
}
const url = `/media/audio/${'a'.repeat(64)}`;
const voices: FakeVoice[] = [];
class FakeVoice {
  text: string;
  lang = '';
  onend: (() => void) | null = null;
  onerror: (() => void) | null = null;
  onstart: (() => void) | null = null;
  constructor(text: string) {
    this.text = text;
    voices.push(this);
  }
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
  players.length = 0;
  voices.length = 0;
  play.mockResolvedValue();
  vi.stubGlobal('speechSynthesis', {
    speak,
    cancel,
    resume: vi.fn<() => void>(),
    getVoices: () => [],
  });
  vi.stubGlobal('SpeechSynthesisUtterance', FakeVoice);
  vi.stubGlobal('Audio', FakeAudio);
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it('does not interrupt narration on hover, and reads the option after it ends', () => {
  const { result } = renderHook(() => useSpeech());
  act(() => result.current.play('Opening line', url));
  pause.mockClear();
  cancel.mockClear();
  act(() => {
    result.current.schedule('Option A');
    vi.advanceTimersByTime(150);
  });
  expect(pause).not.toHaveBeenCalled();
  expect(cancel).not.toHaveBeenCalled();
  expect(speak).not.toHaveBeenCalled();
  act(() => players[0]?.onended?.());
  expect(speak).toHaveBeenCalledWith(expect.objectContaining({ text: 'Option A', lang: 'en-US' }));
});

it('leaving only cancels the pending preview, including during browser narration', () => {
  const { result } = renderHook(() => useSpeech());
  act(() => result.current.play('Opening line'));
  cancel.mockClear();
  act(() => {
    result.current.schedule('Option A');
    vi.advanceTimersByTime(150);
    result.current.cancelPreview();
  });
  expect(cancel).not.toHaveBeenCalled();
  act(() => {
    voices.at(-1)?.onend?.();
  });
  expect(speak).toHaveBeenCalledTimes(1);
});

it('debounces a quick pass and only reads the latest hovered option', () => {
  const { result } = renderHook(() => useSpeech());
  act(() => {
    result.current.schedule('A');
    vi.advanceTimersByTime(149);
    result.current.cancelPreview();
    vi.advanceTimersByTime(1);
  });
  expect(speak).not.toHaveBeenCalled();
  act(() => {
    result.current.schedule('B');
    result.current.schedule('C');
    vi.advanceTimersByTime(150);
  });
  expect(speak).toHaveBeenCalledTimes(1);
  expect(speak.mock.lastCall?.[0].text).toBe('C');
});

it('an explicit click plays immediately and mouseleave or blur cannot cancel it', () => {
  const { result } = renderHook(() => useSpeech());
  act(() => result.current.play('Opening line', url));
  act(() => {
    result.current.schedule('A');
    result.current.play('B');
    result.current.cancelPreview();
    vi.advanceTimersByTime(150);
  });
  expect(pause).toHaveBeenCalledTimes(1);
  expect(speak).toHaveBeenCalledTimes(1);
  expect(speak.mock.lastCall?.[0].text).toBe('B');
});

it('falls back on a file error and ignores errors from an older player', async () => {
  const { result } = renderHook(() => useSpeech());
  act(() => result.current.play('A', url));
  const staleError = players[0]?.onerror;
  act(() => result.current.play('B', `/media/audio/${'b'.repeat(64)}`));
  await act(async () => {
    staleError?.();
    players[1]?.onerror?.();
  });
  expect(speak).toHaveBeenCalledTimes(1);
  expect(speak.mock.lastCall?.[0].text).toBe('B');
});

it('falls back if a file stalls and reports failure when browser speech also fails', () => {
  const { result } = renderHook(() => useSpeech());
  act(() => {
    result.current.play('A', url);
    vi.advanceTimersByTime(8000);
  });
  expect(speak).toHaveBeenCalledTimes(1);
  act(() => {
    voices.at(-1)?.onerror?.();
  });
  expect(result.current.unavailable).toBe(true);
});

it('falls back on autoplay rejection but never starts a pending preview after unmount', async () => {
  play.mockRejectedValueOnce(new Error('blocked'));
  const { result, unmount } = renderHook(() => useSpeech());
  await act(async () => result.current.play('A', url));
  expect(speak.mock.lastCall?.[0].text).toBe('A');
  act(() => result.current.schedule('B'));
  unmount();
  act(() => {
    vi.advanceTimersByTime(8000);
  });
  expect(speak).toHaveBeenCalledTimes(1);
});

it('reuses preloaded players when a hint or answer changes the options array', () => {
  const { result, unmount } = renderHook(() => useSpeech());
  act(() => {
    result.current.preload([url]);
    result.current.play('A', url);
    result.current.preload([url]);
  });
  expect(players).toHaveLength(1);
  unmount();
  expect(pause).toHaveBeenCalledTimes(1);
});

it('ignores external, traversing and malformed media paths', () => {
  for (const path of [
    'https://other.test/media/a',
    '//other.test',
    '/media/../x',
    '/media/audio/x',
    '/media/audio/%2e%2e',
  ])
    expect(mediaPath(path)).toBeUndefined();
  expect(mediaPath(`/media/images/${'b'.repeat(64)}`)).toBe(`/media/images/${'b'.repeat(64)}`);
});

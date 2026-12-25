import { fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { PracticeRound } from './PracticeRound';
import { practiceSession, practiceTurn } from './fixtures.test-data';

const speak = vi.fn<(utterance: SpeechSynthesisUtterance) => void>();
const cancel = vi.fn<() => void>();
beforeEach(() => {
  vi.clearAllMocks();
  vi.stubGlobal('speechSynthesis', { speak, cancel, getVoices: () => [] });
  vi.stubGlobal(
    'SpeechSynthesisUtterance',
    class {
      text: string;
      constructor(text: string) {
        this.text = text;
      }
    },
  );
});
afterEach(() => vi.unstubAllGlobals());

it('reads a clicked wrong answer immediately, keeps reading after blur and feedback, and can replay it', () => {
  const choose = vi.fn<(index: number) => void>();
  const props = {
    session: practiceSession(),
    turn: practiceTurn(),
    busy: false,
    feedback: null,
    reasons: {},
    choose,
    hint: vi.fn<() => void>(),
    reveal: vi.fn<() => void>(),
    next: vi.fn<() => void>(),
  };
  const { rerender } = render(<PracticeRound {...props} />);
  const option = screen.getByRole('button', { name: /B.*It was yesterday/ });
  fireEvent.click(option);
  expect(choose).toHaveBeenCalledWith(1);
  expect(speak.mock.lastCall?.[0].text).toBe('It was yesterday.');
  const stops = cancel.mock.calls.length;
  fireEvent.blur(option);
  fireEvent.mouseLeave(option);
  rerender(
    <PracticeRound
      {...props}
      turn={practiceTurn({ attempts: [1], other_line_audio: `/media/audio/${'a'.repeat(64)}` })}
      feedback={{ correct: false, why: '答非所问' }}
    />,
  );
  expect(cancel).toHaveBeenCalledTimes(stops);
  expect(speak).toHaveBeenCalledTimes(2);
  expect(option).toBeDisabled();
  fireEvent.click(screen.getByRole('button', { name: '朗读选项 B' }));
  expect(speak).toHaveBeenCalledTimes(3);
  expect(speak.mock.lastCall?.[0].text).toBe('It was yesterday.');
});

it('honors muted automatic reading while keeping the explicit replay buttons usable', () => {
  render(
    <PracticeRound
      session={practiceSession()}
      turn={practiceTurn()}
      busy={false}
      feedback={null}
      reasons={{}}
      choose={vi.fn<() => void>()}
      hint={vi.fn<() => void>()}
      reveal={vi.fn<() => void>()}
      next={vi.fn<() => void>()}
    />,
  );
  fireEvent.click(screen.getByRole('button', { name: '自动朗读：开' }));
  fireEvent.click(screen.getByRole('button', { name: /B.*It was yesterday/ }));
  expect(speak).toHaveBeenCalledTimes(1);
  fireEvent.click(screen.getByRole('button', { name: '朗读选项 B' }));
  expect(speak).toHaveBeenCalledTimes(2);
});

import type { VocabStudy } from '@/shared/api/vocab';
import type { Keycap } from '@/shared/ui/Keycaps';

/** How a word went, one time. */
export interface Try {
  passed: boolean;
  mistakes: number;
  gaveUp: boolean;
  /** How long the word was on screen, the time the page was hidden left out. */
  ms: number;
}

/** Where the page is among the words of the task. */
export interface Walk {
  /** The word on screen; `null` when there is none left. */
  current: number | null;
  /** The words still to come, in order — the ones given another go at the end. */
  order: number[];
  /** How many words have been gone past. */
  goneBy: number;
  /** Words on their second go in this task. */
  second: number[];
}

/** A word the server says was tried in the task and not passed. */
export const RELEARN = 'relearn';

/**
 * The set as a row of keys, one for each word, in the order the page takes
 * them up. A word the page has seen passed is filled, one it has seen missed
 * is red, the one on screen is outlined and the rest are hollow.
 *
 * Of the words typed before the page was opened the server is the one that
 * knows. One it keeps as typed clean, or one that is no longer waiting in the
 * queue, was got right; one still in the queue for another go was not.
 */
export function keysOf(first: VocabStudy, on: Walk, tries: Record<number, Try[]>): Keycap[] {
  const inQueue = new Set(first.queue.map((word) => word.word_id));
  const kept = new Map(first.tried.map((one) => [one.word_id, one.clean]));

  const stateOf = (id: number): Keycap => {
    if (id === on.current) return 'now';
    const seen = tries[id];
    if (seen !== undefined) return seen.some((attempt) => attempt.passed) ? 'done' : 'missed';
    if (kept.has(id)) return inQueue.has(id) ? 'missed' : 'done';
    return 'todo';
  };

  // Those got right before the page was opened are through with the queue: they come first.
  const before = [...kept.keys()].filter((id) => !inQueue.has(id));
  const untried = first.queue.filter((word) => word.kind !== RELEARN).map((word) => word.word_id);
  const again = first.queue.filter((word) => word.kind === RELEARN).map((word) => word.word_id);
  return [...before, ...untried, ...again].map(stateOf);
}

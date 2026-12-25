import { FSRS, Rating, createEmptyCard } from 'ts-fsrs';
import type { VocabStudy, VocabWordBrief } from '@/shared/api/vocab';
import type { Try } from './setKeys';

export const phases = ['跟写', '拼写', '听写', '默写', '自测'] as const;
export type Phase = (typeof phases)[number];
interface Prompt {
  id: number;
  mode: Phase;
}
interface Round {
  items: Prompt[];
  retry: boolean;
}
export interface Progress {
  mastered: number[];
  rounds: Round[];
  wrong: number[];
  errors: Record<number, number>;
  elapsed: Record<number, number>;
  attempts: Record<number, string>;
  count: number;
}

export function shuffle<T>(source: T[]): T[] {
  const items = [...source];
  for (let i = items.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    const current = items[i],
      other = items[j];
    if (current !== undefined && other !== undefined) {
      items[i] = other;
      items[j] = current;
    }
  }
  return items;
}
function prompts(ids: number[], mode: Phase) {
  return ids.map((id) => ({ id, mode }));
}
function groups(ids: number[]) {
  const items: Prompt[] = [];
  for (let i = 0; i < ids.length; i += 7) {
    const group = ids.slice(i, i + 7);
    items.push(...prompts(group, '跟写'), ...prompts(group, '拼写'));
  }
  return items;
}
function plan(ids: number[], review: boolean): Round[] {
  if (!ids.length) return [];
  return [
    review ? prompts(shuffle(ids), '自测') : groups(ids),
    prompts(shuffle(ids), '听写'),
    prompts(shuffle(ids), '默写'),
  ].map((items) => ({ items, retry: false }));
}
export function begin(queue: VocabWordBrief[]): Progress {
  const fresh = queue.filter((w) => w.kind === 'new').map((w) => w.word_id);
  const review = queue.filter((w) => w.kind !== 'new').map((w) => w.word_id);
  return {
    mastered: [],
    rounds: [...plan(fresh, false), ...plan(review, true)],
    wrong: [],
    errors: {},
    elapsed: {},
    attempts: {},
    count: 0,
  };
}

export function advance(
  state: Progress,
  attempt: Try,
  attemptId: string,
  mastered = false,
): Progress {
  const [round, ...rest] = state.rounds;
  if (!round) return state;
  const [prompt, ...remaining] = round.items;
  if (!prompt) return state;
  const id = prompt.id;
  const errors = {
    ...state.errors,
    [id]: (state.errors[id] ?? 0) + Math.max(attempt.gaveUp ? 1 : 0, attempt.mistakes),
  };
  const elapsed = { ...state.elapsed, [id]: (state.elapsed[id] ?? 0) + attempt.ms };
  let wrong = state.wrong;
  if (attempt.mistakes || attempt.gaveUp) wrong = Array.from(new Set([...wrong, id]));
  let rounds = [{ ...round, items: remaining }, ...rest];
  if (mastered) {
    wrong = wrong.filter((n) => n !== id);
    rounds = rounds.map((r) => ({ ...r, items: r.items.filter((p) => p.id !== id) }));
  }
  if (!rounds[0]?.items.length) {
    rounds.shift();
    if (wrong.length) rounds.unshift({ items: groups(shuffle(wrong)), retry: true });
    wrong = [];
  }
  return {
    mastered: mastered ? [...state.mastered, id] : state.mastered,
    rounds: rounds.filter((r) => r.items.length),
    wrong,
    errors,
    elapsed,
    attempts: { ...state.attempts, [id]: state.attempts[id] ?? attemptId },
    count: state.count + 1,
  };
}

const scheduler = new FSRS({
  request_retention: 0.9,
  maximum_interval: 36500,
  enable_fuzz: false,
  enable_short_term: true,
  w: [
    0.212, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796, 1.4835,
    0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.1542,
  ],
  learning_steps: ['1m', '10m'],
  relearning_steps: ['10m'],
});
function grade(errors: number) {
  return errors === 0
    ? Rating.Easy
    : errors <= 3
      ? Rating.Good
      : errors <= 6
        ? Rating.Hard
        : Rating.Again;
}
export function nextMinutes(study: VocabStudy, id: number, errors: number, now = new Date()) {
  const history = study.memory?.filter((event) => event.word_id === id) ?? [];
  let card = createEmptyCard(history[0]?.at_ms ?? now);
  for (const event of history)
    card = scheduler.next(card, new Date(event.at_ms), grade(event.mistakes)).card;
  const next = scheduler.next(card, now, grade(errors)).card;
  return Math.max(1, Math.round((next.due.getTime() - now.getTime()) / 60000));
}

function snapshot(value: unknown): value is Progress {
  return (
    typeof value === 'object' &&
    value !== null &&
    'rounds' in value &&
    Array.isArray(value.rounds) &&
    'mastered' in value &&
    Array.isArray(value.mastered) &&
    'wrong' in value &&
    Array.isArray(value.wrong) &&
    'attempts' in value &&
    'errors' in value &&
    'elapsed' in value &&
    'count' in value &&
    typeof value.count === 'number'
  );
}
export function resume(study: VocabStudy, key: string): Progress {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(key) ?? 'null');
    const ids = new Set(study.queue.map((w) => w.word_id));
    if (
      snapshot(saved) &&
      saved.rounds.every(
        (r) => r.items.length && r.items.every((p) => ids.has(p.id) && phases.includes(p.mode)),
      ) &&
      study.queue.every(
        (w) =>
          saved.attempts[w.word_id] ||
          saved.rounds.some((r) => r.items.some((p) => p.id === w.word_id)),
      )
    )
      return saved;
  } catch {
    /* A damaged snapshot cannot replace the server task. */
  }
  return begin(study.queue);
}

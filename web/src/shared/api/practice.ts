import type { Schema } from './types';
import { http } from './http';

export type PracticeSession = Schema<'PracticeSessionView'>;
export type PracticeTurn = Schema<'TurnView'>;
export type PracticeStart = Schema<'StartSession'>;
export type PracticePlayed = Schema<'Played'>;
export type PracticeAttempt = Schema<'AttemptView'>;
export type PracticeReview = Schema<'ReviewView'>;
export type Suggestion = Schema<'Suggestion'>;

const sessionPath = (id: string) => `/practice/sessions/${encodeURIComponent(id)}`;
export const practiceKey = (id: string) => ['practice', id] as const;

export function fetchSuggestions() {
  return http.get<Suggestion[]>('/practice/scenarios/suggestions');
}

export function startPractice(input: PracticeStart, signal: AbortSignal) {
  // Generation and illustration are synchronous; the backend allows 200 seconds.
  return http.post<PracticeSession>('/practice/sessions', input, { timeout: 210_000, signal });
}

export function fetchPractice(id: string, signal?: AbortSignal) {
  return http.get<PracticeSession>(sessionPath(id), { signal });
}

export function answerPractice(id: string, turn: number, choice: number) {
  return http.post<PracticeAttempt>(`${sessionPath(id)}/turns/${turn}/attempts`, { choice });
}

export function hintPractice(id: string, turn: number) {
  return http.post<PracticePlayed>(`${sessionPath(id)}/turns/${turn}/hint`);
}

export function revealPractice(id: string, turn: number) {
  return http.post<PracticePlayed>(`${sessionPath(id)}/turns/${turn}/reveal`);
}

export function abandonPractice(id: string) {
  return http.post<PracticeSession>(`${sessionPath(id)}/abandon`);
}

export function reviewPractice(id: string, signal?: AbortSignal) {
  return http.get<PracticeReview>(`${sessionPath(id)}/review`, { signal });
}

/** Accept only the immutable media paths this backend issues. */
export function mediaPath(value: string | null | undefined): string | undefined {
  return value && /^\/media\/(images|audio)\/[a-f0-9]{64}$/.test(value) ? value : undefined;
}

export function fetchHistory(page: number, signal?: AbortSignal) {
  return http.get<Schema<'HistoryItem'>[]>('/practice/history/' + page, { signal });
}

import type { PageResponse, Schema } from './types';
import { http } from './http';

// The vocabulary study. Shapes come from the interface document, named here;
// nothing is described in this file.

export type VocabStudy = Schema<'VocabStudyView'>;
export type VocabTask = Schema<'VocabTaskView'>;
/** A word on its own, as it is asked after its sentence. */
export type VocabWord = Schema<'VocabWordView'>;
/** A word in the queue of a task. */
export type VocabWordBrief = Schema<'VocabWordBrief'>;
/** How the first try of a word went in the task it was tried in. */
export type VocabFirstTry = Schema<'VocabFirstTry'>;
export type VocabResult = Schema<'VocabResultView'>;
export type VocabResultRequest = Schema<'VocabResultRequest'>;
/** A dictionary as it is shown; what the one asking keeps about it, when they have it. */
export type VocabDictionary = Schema<'VocabDictionaryView'>;
export type VocabMine = Schema<'VocabMine'>;
export type VocabDictionaries = Schema<'VocabDictionariesView'>;
/** A word of a dictionary's list. */
export type VocabWordList = Schema<'VocabWordListView'>;
export type VocabCreateDictionary = Schema<'VocabCreateDictionary'>;
/** What came of a list that was made into a dictionary. */
export type VocabCreateDictionaryView = Schema<'VocabCreateDictionaryView'>;
export type VocabAddMine = Schema<'VocabAddMine'>;
export type VocabPatchMine = Schema<'VocabPatchMine'>;
/** What was added up in a day, in a set, or over everything: the same five numbers. */
export type VocabTotals = Schema<'VocabTotals'>;
export type VocabDialogue = Schema<'VocabDialogue'>;
/** Everything the home page shows of the study. */
export type VocabOverview = Schema<'VocabOverviewView'>;
export type VocabStats = Schema<'VocabStatsView'>;
/** How far one dictionary of mine has got. */
export type VocabDictionaryProgress = Schema<'VocabDictionaryProgress'>;
/** One day of the calendar: what was done in it, under every dictionary together. */
export type VocabDay = Schema<'VocabDayView'>;
/** What one dictionary added up to on one day. */
export type VocabDayRow = Schema<'VocabDayRow'>;

/**
 * Today's task that is not finished — made now, when there was none — with
 * the words of it that are still to be passed. The server supplies dictionary examples and the learning history.
 *
 * Refused with 409 when there is no dictionary to study, or nothing left to
 * study in it today.
 */
export function fetchStudy(signal?: AbortSignal) {
  return http.get<VocabStudy>('/vocab/study', { signal, params: { smart: true, review: false } });
}
export function fetchReview(signal?: AbortSignal) {
  return http.get<VocabStudy>('/vocab/study', { signal, params: { smart: true, review: true } });
}

/** Tells how a word of the task went. The server decides whether it was passed, and answers with how the task stands. */
export function postResult(taskId: string, body: VocabResultRequest) {
  return http.post<VocabResult>(`/vocab/tasks/${encodeURIComponent(taskId)}/results`, body);
}

/** A word on its own: asked for again while its sentence is still being written. */
export function fetchWord(wordId: number, signal?: AbortSignal) {
  return http.get<VocabWord>(`/vocab/words/${wordId}`, { signal });
}

/** The catalogue — the built-in dictionaries — and my dictionaries, each of the built-in ones saying whether it is mine. */
export function fetchDictionaries(signal?: AbortSignal) {
  return http.get<VocabDictionaries>('/vocab/dictionaries', { signal });
}

/** One page of a dictionary's words, in the order they are learned. Built-in dictionaries and my own; anybody else's are not found. */
export function fetchDictionaryWords(
  id: string,
  page: number,
  pageSize: number,
  signal?: AbortSignal,
) {
  return http.get<PageResponse<VocabWordList>>(
    `/vocab/dictionaries/${encodeURIComponent(id)}/words`,
    { params: { page, page_size: pageSize }, signal },
  );
}

/** Puts a dictionary among my dictionaries. The first of them is the one studied; the ones after do not take its place. */
export function addToMine(id: string, perDay?: number) {
  const body: VocabAddMine = perDay === undefined ? {} : { per_day: perDay };
  return http.post<VocabDictionary>(`/vocab/dictionaries/${encodeURIComponent(id)}/mine`, body);
}

/** Changes what I keep about a dictionary of mine: how many new words a day, or which dictionary is the one studied. What is left out stays as it is. */
export function patchMine(id: string, changes: VocabPatchMine) {
  return http.patch<VocabDictionary>(`/vocab/dictionaries/${encodeURIComponent(id)}/mine`, changes);
}

/** Takes a dictionary out of my dictionaries. What was studied in it is kept. One I made myself exists nowhere else, and is gone. */
export function removeFromMine(id: string) {
  return http.delete<null>(`/vocab/dictionaries/${encodeURIComponent(id)}/mine`);
}

/** Makes a dictionary of my own from a list of words. It is among my dictionaries from then on. */
export function createDictionary(input: VocabCreateDictionary) {
  return http.post<VocabCreateDictionaryView>('/vocab/dictionaries', input);
}

/** Deletes a dictionary of my own, and nobody can delete one of the built-in ones. What was studied in it is kept. */
export function deleteDictionary(id: string) {
  return http.delete<null>(`/vocab/dictionaries/${encodeURIComponent(id)}`);
}

/**
 * What the home page shows: the current dictionary, the set of today that is
 * not finished (none is made here), what is due, and what was added up today
 * and altogether.
 */
export function fetchVocabOverview(signal?: AbortSignal) {
  return http.get<VocabOverview>('/vocab/overview', { signal, params: { smart: true } });
}

/** What was added up today and altogether, how far each dictionary of mine has got, and the dialogues practised. */
export function fetchVocabStats(signal?: AbortSignal) {
  return http.get<VocabStats>('/vocab/stats', { signal });
}

/**
 * The days from `from` to `to` — both `YYYY-MM-DD`, both counted, 366 days
 * apart at most — on which a word was passed. A day without one is left out.
 */
export function fetchVocabDays(from: string, to: string, signal?: AbortSignal) {
  return http.get<VocabDay[]>('/vocab/stats/days', { params: { from, to }, signal });
}

/** What each dictionary added up to on one day, `YYYY-MM-DD`. Nothing was done that day: an empty list. */
export function fetchVocabDay(date: string, signal?: AbortSignal) {
  return http.get<VocabDayRow[]>(`/vocab/stats/days/${date}`, { signal });
}

export function syncStudyTime(task: string, word_id: number, ms_spent: number) {
  return http.post<Schema<'Elapsed'>>('/vocab/tasks/' + task + '/elapsed', { word_id, ms_spent });
}

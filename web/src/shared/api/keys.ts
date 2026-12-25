/**
 * The keys that what the backend answered is kept under (`useQuery`), apart
 * from the requests that ask for it.
 *
 * A key is shared wherever the same answer is shown — the roles on the page of
 * users and on the page of roles — so that a change to the roles is seen on
 * both: to invalidate a key is to ask every page that shows it again.
 */
export const USERS_KEY = ['users'] as const;
export const ROLES_KEY = ['roles'] as const;
export const PERMISSIONS_KEY = ['permissions'] as const;
/** Who is signed in right now; asked for again whenever a session is ended. */
export const SESSIONS_KEY = ['sessions'] as const;
export const LOGIN_LOGS_KEY = ['login-logs'] as const;
export const OPERATION_LOGS_KEY = ['operation-logs'] as const;
/**
 * Today's task as the study page finds it. Opening the page may make a task,
 * and the page then walks through what it was answered: so the answer is not
 * asked for again while the page is open.
 */
export const VOCAB_STUDY_KEY = ['vocab', 'study'] as const;
/** The catalogue and my dictionaries, asked for again after any change to either. */
export const VOCAB_DICTIONARIES_KEY = ['vocab', 'dictionaries'] as const;
/** One page of one dictionary's word list. */
export const vocabWordsKey = (dictionaryId: string, page: number, pageSize: number) =>
  ['vocab', 'dictionary', dictionaryId, 'words', page, pageSize] as const;
/** A word on its own, asked after its sentence while the sentence is still being written. */
export const vocabWordKey = (wordId: number) => ['vocab', 'word', wordId] as const;
/**
 * What the home page shows of the study. Asked for again after anything was
 * studied — which the study page says of by invalidating the key as it is left —
 * and after any dictionary was added, removed or changed.
 */
export const VOCAB_OVERVIEW_KEY = ['vocab', 'overview'] as const;
/** What was added up today and altogether. */
export const VOCAB_STATS_KEY = ['vocab', 'stats'] as const;
/** The days of one month that had study, by the month's first and last day. */
export const vocabDaysKey = (from: string, to: string) =>
  ['vocab', 'stats', 'days', from, to] as const;
/** What each dictionary added up to on one day. */
export const vocabDayKey = (date: string) => ['vocab', 'stats', 'day', date] as const;

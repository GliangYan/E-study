import type {
  VocabDay,
  VocabDayRow,
  VocabDialogue,
  VocabDictionaries,
  VocabDictionary,
  VocabMine,
  VocabOverview,
  VocabResult,
  VocabStats,
  VocabStudy,
  VocabTask,
  VocabTotals,
  VocabWord,
  VocabWordBrief,
  VocabWordList,
} from '@/shared/api/vocab';
import type { PageResponse } from '@/shared/api/types';

/** A word in the queue of a task, as the study page is answered. */
export function vocabWord(overrides: Partial<VocabWordBrief> = {}): VocabWordBrief {
  return {
    word_id: 11,
    headword: 'cancel',
    definition: null,
    forms: [],
    exam_tags: '',
    frequency_rank: null,
    phonetic: 'ˈkæns(ə)l',
    meaning: [{ pos: 'vt.', zh: '取消' }],
    sentence_en: 'The customer called to cancel the order.',
    sentence_zh: '顾客打电话来取消了订单。',
    kind: 'new',
    ...overrides,
  };
}

/** The other two words of the task the tests study. */
export const RECORD: VocabWordBrief = vocabWord({
  word_id: 12,
  headword: 'record',
  phonetic: 'ˈrekɔːd',
  meaning: [{ pos: 'n.', zh: '记录' }],
  sentence_en: 'Keep a record of what you spend.',
  sentence_zh: '把你的花销记下来。',
});

export const BRIGHT: VocabWordBrief = vocabWord({
  word_id: 13,
  headword: 'bright',
  phonetic: 'braɪt',
  meaning: [{ pos: 'adj.', zh: '明亮的' }],
  sentence_en: 'The room is bright in the morning.',
  sentence_zh: '这个房间早上很明亮。',
});

/** A word on its own, as its page is asked after its sentence. */
export function vocabWordDetail(overrides: Partial<VocabWord> = {}): VocabWord {
  return {
    word_id: 11,
    headword: 'cancel',
    phonetic: 'ˈkæns(ə)l',
    meaning: [{ pos: 'vt.', zh: '取消' }],
    definition: null,
    sentence_en: 'The customer called to cancel the order.',
    sentence_zh: '顾客打电话来取消了订单。',
    ...overrides,
  };
}

/** A task of three new words, nothing done yet. */
export function vocabTask(overrides: Partial<VocabTask> = {}): VocabTask {
  return {
    id: 'task-1',
    dictionary_id: '3',
    dictionary_name: '大学英语四级',
    date: '2026-12-12',
    new_total: 3,
    new_done: 0,
    review_total: 0,
    review_done: 0,
    done: 0,
    remaining: 3,
    wrong: 0,
    study_ms: 0,
    finished: false,
    ...overrides,
  };
}

/** What opening the study page is answered: the task, its three words, and — unless said otherwise — no word typed before. */
export function vocabStudy(overrides: Partial<VocabStudy> = {}): VocabStudy {
  return {
    task: vocabTask(),
    queue: [vocabWord(), RECORD, BRIGHT],
    tried: [],
    ...overrides,
  };
}

/** The server's answer to one result: the word passed, and is due tomorrow. */
export function vocabResult(overrides: Partial<VocabResult> = {}): VocabResult {
  return {
    task: vocabTask({ new_done: 1, done: 1, remaining: 2 }),
    passed: true,
    quality: 5,
    due_date: '2026-12-13',
    ...overrides,
  };
}

/** A dictionary as the catalogue and my dictionaries are answered; not mine unless `mine` says so. */
export function vocabDictionary(overrides: Partial<VocabDictionary> = {}): VocabDictionary {
  return {
    id: 'dic-cet4',
    name: '大学英语四级',
    description: '大学英语四级考试大纲里的词',
    category: '大学',
    word_count: 3849,
    source: 'ecdict',
    mine: null,
    ...overrides,
  };
}

/** What I keep about a dictionary of mine. */
export function vocabMine(overrides: Partial<VocabMine> = {}): VocabMine {
  return { per_day: 20, learned: 0, is_current: false, ...overrides };
}

/** `dictionary` as one of mine, with `mine` kept about it. */
export function ofMine(
  dictionary: VocabDictionary,
  mine: Partial<VocabMine> = {},
): VocabDictionary {
  return { ...dictionary, mine: vocabMine(mine) };
}

const builtIn = (
  id: string,
  name: string,
  description: string,
  category: string,
  wordCount: number,
): VocabDictionary => vocabDictionary({ id, name, description, category, word_count: wordCount });

export const ZHONGKAO = builtIn('dic-zk', '中考词汇', '初中英语要掌握的词', '中学', 1603);
export const GAOKAO = builtIn('dic-gk', '高考词汇', '高中英语要掌握的词', '中学', 3677);
export const CET4 = builtIn('dic-cet4', '大学英语四级', '大学英语四级考试大纲里的词', '大学', 3849);
export const CET6 = builtIn('dic-cet6', '大学英语六级', '大学英语六级考试大纲里的词', '大学', 5407);
export const KAOYAN = builtIn('dic-ky', '考研英语', '考研英语大纲里的词', '考研', 4801);
export const TOEFL = builtIn('dic-toefl', '托福词汇', '托福考试里常见的词', '出国考试', 6974);
export const IELTS = builtIn('dic-ielts', '雅思词汇', '雅思考试里常见的词', '出国考试', 5040);
export const GRE = builtIn('dic-gre', 'GRE 词汇', 'GRE 考试的核心词，难词较多', '出国考试', 7504);
export const OXFORD = builtIn(
  'dic-oxford',
  '牛津 3000 核心词',
  '牛津 3000：英语里最该先学会的词',
  '常用',
  3461,
);

/** The nine built-in dictionaries, in the order the catalogue answers them. */
export const CATALOGUE: VocabDictionary[] = [
  ZHONGKAO,
  GAOKAO,
  CET4,
  CET6,
  KAOYAN,
  TOEFL,
  IELTS,
  GRE,
  OXFORD,
];

/** A dictionary I made myself: it is in my dictionaries alone, never in the catalogue. */
export const MY_OWN: VocabDictionary = ofMine(
  vocabDictionary({
    id: 'dic-own',
    name: '我自己整理的词',
    description: '从一本书里抄的',
    category: '',
    word_count: 12,
    source: 'custom',
  }),
  { per_day: 5, learned: 3 },
);

/** What the catalogue is answered with. */
export function vocabDictionaries(
  builtin: VocabDictionary[] = CATALOGUE,
  mine: VocabDictionary[] = [],
): VocabDictionaries {
  return { builtin, mine };
}

/** A word of a dictionary's list, in the order it is learned. */
export function vocabWordList(overrides: Partial<VocabWordList> = {}): VocabWordList {
  return {
    word_id: 11,
    headword: 'cancel',
    phonetic: 'ˈkæns(ə)l',
    meaning: [{ pos: 'vt.', zh: '取消' }],
    position: 1,
    ...overrides,
  };
}

/** One page of a word list: `count` words from `first`, numbered from there. */
export function wordsFrom(
  first: number,
  count: number,
  total: number,
  page = 1,
): PageResponse<VocabWordList> {
  return {
    items: Array.from({ length: count }, (_, at) =>
      vocabWordList({ word_id: first + at, headword: `word${first + at}`, position: first + at }),
    ),
    page,
    page_size: 20,
    total,
  };
}

/** What was added up in a day, in a task, or over everything: the same five numbers. */
export function vocabTotals(overrides: Partial<VocabTotals> = {}): VocabTotals {
  return {
    new_count: 0,
    review_count: 0,
    study_ms: 0,
    words_done: 0,
    wrong_count: 0,
    ...overrides,
  };
}

/** The dialogues practised: today's, and altogether. */
export function vocabDialogue(overrides: Partial<VocabDialogue> = {}): VocabDialogue {
  return { completed_today: 0, completed_total: 0, daily_goal: 1, ...overrides };
}

/** The current dictionary among mine, forty of its words learnt. */
export const CURRENT: VocabDictionary = ofMine(CET4, { is_current: true, learned: 40 });

/** Three hours and twelve minutes, as the pages add time up. */
export const LONG_MS = 3 * 3_600_000 + 12 * 60_000;

/** What the home page is answered: nothing was studied today, and the current dictionary has words left. */
export function vocabOverview(overrides: Partial<VocabOverview> = {}): VocabOverview {
  return {
    current: CURRENT,
    task: null,
    sets_finished_today: 0,
    today_for_current: vocabTotals(),
    per_day: 20,
    new_words_left: CET4.word_count - 40,
    due_review_count: 0,
    unpassed_today: 0,
    today: vocabTotals(),
    total: vocabTotals({ study_ms: LONG_MS, words_done: 86 }),
    total_days: 4,
    words_learned: 86,
    mine: [CURRENT],
    dialogue: vocabDialogue({ completed_total: 6 }),
    ...overrides,
  };
}

/** What the page of statistics is answered. */
export function vocabStats(overrides: Partial<VocabStats> = {}): VocabStats {
  return {
    today: vocabTotals({ study_ms: 12 * 60_000 }),
    total: vocabTotals({ study_ms: LONG_MS }),
    total_days: 4,
    words_learned: 86,
    dialogue: vocabDialogue({ completed_today: 1, completed_total: 6 }),
    dictionaries: [
      {
        dictionary_id: CET4.id,
        dictionary_name: CET4.name,
        word_count: CET4.word_count,
        learned: 40,
        due_today: 12,
      },
    ],
    ...overrides,
  };
}

/** One day of the calendar: what was done in it. */
export function vocabDay(date: string, overrides: Partial<VocabDay> = {}): VocabDay {
  return {
    date,
    new_count: 0,
    review_count: 0,
    study_ms: 0,
    words_done: 0,
    wrong_count: 0,
    ...overrides,
  };
}

/** What one dictionary added up to on one day. */
export function vocabDayRow(overrides: Partial<VocabDayRow> = {}): VocabDayRow {
  return {
    dictionary_id: CET4.id,
    dictionary_name: CET4.name,
    new_count: 0,
    review_count: 0,
    study_ms: 0,
    words_done: 0,
    wrong_count: 0,
    ...overrides,
  };
}

import type { VocabResultRequest, VocabStudy, VocabWordBrief } from '@/shared/api/vocab';
import { read, write } from './storage';

const terms: [string, string, string, string, string, string][] = [
  ['cancel', 'ˈkænsəl', 'v.', '取消', 'Could I cancel my booking?', '我可以取消预订吗？'],
  ['book', 'bʊk', 'v.', '预订', 'I will book a table for two.', '我会预订一张双人桌。'],
  ['menu', 'ˈmenjuː', 'n.', '菜单', 'Could I see the menu, please?', '请给我看一下菜单好吗？'],
  ['order', 'ˈɔːrdər', 'v.', '点餐', 'Are you ready to order?', '您准备好点餐了吗？'],
  ['serve', 'sɜːrv', 'v.', '供应', 'Do you serve breakfast?', '你们供应早餐吗？'],
  ['recommend', 'ˌrekəˈmend', 'v.', '推荐', 'What would you recommend?', '您会推荐什么？'],
  ['bill', 'bɪl', 'n.', '账单', 'Could we have the bill, please?', '麻烦结一下账好吗？'],
  ['arrive', 'əˈraɪv', 'v.', '到达', 'We arrived at the hotel at noon.', '我们中午到了酒店。'],
  ['guest', 'ɡest', 'n.', '客人', 'Each guest gets a key.', '每位客人都会拿到一把钥匙。'],
  ['quiet', 'ˈkwaɪət', 'adj.', '安静的', 'Is there a quiet room available?', '还有安静的房间吗？'],
  ['floor', 'flɔːr', 'n.', '楼层', 'Which floor is the gym on?', '健身房在几楼？'],
  ['lobby', 'ˈlɑːbi', 'n.', '大堂', 'We can meet in the lobby.', '我们可以在大堂见面。'],
  ['leave', 'liːv', 'v.', '留下', 'May I leave my bag here?', '我能把包放在这里吗？'],
  [
    'receipt',
    'rɪˈsiːt',
    'n.',
    '收据',
    'Could you email me the receipt?',
    '能把收据发到我的邮箱吗？',
  ],
];
const words: VocabWordBrief[] = terms.map(
  ([headword, phonetic, pos, zh, sentence_en, sentence_zh], i) => ({
    word_id: i + 1,
    headword,
    phonetic,
    meaning: [{ pos, zh }],
    sentence_en,
    sentence_zh,
    kind: 'new',
    forms: [],
    exam_tags: '',
  }),
);
type Event = {
  word_id: number;
  attempt: string;
  at_ms: number;
  mistakes: number;
  due: number;
  task: string;
};
export const memory = () => read<Event[]>('words', []);
export function vocab(path: string, review: boolean, body: Partial<VocabResultRequest>) {
  const log = memory();
  if (path.endsWith('/results')) {
    if (!body.attempt_id || !body.word_id || body.wrong_count === undefined)
      throw Error('缺少本次练习记录。');
    if (!log.some((e) => e.attempt === body.attempt_id)) {
      const now = Date.now();
      log.push({
        word_id: body.word_id,
        attempt: body.attempt_id,
        task: path.split('/')[3] ?? '',
        at_ms: now,
        mistakes: body.wrong_count,
        due: now + (body.fsrs_minutes ?? 10) * 60000,
      });
      write('words', log.slice(-1000));
      const group = read('round', 0);
      if (new Set(log.filter((e) => e.task === 'group-' + group).map((e) => e.word_id)).size === 7)
        write('round', group + 1);
    }
    return { passed: !body.wrong_count };
  }
  if (path.endsWith('/elapsed')) return { ok: true };
  if (path.includes('/words/'))
    return words.find((w) => w.word_id === Number(path.split('/').at(-1)));
  if (path.includes('/dictionaries/'))
    return {
      items: words.map((w, i) => ({ ...w, position: i + 1 })),
      page: 1,
      total: words.length,
    };
  const round = read('round', 0);
  const offset = (round % 2) * 7;
  const due = words.filter(
    (w) => (log.findLast((e) => e.word_id === w.word_id)?.due ?? Infinity) <= Date.now(),
  );
  const queue = review
    ? (due.length ? due : words.slice(0, 7)).map((w) => ({ ...w, kind: 'review' }))
    : words.slice(offset, offset + 7);
  const count = queue.length;
  const study: VocabStudy = {
    memory: log,
    queue,
    tried: [],
    task: {
      id: review ? 'review-' + log.length : 'group-' + round,
      dictionary_id: 'demo',
      dictionary_name: review
        ? due.length
          ? '到期复习'
          : '餐厅英语 · 体验复习'
        : offset
          ? '酒店英语'
          : '餐厅英语',
      date: new Date().toLocaleDateString(),
      new_total: review ? 0 : count,
      new_done: 0,
      review_total: review ? count : 0,
      review_done: 0,
      done: 0,
      remaining: count,
      wrong: 0,
      study_ms: 0,
      finished: false,
    },
  };
  return study;
}

import {
  defaults,
  type Settings,
  type Exercise,
  type Result,
  type Book,
} from '@/pages/compiler/types';
import { newId } from '@/shared/id';
import { read, write } from './storage';

type Lesson = {
  word: string;
  zh: string;
  sentence: string;
  solution: string;
  translation: string;
  point: string;
  hints: [string, string, string];
  choices?: string[];
  wrong?: string;
  requirements?: string[];
  alternatives?: string[];
};
const lessons: Record<Settings['mode'], Lesson[]> = {
  debug: [
    {
      word: 'cancel',
      zh: '取消',
      sentence: 'She decided to cancelled the reservation.',
      wrong: 'cancelled',
      solution: 'She decided to cancel the reservation.',
      translation: '她决定取消预订。',
      point: '不定式',
      hints: [
        '过去时已经由 decided 表达。',
        'decide 后面接 to do，留意 to 后面的动词。',
        '把 cancelled 改成原形 cancel。',
      ],
    },
    {
      word: 'serve',
      zh: '供应',
      sentence: 'This restaurant serve breakfast until ten.',
      wrong: 'serve',
      solution: 'This restaurant serves breakfast until ten.',
      translation: '这家餐厅供应早餐到十点。',
      point: '主谓一致',
      hints: [
        '这句话描述每天的营业安排。',
        '主语 this restaurant 是第三人称单数。',
        '一般现在时的 serve 需要加 s。',
      ],
    },
    {
      word: 'arrive',
      zh: '到达',
      sentence: 'We arrived to the hotel at noon.',
      wrong: 'to',
      solution: 'We arrived at the hotel at noon.',
      translation: '我们中午到达酒店。',
      point: '介词搭配',
      hints: [
        '动词的过去时已经正确。',
        '到达酒店、车站等具体地点时注意 arrive 的搭配。',
        '具体地点用 arrive at，城市或国家通常用 arrive in。',
      ],
    },
    {
      word: 'order',
      zh: '点餐',
      sentence: 'Did you ordered the soup?',
      wrong: 'ordered',
      solution: 'Did you order the soup?',
      translation: '你点汤了吗？',
      point: '一般过去时疑问句',
      hints: ['看句首的助动词。', 'Did 已经标记过去时。', 'Did 后使用动词原形 order。'],
    },
  ],
  compile: [
    {
      word: 'cancel',
      zh: '取消',
      sentence: 'Could I ___ my reservation?',
      solution: 'Could I cancel my reservation?',
      translation: '我可以取消预订吗？',
      choices: ['cancelled', 'cancel', 'cancelling'],
      point: '情态动词',
      hints: ['找出表示请求的情态动词。', 'could 后的动词不需要变形。', '选动词原形 cancel。'],
    },
    {
      word: 'recommend',
      zh: '推荐',
      sentence: 'The chef recommends ___ the soup.',
      solution: 'The chef recommends trying the soup.',
      translation: '厨师推荐尝一尝汤。',
      choices: ['trying', 'try', 'to try'],
      point: '动名词',
      hints: [
        '留意 recommend 后面的动作。',
        '这里使用 recommend doing sth.。',
        'try 的动名词是 trying。',
      ],
    },
    {
      word: 'book',
      zh: '预订',
      sentence: 'I have already ___ a table for two.',
      solution: 'I have already booked a table for two.',
      translation: '我已经预订了双人桌。',
      choices: ['book', 'booking', 'booked'],
      point: '现在完成时',
      hints: [
        '注意 have 和 already。',
        '现在完成时由 have 加过去分词构成。',
        'book 是规则动词，过去分词为 booked。',
      ],
    },
  ],
  refactor: [
    {
      word: 'cancel',
      zh: '取消',
      sentence: 'Cancel my booking.',
      solution: 'Could you please cancel my booking?',
      translation: '能请您取消我的预订吗？',
      point: '礼貌请求',
      hints: [
        '比较命令和请求的语气。',
        '可以用 Could you 开头。',
        '在动词前加 please，句末用问号。',
      ],
    },
    {
      word: 'menu',
      zh: '菜单',
      sentence: 'Give me the menu.',
      solution: 'Could I see the menu, please?',
      translation: '麻烦给我看一下菜单好吗？',
      point: '餐厅口语',
      hints: [
        '把命令换成请求。',
        '从自己的需求出发，用 Could I 开头。',
        '用 see the menu 表达想看菜单。',
      ],
    },
  ],
  unit: [
    {
      word: 'cancel',
      zh: '取消',
      sentence: '',
      solution: 'I cancelled my reservation because I was sick.',
      alternatives: ['I canceled my reservation because I was sick.'],
      translation: '我因为生病取消了预订。',
      point: '过去时和原因状语从句',
      requirements: [
        '按中文组句，以 I 开头，使用一般过去时',
        '用 because 和 sick 解释原因，预订用 my reservation',
      ],
      hints: [
        '先表达“我取消了预订”。',
        '用 I cancelled my reservation 开头。',
        '接上 because I was sick.，美式拼法 canceled 也可以。',
      ],
    },
    {
      word: 'book',
      zh: '预订',
      sentence: '',
      solution: 'I will book a table if you are free.',
      translation: '如果你有空，我会订一张桌子。',
      point: '条件状语从句',
      requirements: ['先用 I will 和 book a table 表达计划', '再用 if 和 free 表达条件'],
      hints: [
        '先写主句，后写条件从句。',
        'will 后用原形，if 从句用一般现在时。',
        '用 if you are free. 结尾。',
      ],
    },
  ],
};
type Run = {
  id: string;
  mode: Settings['mode'];
  indices: number[];
  parent?: string;
  index: number;
  tasks: Exercise[];
  records: Book['records'];
  saved: string;
  end?: string;
};
export const runs = () => read<Run[]>('compiler', []);
function start(mode: Run['mode'], parent?: string, only?: number): Run {
  const indices = only === undefined ? lessons[mode].map((_, i) => i) : [only];
  const tasks = indices.map((i) => {
    const l = lessons[mode][i];
    if (!l) throw Error('练习已更新，请新建练习。');
    const instruction = {
      debug: '修正一处语法错误，保留原意。可直接提交原句查看诊断。',
      compile: '选择或输入合适的词形，替换 ___ 后提交完整句子。',
      refactor: '点击 Refactor 对比原句和礼貌请求，查看语气变化。',
      unit: l.translation,
    }[mode];
    return {
      id: newId(),
      mode,
      instruction,
      word: l.word,
      meanings: [{ zh: l.zh, pos: '' }],
      sentence: l.sentence,
      choices: l.choices,
      requirements: l.requirements,
      points: [l.point],
      hints: [],
      revealed: false,
      done: false,
      first: null,
      attempts: 0,
    };
  });
  return {
    mode,
    parent,
    indices,
    index: 0,
    id: newId(),
    saved: new Date().toISOString(),
    tasks,
    records: [],
  };
}
function diagnose(l: Lesson, answer: string, mode: Run['mode']): Result {
  const text = answer.trim().replace(/\s+/g, ' ');
  const ok = [l.solution, ...(l.alternatives ?? [])].includes(text);
  const base = { source: 'local' as const };
  if (mode === 'refactor' && text === l.sentence)
    return {
      ...base,
      status: 'passed',
      feedback: '对比两句话的开头和句末标点。',
      rewrite: l.solution,
      changes: [
        {
          before: text,
          after: l.solution,
          grammar: false,
          meaning: l.translation,
          scene: '向餐厅工作人员提出请求',
          reason: l.hints.join(''),
        },
      ],
    };
  if (ok)
    return {
      ...base,
      status: 'passed',
      feedback: l.translation + ' ' + l.hints[1],
      checks: [
        { name: l.point, passed: true },
        { name: '完整句子', passed: true },
      ],
    };
  const wrong = l.wrong ?? l.choices?.find((c) => l.sentence.replace('___', c) === text) ?? '___';
  const at = answer.indexOf(wrong);
  const known = (text === l.sentence || text === l.sentence.replace('___', wrong)) && at >= 0;
  if (known)
    return {
      ...base,
      status: 'failed',
      feedback: l.point + ' · ' + l.hints[0],
      diagnostics: [
        {
          code: 'GRAMMAR',
          message: l.hints[1],
          original: wrong,
          start: at,
          end: at + wrong.length,
          point: l.point,
        },
      ],
    };
  if (mode === 'unit') {
    const checks = [
      { name: '目标词', passed: new RegExp('\\b' + l.word + '[a-z]*\\b', 'i').test(text) },
      {
        name: l.word === 'book' ? 'if 条件' : 'because 原因',
        passed: (l.word === 'book' ? /\bif\b/i : /\bbecause\b/i).test(text),
      },
    ];
    if (checks.some((c) => !c.passed))
      return {
        ...base,
        status: 'failed',
        feedback: '还缺少题目要求的词，请核对下方检查项。',
        checks,
      };
  }
  return {
    ...base,
    status: 'needs_review',
    feedback:
      '体验版只能核对预置句型。请检查拼写和标点，或查看提示与参考答案。其他表达留待复核，不记错。',
  };
}
function closed(t?: Exercise) {
  return !!t && (t.done || t.revealed || t.outcome === 'skipped');
}
function status(r: Run) {
  return r.end ?? (closed(r.tasks[r.index]) ? 'awaiting_next_action' : 'awaiting_answer');
}
type Request = { action?: string; settings?: Settings; attempt_id?: string; answer?: string };
export function compiler(path: string, body: Request): Book {
  const [, , , id, cmd] = path.split('/');
  const list = runs();
  let run = id ? list.find((r) => r.id === id) : list[0];
  if (body.settings) run = start(body.settings.mode);
  if (!run) run = start('debug');
  if (cmd === 'branches') {
    const attempt = run.records.find((a) => a.attempt_id === body.attempt_id);
    const at = run.tasks.findIndex((t) => t.id === attempt?.id);
    if (at >= 0) run = start(run.mode, run.id, run.indices[at]);
  }
  const a = body.action;
  if (a && !run.end) {
    const t = run.tasks[run.index];
    const lesson = lessons[run.mode][run.indices[run.index] ?? -1];
    if (!t || !lesson) throw Error('练习已更新，请新建练习。');
    if (a === 'cancel' || a === 'finish') run.end = a === 'cancel' ? 'cancelled' : 'completed';
    else if (a === 'next' && closed(t) && run.index + 1 < run.tasks.length) run.index++;
    else if (!closed(t)) {
      const hint = lesson.hints[t.hints.length];
      if (a === 'hint' && hint) t.hints.push(hint);
      if (a === 'skip') t.outcome = 'skipped';
      if (a === 'reveal') {
        t.revealed = true;
        t.outcome = 'revealed';
      }
      if (a === 'submit' && body.answer) {
        const result = diagnose(lesson, body.answer, run.mode);
        t.attempts++;
        if (result.status !== 'needs_review') {
          t.done = result.status === 'passed';
          t.first ??= t.done;
          t.outcome = t.done
            ? t.hints.length
              ? 'assisted'
              : t.first
                ? 'independent'
                : 'corrected'
            : 'failed';
        }
        run.records.unshift({ id: t.id, answer: body.answer, result, attempt_id: newId() });
        run.records = run.records.slice(0, 50);
      }
      if (t.revealed || t.done)
        Object.assign(t, {
          solution: lesson.solution,
          translation: lesson.translation,
          explanation: lesson.hints.join(''),
        });
    }
    run.saved = new Date().toISOString();
  }
  const history = [run, ...list.filter((r) => r.id !== run.id)].slice(0, 20);
  write('compiler', history);
  const current = run.tasks[run.index];
  if (!current) throw Error('请新建练习。');
  const settings = { ...defaults, mode: run.mode };
  const allowed = closed(current)
    ? run.index + 1 < run.tasks.length
      ? ['next']
      : []
    : ['skip', 'submit', 'hint', 'reveal'];
  const correct = run.tasks.filter((t) => t.done).length;
  const node = run.end
    ? 'session_summary'
    : closed(current)
      ? 'await_next_action'
      : 'await_user_answer';
  return {
    session: run.id,
    settings,
    preferred: 'cet4',
    tasks: run.tasks,
    records: run.records,
    notice: '在线体验 · 预置练习在浏览器内判定，切换模式会新建练习。历史记录仅保存在本机。',
    summary: {
      count: run.tasks.filter(closed).length,
      first: run.tasks.filter((t) => t.first).length,
      independent: run.tasks.filter((t) => t.outcome === 'independent').length,
    },
    history: history.map((r) => ({
      id: r.id,
      parent: r.parent,
      status: status(r),
      settings: { ...defaults, mode: r.mode },
      date: new Date(r.saved).toLocaleDateString(),
      done: r.tasks.filter(closed).length,
      total: r.tasks.length,
    })),
    workflow: {
      status: status(run),
      wait: run.end
        ? undefined
        : {
            index: run.index,
            attempts: current.attempts,
            allowed,
            difficulty: settings.difficulty,
            outcome: current.outcome ?? '',
          },
      node,
      interrupt_id: newId(),
      saved: run.saved,
      calls: 0,
      input: 0,
      output: 0,
      events: [node],
      parent: run.parent,
      recoverable: false,
      summary: {
        correct,
        total: run.tasks.length,
        errors: run.tasks.filter((t) => t.first === false).length,
      },
    },
  };
}

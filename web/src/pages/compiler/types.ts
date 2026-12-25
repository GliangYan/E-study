import { session as auth } from '@/shared/api/session';
import { newId } from '@/shared/id';
import { http, API_PREFIX } from '@/shared/api/http';
import type { Schema } from '@/shared/api/types';
export const modes = {
  compile: 'Compile',
  debug: 'Debug',
  refactor: 'Refactor',
  unit: 'Unit Test',
};
export const levels = { cet4: 'CET-4', cet6: 'CET-6', personal: 'Personal' };
export const sources = {
  random: '随机选词',
  today: '今日已学',
  weak: '薄弱词',
  wrong: '历史错词',
  personal: '自建词典',
  due: '到期复习',
};
export const difficulties = { easy: 'Easy', normal: 'Normal', hard: 'Hard' };
export type Settings = {
  mode: keyof typeof modes;
  level: keyof typeof levels;
  difficulty: keyof typeof difficulties;
  source: keyof typeof sources;
  target: string;
};
export const defaults: Settings = {
  mode: 'compile',
  level: 'cet4',
  difficulty: 'normal',
  source: 'random',
  target: '',
};
export type Diagnostic = {
  code: string;
  message: string;
  hint?: string;
  point?: string;
  original: string;
  start?: number;
  end?: number;
};
export type Result = {
  status: 'passed' | 'failed' | 'needs_review';
  source: 'local' | 'model' | 'cache';
  feedback: string;
  checks?: { name: string; passed: boolean; reason?: string; point?: string; hint?: string }[];
  diagnostics?: Diagnostic[];
  rewrite?: string;
  changes?: {
    before: string;
    after: string;
    reason: string;
    grammar: boolean;
    meaning: string;
    scene: string;
  }[];
};
export type Exercise = {
  mode: Settings['mode'];
  id: string;
  instruction: string;
  sentence: string;
  choices?: string[];
  requirements?: string[];
  word?: string;
  hints: string[];
  revealed: boolean;
  done: boolean;
  first: boolean | null;
  attempts: number;
  outcome?: string;
  points?: string[];
  phonetic?: string;
  meanings?: { zh: string; pos: string }[];
  example?: string;
  solution?: string;
  translation?: string;
  explanation?: string;
  offline?: boolean;
};
export type Workflow = {
  status: string;
  wait?: {
    index: number;
    difficulty: Settings['difficulty'];
    allowed: string[];
    attempts: number;
    outcome: string;
    suggested?: Settings['difficulty'];
  };
  node: string;
  interrupt_id: string;
  saved?: string;
  calls: number;
  input: number;
  output: number;
  events: string[];
  parent?: string;
  recoverable: boolean;
  summary: { correct: number; total: number; errors: number };
};
export type Book = {
  workflow?: Workflow;

  session?: string;
  preferred: string;
  settings?: Settings;
  tasks: Exercise[];
  history: {
    id: string;
    settings: Settings;
    date: string;
    status?: string;
    parent?: string;
    done: number;
    total: number;
  }[];
  records: { attempt_id: string; id: string; answer: string; result: Result }[];
  summary: {
    count?: number;
    first?: number;
    independent?: number;
    points?: Record<string, [number, number]>;
  };
  notice: string;
};
export type Command =
  | Schema<'CompilerCommand'>
  | { action: 'branch'; session: string; attempt_id: string; request_id: string }
  | {
      action: 'skip' | 'next' | 'cancel' | 'recover' | 'finish' | 'change_difficulty';
      session: string;
      difficulty?: Settings['difficulty'];
    };
const root = '/compiler/sessions';
export function send(command: Command, flow?: Workflow) {
  const config = { timeout: 165000 };
  if (command.action === 'open')
    return http.get<Book>(command.session ? root + '/' + command.session : root);
  if (command.action === 'start')
    return http.post<Book>(
      root,
      { request_id: command.request_id, settings: command.settings },
      config,
    );
  if (command.action === 'branch')
    return http.post<Book>(
      root + '/' + command.session + '/branches',
      { request_id: command.request_id, attempt_id: command.attempt_id },
      config,
    );
  if (!flow) return http.post<Book>('/compiler', command, config);
  return http.post<Book>(
    root + '/' + command.session + '/resume',
    {
      request_id: command.action === 'submit' ? command.request_id : newId(),
      interrupt_id: flow.interrupt_id,
      action: command.action,
      ...(command.action === 'submit' ? { answer: command.answer, style: command.style } : {}),
      ...(command.action === 'change_difficulty' ? { difficulty: command.difficulty } : {}),
    },
    config,
  );
}
// Bearer headers stay out of URLs. The normal HTTP response is authoritative even if SSE disconnects.
export async function watch(id: string, signal: AbortSignal, onEvents: (e: string[]) => void) {
  const token = auth.current();
  if (!token) return;
  const response = await fetch(API_PREFIX + root + '/' + id + '/events', {
    headers: { Authorization: 'Bearer ' + token },
    signal,
  });
  if (!response.ok || !response.body) return;
  const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
  let buffer = '';
  while (!signal.aborted) {
    const { value, done } = await reader.read();
    if (done) break;
    buffer += value;
    const lines = buffer.split('\n');
    buffer = lines.pop() ?? '';
    for (const line of lines) {
      if (!line.startsWith('data:')) continue;
      const data: unknown = JSON.parse(line.slice(5));
      if (data && typeof data === 'object' && 'events' in data && Array.isArray(data.events))
        onEvents(data.events.filter((v: unknown): v is string => typeof v === 'string'));
    }
  }
}
export function position(answer: string, d: Diagnostic) {
  if (
    d.start === undefined ||
    d.end === undefined ||
    d.start < 0 ||
    d.end <= d.start ||
    answer.slice(d.start, d.end) !== d.original
  )
    return undefined;
  const lines = answer.slice(0, d.start).split('\n');
  return { line: lines.length, column: (lines.at(-1)?.length ?? 0) + 1 };
}
export function recommendation(summary: Book['summary'], difficulty: Settings['difficulty']) {
  if ((summary.count ?? 0) < 5) return undefined;
  if (summary.independent === 5 && difficulty !== 'hard')
    return difficulty === 'easy' ? 'normal' : 'hard';
  if ((summary.independent ?? 0) <= 1 && difficulty !== 'easy')
    return difficulty === 'hard' ? 'normal' : 'easy';
  return undefined;
}

export function isKey<T extends object>(obj: T, v: unknown): v is keyof T {
  return typeof v === 'string' && Object.hasOwn(obj, v);
}
export function validSettings(v: unknown): v is Settings {
  return (
    !!v &&
    typeof v === 'object' &&
    'level' in v &&
    isKey(levels, v.level) &&
    'difficulty' in v &&
    isKey(difficulties, v.difficulty) &&
    'mode' in v &&
    isKey(modes, v.mode) &&
    'source' in v &&
    isKey(sources, v.source) &&
    'target' in v &&
    typeof v.target === 'string'
  );
}
export const labels: Record<string, string> = {
  awaiting_answer: '等待作答',
  awaiting_next_action: '本题已结束',
  completed: '本组已结束',
  cancelled: '已放弃',
  running: '处理中',
  failed: '等待恢复',
  independent: '独立通过',
  corrected: '修改后通过',
  assisted: '提示后通过',
  revealed: '已看答案',
  skipped: '已跳过',
  needs_review: '待复核',
};

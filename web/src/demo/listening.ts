// Only the static demo imports solutions. The self-hosted client receives a redacted prompt.
import config from '../../../contracts/listening.json';
import type { Card, Home, Listening, Move } from '@/shared/api/listening';
import type { Schema } from '@/shared/api/types';
import { newId } from '@/shared/id';
import { read, write } from './storage';

type Stage = { field: Schema<'ListeningField'>; line: Schema<'ListeningLine'> };
type Script = { card: Card; stages: Stage[] };
type Game = Script & { session: Listening };
const scripts: Script[] = config.flatMap(({ fields, levels, ...scene }) =>
  levels.map(({ level, steps }) => {
    const stages = steps.map((line) => {
      const field = fields.find((f) => f.id === line.id);
      if (!field || !line.audio || !field.options.some((o) => o.id === line.correct))
        throw Error('听力资源不完整');
      return { field, line };
    });
    return { card: { scene, level, total: steps.length }, stages };
  }),
);
function prompt(stages: Stage[], at: number) {
  const step = stages[at];
  if (!step) throw Error('原练习资源不可用，请重新开始。');
  return { field: step.field, audio: step.line.audio };
}
function summary({ session: s }: Game) {
  const correct = s.answers.filter((a) => a.points);
  const first = correct.filter((a) => !a.slow && !a.replays).length;
  const { id, card, done, score, maximum, review_of, time } = s;
  return {
    id,
    card,
    done,
    score,
    maximum,
    review_of,
    time,
    first,
    assisted: correct.length - first,
    mistakes: s.answers.filter((a) => !a.points).map((a) => a.label),
  };
}
// The offline demo has no model. Pick independent recordings, keeping tea and its ice request together.
function sample<T>(items: T[]): T {
  const value = items[Math.floor(Math.random() * items.length)];
  if (!value) throw Error('听力资源不完整');
  return value;
}
function randomOrder(previous?: Game): Script {
  const template = sample(scripts);
  const beverage = sample(scripts);
  const stages = template.stages.map(({ field }) => {
    const variants = field.id === 'ice' || field.id === 'drink' ? [beverage] : scripts;
    const choices = variants.flatMap((s) => s.stages.filter((a) => a.field.id === field.id));
    const last = previous?.stages.find((a) => a.field.id === field.id);
    const other = choices.filter((a) => a.line.audio !== last?.line.audio);
    const { line } = sample(other.length ? other : choices);
    const options = field.options.slice();
    const offset = Math.floor(Math.random() * options.length);
    options.push(...options.splice(0, offset));
    return { field: { ...field, options }, line };
  });
  return { card: { ...template.card, level: '混合' }, stages };
}
type Body = Partial<Move & Schema<'ListeningStart'>>;
function execute(path: string, b: Body) {
  const games = read<Game[]>('listening', []);
  if (path === '/listening') return { records: games.map(summary) } satisfies Home;
  const id = path.split('/')[3];
  if (!id) {
    const source = games.find((g) => g.session.id === b.review_of && g.session.done);
    const script =
      path === '/listening/generate'
        ? randomOrder(games.find((g) => !g.session.review_of))
        : source;
    if (!script) throw Error('找不到该场景');
    const stages = source
      ? source.stages.filter((_, i) => source.session.answers[i]?.points === 0)
      : script.stages;
    const card = { ...script.card, total: stages.length };
    const session: Listening = {
      id: newId(),
      card,
      prompt: prompt(stages, 0),
      revision: 0,
      answered: false,
      heard: false,
      done: false,
      answers: [],
      score: 0,
      maximum: card.total * 10,
      review_of: b.review_of,
      time: new Date().toISOString(),
    };
    write('listening', [{ card, stages, session }, ...games]);
    return session;
  }
  const game = games.find((g) => g.session.id === id);
  if (!game) throw Error('找不到本机记录，请返回听力首页。');
  const { session: s, stages } = game;
  const step = stages[s.answers.length];
  if (
    s.done ||
    s.revision !== b.revision ||
    s.prompt.field.id !== b.step ||
    s.answers.some((a) => a.request_id === b.request_id)
  )
    return s;
  if (b.action === 'heard') s.heard = true;
  else if (b.action === 'answer' && s.heard && !s.answered && step && b.request_id) {
    const { field, line } = step;
    const choice = field.options.find((o) => o.id === b.choice),
      expected = field.options.find((o) => o.id === line.correct);
    if (!choice || !expected) throw Error('无效选项');
    const points = choice === expected ? 10 : 0;
    s.answers.push({
      line,
      points,
      choice: choice.id,
      request_id: b.request_id,
      label: field.label,
      selected: choice.text,
      expected: expected.text,
      replays: b.replays ?? 0,
      slow: !!b.slow,
    });
    s.score += points;
    s.answered = true;
    s.revision++;
  } else if (b.action === 'next' && s.answered) {
    if (step) {
      s.prompt = prompt(stages, s.answers.length);
      s.answered = false;
      s.heard = false;
    } else {
      s.done = true;
    }
    s.revision++;
  } else return s;
  s.time = new Date().toISOString();
  write('listening', [game, ...games.filter((g) => g !== game)]);
  return s;
}
export function listening(path: string, b: Body) {
  const run = () => execute(path, b);
  return navigator.locks ? navigator.locks.request('estudy.demo.listening', run) : run();
}

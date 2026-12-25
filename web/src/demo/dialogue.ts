import type { PracticeSession, PracticeTurn } from '@/shared/api/practice';
import { newId } from '@/shared/id';
import { shuffle } from '@/pages/vocab/smartFlow';
import restaurant from '../../../contracts/ai/scripted/01-restaurant.json';
import hotel from '../../../contracts/ai/scripted/02-hotel.json';
import interview from '../../../contracts/ai/scripted/03-interview.json';
import meeting from '../../../contracts/ai/scripted/04-meeting.json';
import { read, write } from './storage';

const scripts = [restaurant, hotel, interview, meeting];
type Game = { session: PracticeSession; turns: PracticeTurn[]; finished?: string };
export const games = () => read<Game[]>('games', []);
function open(topic?: string): Game {
  const script =
    scripts.find((s) => s.scenario.title_zh === topic) ?? shuffle(scripts)[0] ?? restaurant;
  const turns = script.turns.map((t, i) => ({
    turn_no: i + 1,
    other_line: t.other_line,
    other_line_zh: t.other_line_zh,
    options: shuffle(t.options),
    attempts: [],
  }));
  const scenario = {
    ...script.scenario,
    other_gender:
      script.scenario.other_gender === 'female' ? ('female' as const) : ('male' as const),
  };
  return {
    turns,
    session: {
      id: newId(),
      scenario,
      status: 'active',
      source: topic ? 'given' : 'random',
      topic: scenario.title_zh,
      difficulty: 'B1',
      turn_count: turns.length,
      current_turn: 1,
      demo: true,
      score: 0,
    },
  };
}
function view(t?: PracticeTurn) {
  if (!t || t.result) return t;
  return { ...t, options: t.options.map((o) => ({ text: o.text })) };
}
export function dialogue(path: string, body: { topic?: string; choice?: number }) {
  const [, , section, id, , n, action] = path.split('/');
  const list = games();
  if (section === 'scenarios') return scripts.map(({ scenario }) => ({ title: scenario.title_zh }));
  if (section === 'history') {
    const offset = (Number(id) - 1) * 20;
    return list
      .filter((g) => g.finished)
      .slice(offset, offset + 21)
      .map(({ session: s, finished }) => ({
        id: s.id,
        finished,
        title: s.topic,
        completed: s.status === 'completed',
        score: s.score,
        turns: s.turn_count,
        difficulty: s.difficulty,
      }));
  }
  const game = id ? list.find((g) => g.session.id === id) : open(body.topic);
  if (!game) throw Error('这段练习没有保存在当前浏览器中，请返回选择场景。');
  const { session: s, turns } = game;
  if (!id) {
    list.unshift(game);
    write('games', list.slice(0, 40));
  }
  if (path.endsWith('/review') && s.status !== 'active') return { session: s, turns };
  const turn = turns[s.current_turn - 1];
  const script = scripts.find((a) => a.scenario.title_zh === s.topic)?.turns[s.current_turn - 1];
  if (path.endsWith('/abandon')) {
    s.status = 'abandoned';
    game.finished = new Date().toLocaleDateString();
    write('games', list);
    return s;
  }
  if (!action) return { ...s, turn: s.status === 'active' ? view(turn) : null };
  if (!turn || !script || s.status !== 'active' || Number(n) !== s.current_turn)
    throw Error('本轮已结束，请刷新页面。');
  const selected = body.choice === undefined ? undefined : turn.options[body.choice];
  if (action === 'hint') turn.hint = script.hint;
  if (selected && body.choice !== undefined && !turn.attempts.includes(body.choice))
    turn.attempts.push(body.choice);
  if (selected?.correct || turn.attempts.length === 3 || action === 'reveal') {
    const points = Math.max(
      0,
      (selected?.correct ? ([0, 10, 6, 3][turn.attempts.length] ?? 0) : 0) - (turn.hint ? 2 : 0),
    );
    turn.result = {
      expressions: script.expressions,
      points,
      hint_used: !!turn.hint,
      solved_on_try: selected?.correct ? turn.attempts.length : null,
    };
    s.score += points;
    if (s.current_turn < turns.length) s.current_turn++;
    else {
      s.status = 'completed';
      game.finished = new Date().toLocaleDateString();
      const ratio = s.score / (turns.length * 10);
      s.summary = {
        max_score: turns.length * 10,
        score: s.score,
        first_try_turns: turns.filter((t) => t.result?.solved_on_try === 1).length,
        hints_used: turns.filter((t) => t.hint).length,
        rating:
          ratio >= 0.9 ? '出色' : ratio >= 0.7 ? '良好' : ratio >= 0.5 ? '继续加油' : '再试一次',
      };
    }
  }
  write('games', list);
  return {
    session: { ...s, turn: s.status === 'active' ? view(turns[s.current_turn - 1]) : null },
    turn: view(turn),
    ...(selected ? { correct: selected.correct, why: selected.why } : {}),
  };
}

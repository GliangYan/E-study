import { useEffect, useRef, useState } from 'react';
import { Link } from 'react-router';
import type { VocabWordBrief } from '@/shared/api/vocab';
import { useAccount, type Answer, type Listening } from '@/shared/api/listening';
import { asset, read } from './progress';

export function Notes({ answer: a, source }: { answer: Answer; source: string }) {
  const { phrase, meaning, tip, line, translation } = a.line;
  const key = 'estudy.words.' + useAccount() + '.favorites';
  const exists = (list: VocabWordBrief[]) =>
    list.some((w) => w.headword.toLowerCase() === phrase.toLowerCase());
  const [saved, setSaved] = useState(() => exists(read(key, [])));
  const [error, setError] = useState(false);
  function save() {
    const list = read<VocabWordBrief[]>(key, []);
    const word: VocabWordBrief = {
      word_id: Math.min(0, ...list.map((w) => w.word_id)) - 1,
      kind: 'review',
      headword: phrase,
      phonetic: '',
      forms: [],
      exam_tags: '情景听力',
      meaning: [{ pos: '', zh: meaning + '（情景听力 · ' + source + '）' }],
    };
    try {
      if (!exists(list)) localStorage.setItem(key, JSON.stringify([word, ...list]));
      setSaved(true);
      setError(false);
    } catch {
      setError(true);
    }
  }
  return (
    <div className="ls-notes">
      <p lang="en">{line}</p>
      <p>{translation}</p>
      <strong lang="en">{phrase}</strong> · {meaning}
      <p>{tip}</p>
      <button type="button" onClick={save} disabled={saved}>
        {saved ? '已收藏' : '收藏短语'}
      </button>
      {error && '本机存储不可用，请重试'}
    </div>
  );
}
export function Review({
  s,
  begin,
  busy,
}: {
  s: Listening;
  begin: (review?: string) => void;
  busy: boolean;
}) {
  const { scene, level, total } = s.card;
  const mistakes = s.answers.filter((a) => !a.points);
  const player = useRef<HTMLAudioElement | null>(null);
  const [failed, setFailed] = useState('');
  const [playing, setPlaying] = useState('');
  useEffect(() => {
    const stop = () => player.current?.pause();
    const hide = () => {
      if (document.hidden) stop();
    };
    document.addEventListener('visibilitychange', hide);
    window.addEventListener('pagehide', stop);
    return () => {
      stop();
      document.removeEventListener('visibilitychange', hide);
      window.removeEventListener('pagehide', stop);
    };
  }, []);
  function replay(src: string) {
    player.current?.pause();
    setFailed('');
    setPlaying('');
    const el = new Audio(asset(src));
    player.current = el;
    el.onplaying = () => {
      if (player.current === el && !document.hidden) setPlaying(src);
      else el.pause();
    };
    el.onpause = el.onended = () => {
      if (player.current === el) setPlaying('');
    };
    void el.play().catch(() => {
      if (player.current === el) setFailed(src);
    });
  }
  return (
    <section className="ls-review">
      <Link to="/listening">← 返回听力</Link>
      <p>
        {scene.title} · {level} {s.review_of ? '· 错项复习' : ''}
      </p>
      <h1>
        本局得分 {s.score} / {s.maximum} 分
      </h1>
      <p>
        {mistakes.length ? '录对 ' + (total - mistakes.length) + ' / ' + total + ' 项' : '全部录对'}
        {s.review_of && ' · 复习成绩单独记录'}
      </p>
      <table>
        <thead>
          <tr>
            <th>项目</th>
            <th>{scene.brief ? '正确信息' : scene.speaker + '要求'}</th>
            <th>我的记录</th>
            <th>得分</th>
          </tr>
        </thead>
        <tbody>
          {s.answers.map((a) => (
            <tr key={a.line.id}>
              <th>{a.label}</th>
              <td>{a.expected}</td>
              <td className={a.points ? 'ls-right' : 'ls-wrong'}>
                {a.points ? '✓' : '✕'} {a.selected}
              </td>
              <td>{a.points}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="ls-row">
        {mistakes.length > 0 && (
          <button type="button" className="primary" disabled={busy} onClick={() => begin(s.id)}>
            只练听错的项目
          </button>
        )}
        <button type="button" disabled={busy} onClick={() => begin()}>
          {busy ? '正在准备…' : '同一角色，再练一局'}
        </button>
      </div>
      <h2>逐项复盘</h2>
      {s.answers.map((a) => (
        <details key={a.line.id} open={!a.points}>
          <summary>
            {a.label} · {a.points ? '✓ 正确' : '✕ 错误'} · 重听 {a.replays} 次
            {a.slow ? ' · 使用慢速' : ''}
          </summary>
          <button type="button" onClick={() => replay(a.line.audio)}>
            {failed === a.line.audio
              ? '原音不可用，重试'
              : playing === a.line.audio
                ? '播放中'
                : '回放原音'}
          </button>
          <Notes answer={a} source={scene.title + ' · ' + level} />
        </details>
      ))}
    </section>
  );
}

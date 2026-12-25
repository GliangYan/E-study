import { useQueryClient, type QueryClient } from '@tanstack/react-query';
import { VOCAB_STATS_KEY, VOCAB_OVERVIEW_KEY } from '@/shared/api/keys';
import { durationOf } from '@/shared/duration';
import { Button, Modal, Progress } from 'antd';
import { useCallback, useEffect, useMemo, useRef, useState, type ComponentType } from 'react';
import { Link } from 'react-router';
import { Can } from '@/auth/Can';
import { useAuthStore } from '@/auth/store';
import {
  syncStudyTime,
  postResult,
  type VocabStudy,
  type VocabWordBrief,
} from '@/shared/api/vocab';
import { newId } from '@/shared/id';
import { useBrowserSpeech } from '@/shared/speech/useBrowserSpeech';
import { DictionaryWordsModal } from './DictionaryWordsModal';
import { Meanings } from './Meanings';
import { SpeechSettings } from './SpeechSettings';
import { createSounds } from './sounds';
import type { StudyWordProps } from './StudyPage';
import {
  advance,
  resume,
  shuffle,
  nextMinutes,
  phases,
  type Phase,
  type Progress as Session,
} from './smartFlow';
import type { Try } from './setKeys';

function read(key: string) {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}
function save(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* The active session still works without storage. */
  }
}
function remember(key: string): VocabWordBrief[] {
  try {
    const items: unknown = JSON.parse(read(key) ?? '[]');
    return Array.isArray(items)
      ? items.filter(
          (item: unknown): item is VocabWordBrief =>
            !!item &&
            typeof item === 'object' &&
            'word_id' in item &&
            typeof item.word_id === 'number' &&
            'headword' in item &&
            typeof item.headword === 'string' &&
            'meaning' in item &&
            Array.isArray(item.meaning),
        )
      : [];
  } catch {
    return [];
  }
}
function back() {
  document.getElementById('study-field')?.focus();
}
function refreshTotals(cache: QueryClient) {
  for (const queryKey of [VOCAB_STATS_KEY, VOCAB_OVERVIEW_KEY])
    void cache.invalidateQueries({ queryKey });
}

function Commit({ first, state, storage }: { first: VocabStudy; state: Session; storage: string }) {
  const cache = useQueryClient();
  const [saved, setSaved] = useState(0);
  const [retry, setRetry] = useState({ from: 0 });
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let active = true;
    const startAt = retry.from;
    async function send() {
      for (const [i, word] of first.queue.entries()) {
        if (i < startAt) continue;
        const id = word.word_id;
        const attempt = state.attempts[id];
        if (!attempt) throw Error('缺少学习记录');
        const errors = state.errors[id] ?? 0;
        await postResult(first.task.id, {
          attempt_id: attempt,
          word_id: id,
          wrong_count: Math.min(errors, 255),
          ms_spent: state.elapsed[id] ?? 0,
          gave_up: false,
          fsrs_minutes: state.mastered.includes(id) ? 52560000 : nextMinutes(first, id, errors),
        });
        if (!active) return;
        setSaved(i + 1);
      }
      refreshTotals(cache);
      save(storage, 'null');
    }
    void send().catch(() => {
      if (active) setFailed(true);
    });
    return () => {
      active = false;
    };
  }, [cache, first, state, retry, storage]);
  const missed = first.queue.filter((w) => state.errors[w.word_id]);
  if (saved < first.queue.length)
    return (
      <section className="study-summary">
        <h1>
          保存学习记录 · {saved} / {first.queue.length}
        </h1>
        {failed && (
          <Button
            onClick={() => {
              setFailed(false);
              setRetry({ from: saved });
            }}
          >
            重试保存
          </Button>
        )}
      </section>
    );
  return (
    <section className="study-summary">
      <h1>本组完成</h1>
      <p>
        练习 {state.count} 次 · 一次无误 {first.queue.length - missed.length} 词 · 错词{' '}
        {missed.length} 个
      </p>
      {missed.map((w) => (
        <p key={w.word_id}>
          <strong>{w.headword}</strong> · 错 {state.errors[w.word_id]} 次
        </p>
      ))}
      <div className="study-summary-actions">
        <Link className="study-button secondary" to="/home">
          回到首页
        </Link>
        <button
          type="button"
          className="study-button primary"
          onClick={() => window.location.reload()}
        >
          再学一组
        </button>
      </div>
    </section>
  );
}

function Identify({
  word,
  queue,
  finish,
}: {
  word: VocabWordBrief;
  queue: VocabWordBrief[];
  finish: (attempt: Try) => void;
}) {
  const [options] = useState(() =>
    shuffle([
      word,
      ...shuffle(queue.filter((w) => w.word_id !== word.word_id && w.meaning.length)).slice(0, 3),
    ]),
  );
  const [start] = useState(Date.now);
  const [result, setResult] = useState<boolean | null>(null);
  function answer(correct: boolean) {
    finish({
      passed: correct,
      gaveUp: !correct,
      mistakes: correct ? 0 : 1,
      ms: Date.now() - start,
    });
  }
  return (
    <section className="study-entry">
      <h1 className="identify-word" lang="en">
        {word.headword}
      </h1>
      {result === null ? (
        <>
          <p>选择正确释义，或直接判断是否认识。</p>
          {options.length > 1 && word.meaning.length > 0 && (
            <div className="smart-options">
              {options.map((option) => (
                <button
                  key={option.word_id}
                  type="button"
                  onClick={() => setResult(option.word_id === word.word_id)}
                >
                  <Meanings meaning={option.meaning} />
                </button>
              ))}
            </div>
          )}
          <div className="study-actions">
            <Button onClick={() => setResult(true)}>认识</Button>
            <Button onClick={() => setResult(false)}>不认识</Button>
          </div>
        </>
      ) : (
        <>
          <p>{result ? '核对释义' : '已记入错词'}</p>
          <Meanings meaning={word.meaning} />
          <Button onClick={() => answer(result)}>下一词</Button>
        </>
      )}
    </section>
  );
}
export function SmartSession({
  first,
  Word,
}: {
  first: VocabStudy;
  Word: ComponentType<StudyWordProps>;
}) {
  const cache = useQueryClient();
  const [timeError, setTimeError] = useState(false);
  const spent = useRef<() => number>(() => 0);
  const account = useAuthStore((s) => s.user?.id);
  const prefix = 'estudy.words.' + account + '.';
  const storage = prefix + first.task.id;
  const [state, setState] = useState(() => resume(first, storage));
  const [mode, setMode] = useState<Phase | null>(null);
  const [list, setList] = useState('');
  const [favorites, setFavorites] = useState(() => remember(prefix + 'favorites'));
  const [wrong, setWrong] = useState(() => remember(prefix + 'wrong'));
  const [chain, setChain] = useState(() => read('estudy.chain') !== 'off');
  const [scale, setScale] = useState(() => Number(read('estudy.study.fontSize')) || 100);
  const [practice, setPractice] = useState<VocabWordBrief[]>([]);
  const [practiceIndex, setPracticeIndex] = useState(0);
  const pending = useRef<Try | null>(null);
  const sounds = useMemo(() => createSounds(), []);
  const speech = useBrowserSpeech(true);
  const round = state.rounds[0];
  const prompt = round?.items[0];
  const word = practice[practiceIndex] ?? first.queue.find((w) => w.word_id === prompt?.id);
  const current = mode ?? prompt?.mode ?? '跟写';
  const review = practice.length > 0;
  const words = list === '收藏' ? favorites : list === '错词本' ? wrong : first.queue;
  const direct = useCallback((attempt: Try) => {
    pending.current = attempt;
  }, []);
  const { speak, stop } = speech;
  useEffect(() => {
    if (current === '自测' && word) speak(word.headword);
    return stop;
  }, [current, word, speak, stop]);
  const itemKey = word ? [word.word_id, state.count, practiceIndex, review, current].join('-') : '';
  useEffect(() => {
    if (!itemKey) return undefined;
    pending.current = null;
    let elapsed = 0;
    let since = document.hidden ? null : Date.now();
    const track = () => {
      if (since !== null) elapsed += Math.max(0, Date.now() - since);
      since = document.hidden ? null : Date.now();
    };
    spent.current = () => elapsed + (since === null ? 0 : Math.max(0, Date.now() - since));
    document.addEventListener('visibilitychange', track);
    return () => document.removeEventListener('visibilitychange', track);
  }, [itemKey]);
  if (!word || !prompt || !round) return <Commit state={state} storage={storage} first={first} />;
  const favorite = favorites.some((w) => w.word_id === word.word_id);
  function next(attempt: Try | null, mastered = false) {
    if (!attempt || !word) return;
    pending.current = null;
    if (attempt.mistakes || attempt.gaveUp) {
      const items = [word, ...wrong.filter((w) => w.word_id !== word.word_id)];
      save(prefix + 'wrong', JSON.stringify(items));
      setWrong(items);
    }
    if (review) {
      if (practiceIndex + 1 === practice.length) {
        setPractice([]);
        setPracticeIndex(0);
        setMode(null);
      } else setPracticeIndex((i) => i + 1);
      return;
    }
    const updated = advance(state, { ...attempt, ms: spent.current() }, newId(), mastered);
    // The final commit still owns the single FSRS event. Replays send the same cumulative time.
    const elapsed = updated.elapsed[word.word_id] ?? 0;
    if (elapsed > 0)
      void syncStudyTime(first.task.id, word.word_id, elapsed)
        .then(() => {
          refreshTotals(cache);
          return undefined;
        })
        .catch(() => setTimeError(true));

    save(storage, JSON.stringify(updated));
    setState(updated);
  }

  return (
    <>
      <header className="study-header">
        <h1>
          {first.task.dictionary_name}{' '}
          <span className="study-position">
            {review ? '自由练习' : round.retry ? '错词巩固' : word.kind === 'new' ? '新词' : '复习'}{' '}
            · {current}
          </span>
        </h1>
        <div className="study-numbers">
          <span>
            {review ? practiceIndex + 1 + ' / ' + practice.length : '已练 ' + state.count + ' 次'}
          </span>
          {!review && (
            <span>
              本组用时 {durationOf(Object.values(state.elapsed).reduce((a, b) => a + b, 0))}
            </span>
          )}
          {timeError && <output>时长同步延迟，完成本组后补记</output>}
          <span>本词错误 {state.errors[word.word_id] ?? 0} 次</span>
          <Button type="link" onClick={() => setList('今日单词预览')}>
            今日单词预览
          </Button>
          <Button type="link" onClick={() => setList('错词本')}>
            错词本 {wrong.length}
          </Button>
          <Button type="link" onClick={() => setList('收藏')}>
            收藏 {favorites.length}
          </Button>
        </div>
      </header>
      <div className="smart-path">
        {review
          ? '自由练习不改变复习计划'
          : round.retry
            ? '错词重新跟写、拼写，全部答对后继续'
            : word.kind === 'new'
              ? '每 7 词跟写 → 拼写 → 整组听写 → 默写'
              : '自测 → 听写 → 默写'}
      </div>
      <Progress
        percent={Math.floor(
          100 *
            (review
              ? practiceIndex / practice.length
              : state.count / (state.count + state.rounds.reduce((n, r) => n + r.items.length, 0))),
        )}
        showInfo={false}
        size="small"
      />
      {current === '自测' ? (
        <Identify
          key={itemKey}
          word={word}
          queue={review ? practice : first.queue}
          finish={(a) => next(a)}
        />
      ) : (
        <Word
          key={itemKey}
          word={word}
          scale={scale}
          mode={current}
          chain={chain}
          dictation={current !== '跟写'}
          second={round.retry}
          speech={speech}
          sounds={sounds}
          onEnded={direct}
          onNext={() => next(pending.current)}
        />
      )}
      <fieldset className="study-tools" aria-label="学习设置">
        <select
          aria-label="练习模式"
          value={mode ?? ''}
          onChange={(e) => {
            pending.current = null;
            const choice = phases.find((p) => p === e.target.value);
            if (!choice) {
              setPractice([]);
              setPracticeIndex(0);
            } else if (!review) {
              setPractice(first.queue);
              setPracticeIndex(0);
            }
            setMode(choice ?? null);
            back();
          }}
        >
          <option value="">智能学习</option>
          {phases.map((p) => (
            <option key={p} value={p}>
              自由练习 · {p}
            </option>
          ))}
        </select>
        <button
          type="button"
          aria-pressed={favorite}
          onClick={() => {
            const items = favorite
              ? favorites.filter((w) => w.word_id !== word.word_id)
              : [word, ...favorites];
            save(prefix + 'favorites', JSON.stringify(items));
            setFavorites(items);
            back();
          }}
        >
          {favorite ? '已收藏' : '收藏单词'}
        </button>
        {review ? (
          <button
            type="button"
            onClick={() => {
              setPractice([]);
              setPracticeIndex(0);
              setMode(null);
            }}
          >
            返回任务
          </button>
        ) : (
          <button
            type="button"
            onClick={() =>
              next({ passed: true, mistakes: 0, gaveUp: false, ms: spent.current() }, true)
            }
          >
            已掌握
          </button>
        )}
        <Can code="vocab:dictionary:view">
          <button type="button" onClick={() => setList('词表')}>
            词表
          </button>
        </Can>
        <SpeechSettings systemOnly speech={speech} word={word.headword} onClosed={back}>
          <label className="study-setting">
            字号{' '}
            <select
              value={scale}
              onChange={(e) => {
                save('estudy.study.fontSize', e.target.value);
                setScale(Number(e.target.value));
              }}
            >
              {[80, 100, 120, 140].map((n) => (
                <option key={n} value={n}>
                  {n}%
                </option>
              ))}
            </select>
          </label>
          <label className="study-setting study-setting-sound">
            <input
              type="checkbox"
              checked={chain}
              onChange={(e) => {
                save('estudy.chain', e.target.checked ? 'on' : 'off');
                setChain(e.target.checked);
              }}
            />
            连读例句
          </label>
        </SpeechSettings>
      </fieldset>
      {list === '词表' ? (
        <DictionaryWordsModal
          dictionary={{ id: first.task.dictionary_id, name: first.task.dictionary_name }}
          onClose={() => {
            setList('');
            back();
          }}
        />
      ) : (
        <Modal
          title={list}
          open={!!list}
          onCancel={() => setList('')}
          afterClose={back}
          footer={null}
        >
          {words.length ? (
            <>
              <Button
                onClick={() => {
                  setPractice(words);
                  setPracticeIndex(0);
                  setMode('跟写');
                  setList('');
                }}
              >
                自由练习这 {words.length} 个词
              </Button>
              <ol className="study-preview">
                {words.map((w) => (
                  <li key={w.word_id}>
                    <strong>{w.headword}</strong>{' '}
                    <button
                      type="button"
                      aria-label={'朗读 ' + w.headword}
                      onClick={() => speech.speak(w.headword, true)}
                    >
                      ▶
                    </button>
                    <Meanings meaning={w.meaning} />
                  </li>
                ))}
              </ol>
            </>
          ) : (
            <p>这里暂时没有单词。</p>
          )}
        </Modal>
      )}
    </>
  );
}

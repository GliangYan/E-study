import { ArrowRightOutlined, SoundOutlined, ReloadOutlined } from '@ant-design/icons';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Link } from 'react-router';
import {
  fetchReview,
  postResult,
  type VocabStudy,
  type VocabResultRequest,
} from '@/shared/api/vocab';
import { isApiError } from '@/shared/api/envelope';
import { VOCAB_OVERVIEW_KEY } from '@/shared/api/keys';
import { useAuthStore } from '@/auth/store';
import { newId } from '@/shared/id';
import { useBrowserSpeech } from '@/shared/speech/useBrowserSpeech';
import { LoadFailure } from '@/shared/ui/LoadFailure';
import { useFollowTyping } from '../useFollowTyping';
import { nextMinutes, shuffle } from '../smartFlow';
import { createSounds } from '../sounds';
import { Desk } from './Desk';
import { fastAndClean, idle, onMistake, react, type Mood } from './reactions';
import './review.css';

interface Word {
  id: number;
  word: string;
  hint: string;
}
const sample: Word[] = [
  'cat 猫',
  'desk 书桌',
  'apple 苹果',
  'mouse 鼠标',
  'orange 橙子',
  'screen 屏幕',
  'coffee 咖啡',
  'keyboard 键盘',
  'quiet 安静的',
  'smile 微笑',
].map((value, i) => ({ id: i, word: value.split(' ')[0] ?? '', hint: value.split(' ')[1] ?? '' }));
const reviewKey = ['vocab', 'review'] as const;
export function ReviewPage() {
  const user = useAuthStore((s) => s.user?.id);
  const query = useQuery({
    queryKey: [...reviewKey, user],
    queryFn: ({ signal }) => fetchReview(signal),
    retry: false,
    staleTime: Infinity,
    gcTime: 0,
  });
  const code = isApiError(query.error) ? query.error.code : '';
  if (query.isPending)
    return (
      <p className="page">
        <output>正在整理复习词…</output>
      </p>
    );
  if (
    query.isError &&
    !['NO_CURRENT_DICTIONARY', 'NO_DUE_REVIEWS', 'NOTHING_TO_STUDY'].includes(code)
  )
    return (
      <div className="page">
        <LoadFailure of={query} />
      </div>
    );
  const data = query.data;
  const valid = data?.memory && data.task.new_total === 0 && data.queue.length > 0;
  const study = valid ? data : undefined;
  const reason =
    code === 'NO_CURRENT_DICTIONARY'
      ? '还没选词典'
      : data && !valid
        ? '当前服务尚未提供独立复习队列'
        : '当前词典暂无到期词';
  return (
    <main className="review-page" lang="zh-Hans">
      <Round
        key={study?.task.id ?? 'sample'}
        study={study}
        reason={reason}
        reload={() => void query.refetch()}
      />
    </main>
  );
}

function Round({
  study,
  reason,
  reload,
}: {
  study: VocabStudy | undefined;
  reason: string;
  reload: () => void;
}) {
  const cache = useQueryClient();
  const [queue, setQueue] = useState<Word[]>(() =>
    study
      ? shuffle(
          study.queue.map((w) => ({
            id: w.word_id,
            word: w.headword,
            hint:
              w.meaning.map((m) => [m.pos, m.zh].join(' ')).join('；') ||
              w.definition ||
              '听发音，拼写单词',
          })),
        )
      : sample,
  );
  const [index, setIndex] = useState(0);
  const [wrong, setWrong] = useState(
    () => new Set(study?.tried.filter((t) => !t.clean).map((t) => t.word_id)),
  );
  const [pose, setPose] = useState(idle);
  const [screen, setScreen] = useState('');
  const [stroke, setStroke] = useState({ letter: '', serial: 0 });
  const [free, setFree] = useState(!study);
  const [round, setRound] = useState(0);
  const [lock, setLock] = useState(false);
  const prior = free ? 0 : (study?.tried.length ?? 0);
  const total = prior + queue.length;
  const word = queue[index];
  const show = useCallback((mood: Mood) => setPose((prev) => react(mood, prev.serial + 1)), []);
  const keypress = useCallback(
    (letter: string) => setStroke((s) => ({ letter, serial: s.serial + 1 })),
    [],
  );
  const next = () => {
    setScreen('');
    setLock(false);
    show('ready');
    setIndex((i) => i + 1);
  };
  const restart = (missed: boolean) => {
    setQueue(shuffle(missed ? queue.filter((w) => wrong.has(w.id)) : queue));
    setWrong(new Set());
    setFree(true);
    setIndex(0);
    setRound((n) => n + 1);
    setScreen('');
    setLock(false);
    show('ready');
  };
  const mistake = () => {
    if (!word) return;
    const ids = new Set(wrong).add(word.id);
    setWrong(ids);
    show(onMistake(ids.size, total));
  };
  const save = async (body: VocabResultRequest) => {
    if (study && !free) {
      await postResult(study.task.id, body);
      void cache.invalidateQueries({ queryKey: VOCAB_OVERVIEW_KEY });
    }
  };
  return (
    <>
      <header className="review-head">
        <div>
          <h1>单词复习</h1>
          <span>{free ? '自由练习 · 不计入学习记录' : study?.task.dictionary_name}</span>
        </div>
        <div className="review-tally">
          <span>
            进度 <b>{Math.min(total, prior + index + Number(lock))}</b> / {total}
          </span>
          <span>
            错词 <b>{wrong.size}</b>
          </span>
        </div>
      </header>
      <progress aria-label="本轮复习进度" value={prior + index + Number(lock)} max={total} />
      <Desk
        pose={word ? pose : react(wrong.size ? 'correct' : 'praise', round)}
        text={word ? screen : 'Done'}
        stroke={stroke}
      />
      {word ? (
        <Exercise
          key={round + '-' + index}
          word={word}
          study={free ? undefined : study}
          show={show}
          next={next}
          mistake={mistake}
          keypress={keypress}
          save={save}
          display={setScreen}
          freeze={() => setLock(true)}
        />
      ) : (
        <section className="review-finish">
          <h2>
            本轮完成 · {total - wrong.size} / {total} 一次拼对
          </h2>
          <div>
            <button type="button" onClick={() => restart(false)}>
              <ReloadOutlined /> 再练本页单词
            </button>
            {queue.some((w) => wrong.has(w.id)) && (
              <button type="button" onClick={() => restart(true)}>
                重练错词
              </button>
            )}
            {study && !free && (
              <button type="button" className="rv-primary" onClick={reload}>
                下一组复习
              </button>
            )}
            <Link to="/home">回到首页</Link>
          </div>
        </section>
      )}
      {!study && (
        <p className="review-foot">
          {reason}，可以先试试这 10 个词。 <Link to="/vocab/dictionaries">去词典库</Link>
        </p>
      )}
    </>
  );
}
interface Props {
  word: Word;
  study: VocabStudy | undefined;
  show: (mood: Mood) => void;
  next: () => void;
  mistake: () => void;
  keypress: (key: string) => void;
  save: (body: VocabResultRequest) => Promise<void>;
  display: (text: string) => void;
  freeze: () => void;
}
function Exercise({ word, study, show, next, mistake, keypress, save, display, freeze }: Props) {
  const input = useRef<HTMLInputElement>(null);
  const [started] = useState(() => performance.now());
  const [missed, setMissed] = useState(false);
  const errors = useRef(0);
  const final = useRef<VocabResultRequest | null>(null);
  const [status, setStatus] = useState<'typing' | 'saving' | 'failed' | 'saved'>('typing');
  const speech = useBrowserSpeech(true);
  const sounds = useMemo(() => createSounds(), []);
  const listen = () => {
    speech.speak(word.word, true);
    input.current?.focus({ preventScroll: true });
  };
  const send = (body: VocabResultRequest) => {
    setStatus('saving');
    void save(body)
      .then(() => setStatus('saved'))
      .catch(() => setStatus('failed'));
  };
  const finish = (skip: boolean) => {
    if (final.current) return;
    if (skip) {
      mistake();
      errors.current = Math.max(3, errors.current);
    }
    const ms = Math.max(0, Math.round(performance.now() - started));
    if (!errors.current) {
      sounds.correct();
      show(fastAndClean(word.word, ms, 0) ? 'praise' : 'correct');
    }
    const body = {
      word_id: word.id,
      wrong_count: Math.min(255, errors.current),
      gave_up: skip,
      attempt_id: newId(),
      ms_spent: ms,
      // Revealing a word calls for the short relearning interval, even on a mature card.
      fsrs_minutes: skip ? 10 : study ? nextMinutes(study, word.id, errors.current) : 1,
    };
    setMissed(errors.current > 0);
    final.current = body;
    freeze();
    send(body);
  };
  const typing = useFollowTyping(word.word, {
    key: keypress,
    wrong: () => {
      errors.current++;
      sounds.wrong();
      mistake();
    },
    complete: () => finish(false),
    giveUp: () => finish(true),
    listen,
    skip: () => {
      if (status === 'saved') next();
    },
  });
  const typed = typing.typed + (typing.slip ?? '');
  useEffect(() => display(typed), [display, typed]);
  useEffect(() => {
    input.current?.focus({ preventScroll: true });
  }, []);
  return (
    <section className="review-exercise">
      <div className="review-hint">
        <h2>{word.hint}</h2>
        <button type="button" onClick={listen} aria-label="播放发音">
          <SoundOutlined />
        </button>
      </div>
      <div className="review-controls">
        <label
          className={'review-field' + (typing.slip ? ' is-wrong' : typing.done ? ' is-done' : '')}
        >
          <input
            {...typing.inputProps}
            className="review-input"
            ref={input}
            aria-label="拼写英文"
            readOnly={typing.done}
          />
          <span aria-hidden="true" lang="en">
            {typing.typed}
            <em>{typing.slip}</em>
            {!typing.done && <i />}
            {Array.from(word.word)
              .slice(Array.from(typed).length)
              .map((c, i) => (
                <span key={i}>{c === ' ' ? ' ' : '_'}</span>
              ))}
          </span>
        </label>
        {status === 'typing' ? (
          <button
            type="button"
            onClick={() => {
              typing.giveUp();
              input.current?.focus();
            }}
          >
            看答案 <kbd>Tab</kbd>
          </button>
        ) : status === 'failed' ? (
          <button
            type="button"
            onClick={() => {
              if (final.current) send(final.current);
            }}
          >
            重试保存
          </button>
        ) : (
          <button
            type="button"
            className="rv-primary"
            disabled={status === 'saving'}
            onClick={next}
          >
            {status === 'saving' ? '保存中' : '下一词'} <ArrowRightOutlined />
          </button>
        )}
      </div>
      <output className="review-help">
        {status === 'failed'
          ? '本词未保存，请重试。'
          : speech.notice ||
            (typing.done
              ? missed
                ? '记住这个拼法，按回车继续'
                : '拼写正确，按回车继续'
              : typing.slip
                ? '这个字母不对，继续输入正确的字母'
                : '看释义拼写英文，按 Ctrl / ⌘ + P 听发音')}
      </output>
    </section>
  );
}

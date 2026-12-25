import { SoundOutlined } from '@ant-design/icons';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Button, Modal } from 'antd';
import { Fragment, useCallback, useEffect, useMemo, useReducer, useRef, useState } from 'react';
import type { CSSProperties, ReactNode } from 'react';
import { Link } from 'react-router';

import {
  fetchStudy,
  postResult,
  type VocabResult,
  type VocabResultRequest,
  type VocabStudy,
  type VocabTask,
  type VocabWordBrief,
} from '@/shared/api/vocab';
import { isApiError } from '@/shared/api/envelope';
import { VOCAB_OVERVIEW_KEY, VOCAB_STUDY_KEY } from '@/shared/api/keys';
import { durationOf } from '@/shared/duration';
import { newId } from '@/shared/id';
import { useBrowserSpeech } from '@/shared/speech/useBrowserSpeech';
import type { BrowserSpeech } from '@/shared/speech/useBrowserSpeech';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { Keycaps } from '@/shared/ui/Keycaps';
import { LoadFailure } from '@/shared/ui/LoadFailure';
import { Can } from '@/auth/Can';
import { DictionaryWordsModal } from './DictionaryWordsModal';
import { WordNotes } from './WordNotes';
import { Meanings } from './Meanings';
import { keysOf, RELEARN, type Try, type Walk } from './setKeys';
import { SpeechSettings } from './SpeechSettings';
import { createSounds } from './sounds';
import type { Sounds } from './sounds';
import { useFollowTyping } from './useFollowTyping';
import type { TypingEvents } from './useFollowTyping';
import { WordExamples } from './WordExamples';
import { SmartSession } from './SmartSession';
import type { Phase } from './smartFlow';
import './vocab.css';

/** A word typed through with this many wrong keys, or more, is not passed. */
const NOT_PASSED_AT = 3;

/** How long a word that was typed through stays before the next one comes. */
const AFTER_PASSED_MS = 600;

/** How long a word that was not got right is shown whole. */
const AFTER_NOT_PASSED_MS = 2000;

type Step =
  | { type: 'gone past' }
  /** The server has the word's result. `first` says it was of the word's first go. */
  | { type: 'settled'; word: number; passed: boolean; first: boolean };

function walk(on: Walk, step: Step): Walk {
  if (step.type === 'gone past') {
    const [next, ...order] = on.order;
    return { ...on, current: next ?? null, order, goneBy: on.goneBy + 1 };
  }
  // Got right — or not got right twice in one group. Its card is due today,
  // and the next task brings it back: nobody is stuck on one word.
  if (step.passed || !step.first) return on;
  return { ...on, order: [...on.order, step.word], second: [...on.second, step.word] };
}

/** The words as the page takes them up: those not tried yet, and the ones on their second go after them. */
function started(first: VocabStudy): Walk {
  const tried = first.queue.filter((word) => word.kind === RELEARN).map((word) => word.word_id);
  const untried = first.queue.filter((word) => word.kind !== RELEARN).map((word) => word.word_id);
  const [current, ...order] = [...untried, ...tried];
  return { current: current ?? null, order, goneBy: 0, second: tried };
}

/** A result on its way to the server. `serial` says which attempt of sending it was. */
interface Sending {
  body: VocabResultRequest;
  word: number;
  first: boolean;
  serial: number;
}

/** A result the server has not taken. */
interface Unsent extends Sending {
  error: unknown;
}

interface Results {
  /** How the task stands, as the server last said of it. */
  task: VocabTask;
  /** Results on their way. */
  inFlight: number;
  unsent: Unsent[];
  send: (body: VocabResultRequest, word: number, first: boolean) => void;
  /** Sends the same attempt again: the server counts an attempt once, however often it arrives. */
  resend: (unsent: Unsent) => void;
  drop: (unsent: Unsent) => void;
}

/**
 * Telling the server how each word went. The numbers of the task are the
 * server's, from its answers — never the page's own counting.
 */
function useResults(
  taskId: string,
  first: VocabTask,
  settled: (word: number, passed: boolean, first: boolean) => void,
): Results {
  const [task, setTask] = useState(first);
  const [inFlight, setInFlight] = useState(0);
  const [unsent, setUnsent] = useState<Unsent[]>([]);
  // Answers come in the order the network likes. Only the answer to the
  // latest attempt sent may say how the task stands.
  const counted = useRef(0);
  const heard = useRef(0);
  const { mutate } = useMutation({
    mutationFn: (sending: Sending) => postResult(taskId, sending.body),
  });

  const take = useCallback(
    (sending: Sending, result: VocabResult): void => {
      if (sending.serial > heard.current) {
        heard.current = sending.serial;
        setTask(result.task);
      }
      settled(sending.word, result.passed, sending.first);
    },
    [settled],
  );
  const send = useCallback(
    (body: VocabResultRequest, word: number, firstGo: boolean): void => {
      const sending: Sending = { body, word, first: firstGo, serial: ++counted.current };
      setInFlight((many) => many + 1);
      mutate(sending, {
        onSuccess: (result) => take(sending, result),
        onError: (error) => setUnsent((list) => [...list, { ...sending, error }]),
        onSettled: () => setInFlight((many) => many - 1),
      });
    },
    [mutate, take],
  );

  return {
    task,
    inFlight,
    unsent,
    send,
    resend: (lost) => {
      setUnsent((list) => list.filter((one) => one !== lost));
      send(lost.body, lost.word, lost.first);
    },
    drop: (lost) => setUnsent((list) => list.filter((one) => one !== lost)),
  };
}

/**
 * The page where a word is typed after it: today's task, word by word. What
 * the task comes to is the server's to say; the page sends what happened to
 * each word as soon as the word is over, and the numbers at the top are read
 * off the answers.
 */
export function StudyPage() {
  const cache = useQueryClient();
  const study = useQuery({
    queryKey: VOCAB_STUDY_KEY,
    // A lambda on purpose: TanStack Query calls `queryFn` with its own context
    // as the first argument, which an API function with an optional parameter
    // would take for itself.
    queryFn: ({ signal }) => fetchStudy(signal),
    // What this answered is walked through here, word by word. It is not
    // asked for again while the page is open, and not kept for the next time.
    staleTime: Infinity,
  });
  useEffect(
    () => () => {
      cache.removeQueries({ queryKey: VOCAB_STUDY_KEY });
      // The home page adds up the results that came in here: what it holds is
      // older than whatever was done, and is asked for again when it is shown.
      void cache.invalidateQueries({ queryKey: VOCAB_OVERVIEW_KEY });
    },
    [cache],
  );

  if (study.isPending) {
    return (
      <StudyFrame>
        <p className="study-empty">
          <output>正在打开今天的任务…</output>
        </p>
      </StudyFrame>
    );
  }

  if (study.isError) {
    const code = isApiError(study.error) ? study.error.code : '';
    return (
      <StudyFrame>
        <div className="study-empty">
          {code === 'NO_CURRENT_DICTIONARY' ? (
            <>
              <h1>还没有选词典。</h1>
              <p>在词典库选一本加入，回来就能开始。</p>
            </>
          ) : code === 'NOTHING_TO_STUDY' ? (
            <>
              <h1>{study.error.message}</h1>
              <Link className="study-button primary" to="/vocab/review">
                去复习
              </Link>
            </>
          ) : (
            <LoadFailure of={study} />
          )}
          <Link className="study-button primary" to="/vocab/dictionaries">
            去选词典
          </Link>
          <Link className="study-button secondary" to="/home">
            回到首页
          </Link>
        </div>
      </StudyFrame>
    );
  }

  return (
    <StudyFrame>
      {study.data.memory ? (
        <SmartSession first={study.data} Word={StudyWord} />
      ) : (
        <StudySession first={study.data} />
      )}
    </StudyFrame>
  );
}

function StudyFrame({ children }: { children: ReactNode }) {
  return (
    <main className="study" aria-label="单词学习">
      <div className="study-content">{children}</div>
    </main>
  );
}

const scales = [80, 100, 120, 140];
const scaleKey = 'estudy.study.fontSize';
function savedScale() {
  try {
    const value = Number(localStorage.getItem(scaleKey));
    return scales.includes(value) ? value : 100;
  } catch {
    return 100;
  }
}
function StudySession({ first }: { first: VocabStudy }) {
  const speech = useBrowserSpeech();
  const sounds = useMemo(() => createSounds(), []);
  const [list, setList] = useState(false);
  const [dictation, setDictation] = useState(false);
  const [scale, setScale] = useState(savedScale);
  const [preview, setPreview] = useState(false);
  const [words] = useState(
    () => new Map<number, VocabWordBrief>(first.queue.map((word) => [word.word_id, word])),
  );
  const [on, step] = useReducer(walk, first, started);
  const [tries, setTries] = useState<Record<number, Try[]>>({});
  // The words that went wrong, set to be typed once more for practice alone.
  const [practice, setPractice] = useState<number[] | null>(null);
  const settled = useCallback(
    (word: number, passed: boolean, firstGo: boolean) =>
      step({ type: 'settled', word, passed, first: firstGo }),
    [],
  );
  const results = useResults(first.task.id, first.task, settled);
  /** The keyboard goes back to the word on screen, under whichever field took it. */
  const backToTheWord = useCallback((): void => {
    document.getElementById('study-field')?.focus();
  }, []);

  const word = practice
    ? practice.length > 0
      ? words.get(practice[0] ?? -1)
      : undefined
    : on.current === null
      ? undefined
      : words.get(on.current);

  /** The word on screen is over: how it went is kept, and the server is told at once. The word stays a moment yet. */
  const ended = (attempt: Try): void => {
    if (!word) return;
    setTries((all) => ({ ...all, [word.word_id]: [...(all[word.word_id] ?? []), attempt] }));
    if (practice) return;
    results.send(
      {
        attempt_id: newId(),
        word_id: word.word_id,
        wrong_count: Math.min(255, attempt.mistakes),
        gave_up: attempt.gaveUp,
        ms_spent: attempt.ms,
      },
      word.word_id,
      // Its first go in this task, unless the page knows it to be the second.
      !on.second.includes(word.word_id),
    );
  };
  /** The moment after a word is over: on to the next word. */
  const goOn = (): void => {
    if (practice) setPractice(practice.slice(1));
    else step({ type: 'gone past' });
  };

  if (!word) {
    if (practice) {
      return (
        <section className="study-summary" aria-label="再敲一遍的结束">
          <h1>敲完了。</h1>
          <div className="study-summary-actions">
            <Link className="study-button primary" to="/home">
              回到首页
            </Link>
          </div>
        </section>
      );
    }
    if (results.inFlight > 0) {
      return (
        <p className="study-empty">
          <output>正在记下最后几个词…</output>
        </p>
      );
    }
    // Every word of the set, those typed before the page was opened with the
    // rest: the server kept how those went, and the page saw the others.
    const kept = new Map(first.tried.map((one) => [one.word_id, one.clean]));
    const every = [...new Set([...kept.keys(), ...words.keys()])];
    return (
      <StudySummary
        task={results.task}
        ids={every}
        kept={kept}
        tries={tries}
        onPractice={() => setPractice(missedOf([...words.keys()], tries))}
      />
    );
  }

  const total = first.task.new_total + first.task.review_total;
  // Words that had a result before the page opened, and those gone past since.
  const goneBy =
    first.task.done + first.queue.filter((one) => one.kind === RELEARN).length + on.goneBy;
  const position = Math.min(total, goneBy + 1);

  return (
    <>
      <header className="study-header">
        <h1>
          {practice ? (
            '再敲一遍，不记录'
          ) : (
            <>
              {first.task.dictionary_name}
              <span className="study-position">
                {' '}
                · 第 {position} / {total} 个
              </span>
            </>
          )}
        </h1>
        {practice ? null : (
          <p className="study-numbers" aria-live="polite">
            <span>
              新词 {results.task.new_done}/{results.task.new_total}
            </span>
            <span>
              复习 {results.task.review_done}/{results.task.review_total}
            </span>
            <span>错误 {results.task.wrong}</span>
            <span>剩余 {results.task.remaining} 个</span>
            <Button type="link" size="small" onClick={() => setPreview(true)}>
              今日单词预览
            </Button>
          </p>
        )}
      </header>
      <Modal
        title="今日单词预览"
        open={preview}
        onCancel={() => setPreview(false)}
        footer={null}
        afterClose={backToTheWord}
      >
        <p>{first.task.dictionary_name} · 本组待学词，按练习顺序排列</p>
        <ol className="study-preview">
          {[on.current, ...on.order].map((id) => {
            const item = words.get(id ?? -1);
            if (!item) return null;
            return (
              <li key={item.word_id}>
                <strong lang="en">{item.headword}</strong>{' '}
                <span>
                  {on.second.includes(item.word_id)
                    ? '再练'
                    : item.kind === 'new'
                      ? '新词'
                      : '复习'}
                </span>
                <Meanings meaning={item.meaning} />
              </li>
            );
          })}
        </ol>
      </Modal>
      {practice ? null : (
        <div className="study-keys">
          <Keycaps
            keys={keysOf(first, on, tries)}
            label="这一组的进度"
            value={Math.min(total, goneBy)}
            max={total}
            text={`第 ${position} 个，共 ${total} 个`}
          />
        </div>
      )}
      {results.unsent.map((lost) => (
        <ErrorAlert
          key={lost.body.attempt_id}
          error={lost.error}
          onClose={() => results.drop(lost)}
        >
          <p>这个词的结果还没有记下。</p>
          <Button onClick={() => results.resend(lost)}>重试</Button>
        </ErrorAlert>
      ))}
      <StudyWord
        dictation={dictation}
        scale={scale}
        key={word.word_id}
        word={word}
        // Every word of a practice is typed once more: none is set apart as such.
        second={practice === null && on.second.includes(word.word_id)}
        speech={speech}
        sounds={sounds}
        onEnded={ended}
        onNext={goOn}
      />
      <fieldset className="study-tools" aria-label="学习设置">
        <button
          type="button"
          aria-pressed={!dictation}
          onClick={() => {
            setDictation(false);
            backToTheWord();
          }}
        >
          跟写
        </button>
        <button
          type="button"
          aria-pressed={dictation}
          onClick={() => {
            setDictation(true);
            speech.speak(word.headword, true);
            backToTheWord();
          }}
        >
          听写
        </button>
        <Can code="vocab:dictionary:view">
          <button type="button" onClick={() => setList(true)}>
            词表
          </button>
        </Can>
        <label>
          字号{' '}
          <select
            value={scale}
            onChange={(event) => {
              const value = Number(event.target.value);
              setScale(value);
              try {
                localStorage.setItem(scaleKey, String(value));
              } catch {
                /* Keep the session preference even without storage. */
              }
              backToTheWord();
            }}
          >
            {scales.map((value) => (
              <option key={value} value={value}>
                {value}%
              </option>
            ))}
          </select>
        </label>
        <SpeechSettings word={word.headword} speech={speech} onClosed={backToTheWord} />
      </fieldset>
      {list && (
        <DictionaryWordsModal
          dictionary={{ id: first.task.dictionary_id, name: first.task.dictionary_name }}
          onClose={() => {
            setList(false);
            backToTheWord();
          }}
        />
      )}
    </>
  );
}

/** The words that went wrong at least once. */
function missedOf(ids: number[], tries: Record<number, Try[]>): number[] {
  return ids.filter((id) =>
    tries[id]?.some((attempt) => !attempt.passed || attempt.mistakes > 0 || attempt.gaveUp),
  );
}

function StudySummary({
  task,
  ids,
  kept,
  tries,
  onPractice,
}: {
  task: VocabTask;
  /** Every word of the set, each once: those the page had, and those typed before it was opened. */
  ids: number[];
  /** How the first try of each word went, as the server kept it: clean or not. Only the words tried before the page was opened are in it. */
  kept: ReadonlyMap<number, boolean>;
  tries: Record<number, Try[]>;
  onPractice: () => void;
}) {
  const missed = missedOf(ids, tries);
  // Not got right on its last try: its card is due today, and the next task brings it back.
  const notGot = ids.filter((id) => {
    const last = tries[id]?.at(-1);
    return last !== undefined && !last.passed;
  }).length;
  // Typed through with not one wrong key, the first time. Of a word tried
  // before the page was opened the server is the only one to know; and a
  // second go, typed clean, is still not a clean first time.
  const clean = ids.filter((id) => {
    const firstTime = kept.get(id);
    if (firstTime !== undefined) return firstTime;
    const first = tries[id]?.[0];
    return first !== undefined && first.passed && first.mistakes === 0;
  }).length;
  const attempted = ids.filter((id) => kept.has(id) || tries[id] !== undefined).length;
  const cleanShare = attempted > 0 ? Math.round((clean / attempted) * 100) : null;

  return (
    <section className="study-summary" aria-label="这一组的总结">
      <p className="study-summary-dictionary">{task.dictionary_name}</p>
      <h1>这一组学完了</h1>
      <p className="study-figures">
        <span>
          用时 <b>{durationOf(task.study_ms)}</b>
        </span>
        <span>
          新学 <b>{task.new_done}</b>
        </span>
        <span>
          复习 <b>{task.review_done}</b>
        </span>
        <span>
          错误 <b>{task.wrong}</b>
        </span>
      </p>
      <p className="study-figures">
        <span>
          一次敲对 <b>{clean}</b> / {attempted}
          {cleanShare === null ? '' : `（${cleanShare}%）`}
        </span>
      </p>
      {notGot > 0 ? (
        <p className="study-summary-note">有 {notGot} 个词没记住，下一次学习时会再出现。</p>
      ) : null}
      <div className="study-summary-actions">
        <Link className="study-button primary" to="/home">
          回到首页
        </Link>
        {missed.length > 0 ? (
          <button type="button" className="study-button secondary" onClick={onPractice}>
            再敲一遍敲错过的词
          </button>
        ) : null}
      </div>
    </section>
  );
}

type Verdict = 'passed' | 'missed' | 'given up';

export interface StudyWordProps {
  mode?: Phase;
  chain?: boolean;
  dictation: boolean;
  scale: number;
  word: VocabWordBrief;
  /** On its second go in this task. */
  second: boolean;
  speech: BrowserSpeech;
  sounds: Sounds;
  /** The word is over, this very moment. */
  onEnded: (attempt: Try) => void;
  /** The moment after it is over: the next word comes. */
  onNext: () => void;
}

/** One word on screen, from its appearance to its result. */
function StudyWord({
  mode,
  chain,
  dictation,
  scale,
  word,
  second,
  speech,
  sounds,
  onEnded,
  onNext,
}: StudyWordProps) {
  const field = useRef<HTMLInputElement>(null);
  const shownAt = useRef(0);
  const hiddenFor = useRef(0);
  const hiddenSince = useRef<number | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  // How many keys were got wrong, as of this very key. The state of it is a
  // render behind when several letters come in one batch, and the last of
  // them types the word through.
  const wrongKeys = useRef(0);
  const [mistakes, setMistakes] = useState(0);
  const [focused, setFocused] = useState(false);
  const [review, setReview] = useState(false);
  const [ending, setEnding] = useState<Verdict | null>(null);

  /** How long the word has been on screen, the time the page was hidden left out. */
  const spent = (): number => {
    const hidden = hiddenSince.current === null ? 0 : Date.now() - hiddenSince.current;
    return Math.max(0, Date.now() - shownAt.current - hiddenFor.current - hidden);
  };

  /** The word is over. It is told of at once, and stays a moment: quickly when it was typed through, longer to be looked at when it was not got right. */
  const end = (verdict: Verdict, attempt: Try): void => {
    setEnding(verdict);
    onEnded(attempt);
    // Leave a newly revealed answer on screen for review until the learner advances.
    if (dictation && !mode) {
      setReview(true);
      return;
    }
    timer.current = setTimeout(
      onNext,
      verdict === 'passed' ? AFTER_PASSED_MS : AFTER_NOT_PASSED_MS,
    );
  };

  const events: TypingEvents = {
    wrong: () => {
      wrongKeys.current += 1;
      setMistakes(wrongKeys.current);
      sounds.wrong();
    },
    complete: () => {
      if (ending) return;
      const wrong = wrongKeys.current;
      const passed = wrong < NOT_PASSED_AT;
      if (passed) sounds.correct();
      end(passed ? 'passed' : 'missed', { passed, mistakes: wrong, gaveUp: false, ms: spent() });
    },
    giveUp: () => {
      if (ending) return;
      end('given up', {
        passed: false,
        mistakes: wrongKeys.current,
        gaveUp: true,
        ms: spent(),
      });
    },
    skip: () => {
      if (!ending) return;
      clearTimeout(timer.current);
      onNext();
    },
    listen: () => {
      speech.speak(
        word.headword,
        true,
        mode === '跟写' && chain
          ? (word.extra?.sentences[0]?.c ?? word.sentence_en ?? undefined)
          : undefined,
      );
      field.current?.focus();
    },
  };

  const typing = useFollowTyping(word.headword, events);

  // The word is on screen from now.
  useEffect(() => {
    shownAt.current = Date.now();
  }, []);

  useEffect(() => () => clearTimeout(timer.current), []);

  // The word takes the keyboard as it appears.
  useEffect(() => {
    field.current?.focus();
  }, []);

  // …and is read once. `speak` is the same function from one word to the next.
  const { speak } = speech;
  useEffect(() => {
    if (mode !== '默写')
      speak(
        word.headword,
        false,
        chain && mode === '跟写'
          ? (word.extra?.sentences[0]?.c ?? word.sentence_en ?? undefined)
          : undefined,
      );
    return mode ? speech.stop : undefined;
  }, [speak, word.headword, word.extra, word.sentence_en, mode, chain, speech.stop]);

  useEffect(() => {
    // Another window over the page is no time spent on the word.
    const seen = (): void => {
      if (document.visibilityState === 'hidden') {
        hiddenSince.current = Date.now();
      } else if (hiddenSince.current !== null) {
        hiddenFor.current += Date.now() - hiddenSince.current;
        hiddenSince.current = null;
      }
    };
    document.addEventListener('visibilitychange', seen);
    return () => document.removeEventListener('visibilitychange', seen);
  }, []);

  const listen = (): void => events.listen();
  /** Giving up from the button must not take the keyboard away: Enter goes on at once. */
  const giveUpAndTypeOn = (): void => {
    typing.giveUp();
    field.current?.focus();
  };
  // The stylesheet sizes the letters by the longest word of the headword.
  const hidden = dictation && !ending;
  const sizing = { '--study-scale': scale / 100, '--study-longest': longestWordOf(word.headword) };
  const fitted: CSSProperties & typeof sizing = { ...sizing };
  const { meaning } = word;
  const phonetic =
    (speech.settings.accent === 'us' ? word.extra?.phonetic1 : word.extra?.phonetic0) ||
    word.phonetic;
  return (
    <div className="study-entry">
      <div className="study-word" style={fitted}>
        <div className="study-typing">
          <label className="study-letters" lang="en" aria-label="要敲的词" htmlFor="study-field">
            <Letters
              hide={hidden}
              headword={word.headword}
              typedBy={Array.from(typing.typed).length}
              slip={typing.slip}
              slipCount={mistakes}
            />
            {focused || ending ? null : <span className="study-focus-hint">点这里开始敲</span>}
          </label>
          <input
            ref={field}
            {...typing.inputProps}
            onFocus={() => setFocused(true)}
            onBlur={() => setFocused(false)}
          />
        </div>
        {hidden && (mode === '拼写' || mode === '默写') && (
          <div className="word-clue">
            <Meanings meaning={meaning} />
          </div>
        )}
        {!hidden && (
          <>
            <p className="study-sound">
              {phonetic ? <span lang="en">{phonetic}</span> : null}
              {second ? <span className="study-again">再练一遍</span> : null}
            </p>
            {meaning.length ? <Meanings meaning={meaning} /> : <p>词库暂无释义</p>}
            <WordExamples word={word} speech={speech} />
            <WordNotes word={word} />
          </>
        )}
      </div>
      <output className="study-hint">
        {ending
          ? mode && ending !== 'passed'
            ? '已记入错词，稍后巩固。'
            : saidOf(ending, mistakes)
          : hidden
            ? mode === '默写'
              ? '根据中文默写单词。'
              : mode
                ? '听发音拼写单词。'
                : '听发音拼写单词，切回跟写可查看答案。'
            : '把上面的单词敲一遍。敲错了会变红，接着敲对的字母。'}
      </output>
      {speech.notice ? <p role="alert">{speech.notice}</p> : null}
      <div className="study-actions">
        {review && (
          <button className="study-button secondary" type="button" onClick={events.skip}>
            下一词（Enter）
          </button>
        )}
        <button
          type="button"
          className="study-button secondary"
          aria-label="再听一遍"
          onClick={listen}
        >
          <SoundOutlined aria-hidden="true" />
          再听一遍
        </button>
        <button
          type="button"
          className="study-button quiet"
          disabled={ending !== null}
          onClick={giveUpAndTypeOn}
        >
          不认识
        </button>
      </div>
    </div>
  );
}

/** What is said of a word that is over. */
function saidOf(verdict: Verdict, mistakes: number): string {
  if (verdict === 'passed') return '敲对了';
  // Giving up counts as three wrong keys, whatever was typed before it.
  return verdict === 'given up'
    ? '不认识？这个词记 3 次错误，一会儿再敲一遍。'
    : `错了 ${mistakes} 次，这个词一会儿再敲一遍。`;
}

/** How many letters the longest word of a headword has. */
function longestWordOf(headword: string): number {
  return Math.max(...headword.split(/\s+/).map((word) => Array.from(word).length));
}

/**
 * The word as it is typed: the letters typed so far in ink, the next one at
 * the cursor, the rest waiting, lighter. A key that was wrong is shown red
 * where it fell, in the cursor's place, until it fades or the right letter
 * comes.
 */
function Letters({
  hide,
  headword,
  typedBy,
  slip,
  slipCount,
}: {
  hide: boolean;
  headword: string;
  typedBy: number;
  slip: string | null;
  /** How many keys were got wrong so far: each wrong key is a letter afresh, and shakes afresh. */
  slipCount: number;
}) {
  const stateOf = (at: number): string =>
    at < typedBy ? 'done' : at === typedBy ? 'next' : 'todo';

  return (
    <>
      {Array.from(headword).map((letter, at) => (
        <Fragment key={at}>
          {at === typedBy ? (
            slip === null ? (
              <span className="study-cursor" aria-hidden="true" />
            ) : (
              <span key={slipCount} className="study-letter study-letter-wrong" data-letter="wrong">
                {slip}
              </span>
            )
          ) : null}
          <span className={`study-letter study-letter-${stateOf(at)}`} data-letter={stateOf(at)}>
            {hide && at >= typedBy && /[a-z]/i.test(letter) ? '·' : letter}
          </span>
        </Fragment>
      ))}
    </>
  );
}

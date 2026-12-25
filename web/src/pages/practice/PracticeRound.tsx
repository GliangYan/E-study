import { SoundOutlined } from '@ant-design/icons';
import { useEffect, useEffectEvent, useRef, useState } from 'react';
import { mediaPath, type PracticeSession, type PracticeTurn } from '@/shared/api/practice';
import { backUpTo, bringIntoView } from './bringIntoView';
import { PracticeOption } from './PracticeOption';
import { useSpeech } from './useSpeech';

/** How many choices a turn takes before it gives itself away, as the backend counts them. */
const TRIES_ALLOWED = 3;

/** A reason as the model wrote it, ended as a sentence whether or not it brought its own full stop. */
const sentence = (text: string): string => (/[。！？.!?]$/.test(text) ? text : `${text}。`);

interface Props {
  session: PracticeSession;
  turn: PracticeTurn;
  busy: boolean;
  feedback: { correct: boolean; why: string } | null;
  reasons: Record<number, string>;
  choose: (index: number) => void;
  hint: () => void;
  reveal: () => void;
  next: () => void;
}

export function PracticeRound({
  session,
  turn,
  busy,
  feedback,
  reasons,
  choose,
  hint,
  reveal,
  next,
}: Props) {
  const { play, schedule, stop, cancelPreview, preload, unavailable } = useSpeech();
  const [translated, setTranslated] = useState(false);
  const [sound, setSound] = useState(true);
  const verdict = useRef<HTMLDivElement>(null);
  const dialogue = useRef<HTMLElement>(null);
  const portrait = mediaPath(session.portrait_image);
  const finished = turn.result != null;
  // A wrong choice that leaves the turn open: the only verdict not read out by its own block.
  const missed = !finished && feedback != null && !feedback.correct;

  useEffect(() => {
    // A new turn starts at its opening line. Whoever scrolled down to reach
    // "continue" is taken back up to it; nobody is moved further down.
    backUpTo(dialogue.current);
  }, []);

  useEffect(() => {
    // The verdict appears under the last option, which on a short window is
    // below the fold: bring it up rather than leave the player looking for it.
    if (finished) bringIntoView(verdict.current);
  }, [finished]);

  useEffect(() => {
    preload([turn.other_line_audio, ...turn.options.map((option) => option.audio)]);
  }, [turn.options, turn.other_line_audio, preload]);

  const readOpening = useEffectEvent(() => play(turn.other_line, turn.other_line_audio));
  useEffect(() => {
    if (sound) readOpening();
    return stop;
    // Mounted once per turn. Late audio, hints and answers must not restart it.
  }, [sound, stop]);

  const answer = turn.options.find((option) => option.correct);
  return (
    <>
      <div className="practice-round-grid">
        <aside className="practice-character">
          <div className="practice-portrait">
            {portrait ? (
              <img src={portrait} alt={`${session.scenario.other_name} 的角色插画`} />
            ) : (
              <span className="practice-monogram" aria-hidden="true">
                {session.scenario.other_name.charAt(0)}
              </span>
            )}
            <div className="practice-character-caption">
              <h2>{session.scenario.other_name}</h2>
              <p>{session.scenario.other_role}</p>
            </div>
          </div>
          <div className="practice-goal">
            <span>你的任务</span>
            <p lang="en">{session.scenario.goal_en}</p>
          </div>
        </aside>
        <section className="practice-dialogue" aria-label="当前对话" ref={dialogue}>
          <div className="practice-speaker">
            <span>{session.scenario.other_name} 说</span>
            <button
              type="button"
              className="practice-text-button"
              aria-pressed={sound}
              onClick={() => {
                setSound(!sound);
                stop();
              }}
            >
              {sound ? '自动朗读：开' : '自动朗读：关'}
            </button>
          </div>
          <div className="practice-line">
            <p lang="en">{turn.other_line}</p>
            <button
              type="button"
              className="practice-audio"
              aria-label="朗读对方台词"
              onClick={() => play(turn.other_line, turn.other_line_audio)}
            >
              <SoundOutlined aria-hidden="true" />
            </button>
            <button
              type="button"
              className="practice-translation-toggle"
              aria-expanded={translated}
              onClick={() => setTranslated(!translated)}
            >
              {translated ? '收起中文' : '看中文'}
            </button>
            {translated ? <p className="practice-translation">{turn.other_line_zh}</p> : null}
          </div>
          <div className="practice-response-label">
            <h2>你会怎么回答？</h2>
            <span>
              {sound ? '听完台词后，悬停试听。点击作答并朗读。' : '点扬声器试听，点句子作答。'}
            </span>
          </div>
          {unavailable ? (
            <p aria-live="polite" className="practice-hint">
              语音未能播放，请点扬声器重试，或检查浏览器的声音权限。
            </p>
          ) : null}
          <div className="practice-options">
            {turn.options.map((option, index) => (
              <PracticeOption
                key={`${turn.turn_no}-${index}`}
                option={option}
                index={index}
                tried={turn.attempts.includes(index) && !option.correct}
                disabled={busy || finished}
                reason={reasons[index]}
                choose={() => {
                  if (sound) play(option.text, option.audio);
                  choose(index);
                }}
                preview={() => {
                  if (sound) schedule(option.text, option.audio);
                }}
                cancelPreview={cancelPreview}
                listen={() => play(option.text, option.audio)}
              />
            ))}
          </div>
          {/* Said as well as shown: the option just clicked went dim and lost its
              focus, and the reason under it would not otherwise be read out. */}
          <output className="practice-spoken">
            {missed
              ? `不对。${sentence(feedback.why)}还可以尝试 ${TRIES_ALLOWED - turn.attempts.length} 次。`
              : ''}
          </output>
          {turn.hint ? (
            <p className="practice-hint">
              <span>小提示</span> {turn.hint}
            </p>
          ) : null}
          {finished ? (
            <div className="practice-feedback" aria-live="polite" ref={verdict}>
              <div>
                <strong>{feedback?.correct ? '回答正确' : '正确回答'}</strong>
                <p>{feedback?.correct ? feedback.why : answer?.why}</p>
                {!feedback?.correct && answer ? <p lang="en">{answer.text}</p> : null}
                <span>本轮 +{turn.result?.points ?? 0} 分</span>
              </div>
              <button
                className="practice-button primary"
                type="button"
                disabled={busy}
                onClick={() => {
                  stop();
                  next();
                }}
              >
                {session.status === 'completed' ? '查看总结' : '继续'}
              </button>
            </div>
          ) : (
            <div className="practice-tools">
              <span>
                {busy ? '正在提交…' : `还可以尝试 ${TRIES_ALLOWED - turn.attempts.length} 次`}
              </span>
              <div>
                <button
                  type="button"
                  className="practice-text-button"
                  disabled={busy || !!turn.hint}
                  onClick={hint}
                >
                  {turn.hint ? '已用提示' : '提示（−2 分）'}
                </button>
                <button
                  type="button"
                  className="practice-text-button"
                  disabled={busy}
                  onClick={reveal}
                >
                  看答案
                </button>
              </div>
            </div>
          )}
        </section>
      </div>
    </>
  );
}

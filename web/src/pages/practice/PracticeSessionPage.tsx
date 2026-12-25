import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useReducer, useRef, useState } from 'react';
import { Link } from 'react-router';

import {
  abandonPractice,
  answerPractice,
  fetchPractice,
  hintPractice,
  mediaPath,
  practiceKey,
  revealPractice,
  type PracticeAttempt,
  type PracticePlayed,
} from '@/shared/api/practice';
import { isApiError } from '@/shared/api/envelope';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { LoadFailure } from '@/shared/ui/LoadFailure';
import { bringIntoView } from './bringIntoView';
import { PracticeFrame } from './PracticeFrame';
import { PracticeRound } from './PracticeRound';
import { PracticeSummary } from './PracticeSummary';

interface RoundState {
  played: PracticePlayed | null;
  feedback: PracticeAttempt | null;
  reasons: Record<number, string>;
}
type Event =
  { type: 'reset' } | { type: 'played'; value: PracticePlayed | PracticeAttempt; choice?: number };
const fresh: RoundState = { played: null, feedback: null, reasons: {} };

function reduce(state: RoundState, event: Event): RoundState {
  if (event.type === 'reset') return fresh;
  const attempt = 'correct' in event.value ? event.value : null;
  return {
    played: event.value,
    feedback: attempt,
    reasons:
      attempt && !attempt.correct && event.choice !== undefined
        ? { ...state.reasons, [event.choice]: attempt.why }
        : state.reasons,
  };
}

type Move =
  { kind: 'answer'; choice: number; turn: number } | { kind: 'hint' | 'reveal'; turn: number };

/** What the backend answers 409 with when the page is behind the session. */
const MOVED_ON = new Set([
  'SESSION_FINISHED',
  'TURN_NOT_CURRENT',
  'OPTION_ALREADY_TRIED',
  'CONFLICT',
]);

export function PracticeSessionPage({ id }: { id: string }) {
  const cache = useQueryClient();
  const [round, dispatch] = useReducer(reduce, fresh);
  const [leaving, setLeaving] = useState(false);
  const frame = useRef<HTMLElement>(null);
  /** Set once a round has been seen here, so that the summary is brought up only when it takes a round's place. */
  const roundShown = useRef(false);
  const session = useQuery({
    queryKey: practiceKey(id),
    queryFn: ({ signal }) => fetchPractice(id, signal),
    // Starting already returns this round; avoid a duplicate GET (and TTS work).
    staleTime: 30_000,
    refetchOnWindowFocus: false,
  });
  const move = useMutation({
    mutationFn: (action: Move) =>
      action.kind === 'answer'
        ? answerPractice(id, action.turn, action.choice)
        : action.kind === 'hint'
          ? hintPractice(id, action.turn)
          : revealPractice(id, action.turn),
    onSuccess: (value, action) => {
      dispatch({
        type: 'played',
        value,
        ...(action.kind === 'answer' ? { choice: action.choice } : {}),
      });
      cache.setQueryData(practiceKey(id), value.session);
    },
    onError: (error) => {
      // The session moved on without this page knowing: another tab played
      // the turn, or a click of ours landed twice. What the server says goes:
      // the round is dropped and read again from there, and the refusal is
      // not worth a message of its own once the page has caught up.
      if (isApiError(error) && MOVED_ON.has(error.code)) {
        dispatch({ type: 'reset' });
        void catchUp();
      }
    },
  });
  const abandon = useMutation({
    mutationFn: () => abandonPractice(id),
    onSuccess: (value) => {
      dispatch({ type: 'reset' });
      setLeaving(false);
      cache.setQueryData(practiceKey(id), value);
    },
  });

  // The session moved on without this page knowing: drop this page's round
  // and take the server's.
  const catchUp = async () => {
    await session.refetch();
    move.reset();
  };

  const current = session.data;
  const turn = round.played?.turn ?? current?.turn;
  const showSummary = !!current && !turn && current.status !== 'active';

  useEffect(() => {
    if (turn) roundShown.current = true;
  });

  useEffect(() => {
    // The summary takes the round's place once the last turn is over, and the
    // page was scrolled through that round. A page that opens straight onto
    // the summary is already where the reader chose to look.
    if (showSummary && roundShown.current) bringIntoView(frame.current, 'start');
  }, [showSummary]);

  if (!current)
    return (
      <PracticeFrame>
        <div className="practice-empty">
          {session.isPending ? <output>正在找回你的对话…</output> : <LoadFailure of={session} />}
          <Link className="practice-text-button" to="/practice">
            返回开始页
          </Link>
        </div>
      </PracticeFrame>
    );

  const busy = move.isPending || abandon.isPending || session.isFetching;
  const next = async () => {
    if (current.status !== 'active') {
      dispatch({ type: 'reset' });
      return;
    }
    const result = await session.refetch();
    if (result.isSuccess) {
      dispatch({ type: 'reset' });
      move.reset();
    }
  };

  const scene = mediaPath(current.scene_image);
  return (
    <PracticeFrame ref={frame}>
      <header className="practice-session-header">
        <div>
          <h1>{current.scenario.title_zh}</h1>
          <p lang="en">{current.scenario.title_en}</p>
        </div>
        <div className="practice-session-meta">
          {current.demo ? <span className="practice-demo">演示</span> : null}
          <span>{current.difficulty}</span>
          <span>
            第 {turn?.turn_no ?? current.current_turn} / {current.turn_count} 轮
          </span>
          <strong>
            {current.score} <small>分</small>
          </strong>
          {current.status === 'active' ? (
            <button
              type="button"
              className="practice-text-button"
              disabled={busy}
              onClick={() => setLeaving(true)}
            >
              结束练习
            </button>
          ) : null}
        </div>
        {scene ? <img className="practice-scene" src={scene} alt="对话场景插画" /> : null}
      </header>
      <progress
        className="practice-progress"
        aria-label="对话进度"
        max={current.turn_count}
        value={
          current.status === 'completed'
            ? current.turn_count
            : Math.max(0, current.current_turn - 1)
        }
      />
      <LoadFailure of={session} />
      {move.isError ? <ErrorAlert error={move.error} onClose={() => move.reset()} /> : null}
      {abandon.isError ? (
        <ErrorAlert error={abandon.error} onClose={() => abandon.reset()} />
      ) : null}
      {leaving ? (
        <div className="practice-leave" role="alert">
          <p>结束后，这一局将无法继续。暂时离开可直接关闭页面，下次打开此地址继续。</p>
          <button
            type="button"
            className="practice-button secondary"
            disabled={busy}
            onClick={() => setLeaving(false)}
          >
            继续练习
          </button>
          <button
            type="button"
            className="practice-button primary"
            disabled={busy}
            onClick={() => abandon.mutate()}
          >
            确认结束
          </button>
        </div>
      ) : null}
      {showSummary ? (
        <PracticeSummary session={current} />
      ) : turn ? (
        <PracticeRound
          key={turn.turn_no}
          session={current}
          turn={turn}
          busy={busy}
          feedback={round.feedback}
          reasons={round.reasons}
          choose={(choice) => move.mutate({ kind: 'answer', choice, turn: turn.turn_no })}
          hint={() => move.mutate({ kind: 'hint', turn: turn.turn_no })}
          reveal={() => move.mutate({ kind: 'reveal', turn: turn.turn_no })}
          next={() => void next()}
        />
      ) : (
        <div className="practice-empty">
          <p>正在同步下一轮…</p>
          <button
            type="button"
            className="practice-button secondary"
            onClick={() => void session.refetch()}
          >
            重新加载
          </button>
        </div>
      )}
    </PracticeFrame>
  );
}

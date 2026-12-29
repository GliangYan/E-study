import type { VocabDialogue, VocabOverview, VocabTask, VocabTotals } from '@/shared/api/vocab';

import { type UseQueryResult, useQuery } from '@tanstack/react-query';
import { Alert, Button, Space, Typography } from 'antd';
import { lazy, type ReactNode, Suspense, useLayoutEffect, useRef, useState } from 'react';
import { useLocation, useNavigate } from 'react-router';

import { Can } from '@/auth/Can';
import { usePermission } from '@/auth/usePermission';
import { formatRequestId, getErrorMessage, isApiError } from '@/shared/api/envelope';
import { type BackendHealth, fetchBackendHealth } from '@/shared/api/health';
import { VOCAB_OVERVIEW_KEY } from '@/shared/api/keys';
import { fetchVocabOverview } from '@/shared/api/vocab';
import { now } from '@/shared/clock';
import { Keycaps } from '@/shared/ui/Keycaps';
import type { Keycap } from '@/shared/ui/Keycaps';
import { LoadFailure } from '@/shared/ui/LoadFailure';

import { World } from './world/World';
import './home.css';

const FAILED = 'fail';

/** Where the blocks of the page lead. */
const STUDY_PATH = '/vocab/study';
const CATALOGUE_PATH = '/vocab/dictionaries';
const StudyStats = lazy(() => import('../vocab/StatsPage'));
const PRACTICE_PATH = '/practice';

export function HomePage() {
  // Read once, as the page opens: the page does not change its mind about which day it is.
  const [today] = useState(() => now());
  const navigate = useNavigate();
  const location = useLocation();
  const canStudy = usePermission().has('vocab:study:view');
  const overview = useQuery({
    queryKey: VOCAB_OVERVIEW_KEY,
    queryFn: ({ signal }) => fetchVocabOverview(signal),
    enabled: canStudy,
  });
  const task = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLDetailsElement>(null);
  useLayoutEffect(() => {
    if (location.hash === '#stats' && panel.current) {
      panel.current.open = true;
      panel.current.querySelector('summary')?.focus({ preventScroll: true });
      panel.current.closest('.cosmos')?.scrollIntoView?.({ block: 'start' });
    } else if (location.hash === '#today') {
      task.current?.focus({ preventScroll: true });
      const smooth =
        location.state === 'fromWorld' &&
        !window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
      task.current?.scrollIntoView?.({ block: 'start', behavior: smooth ? 'smooth' : 'instant' });
    }
  }, [location]);

  const health = useQuery({
    queryKey: ['backend-health'],
    // A lambda on purpose: TanStack Query calls `queryFn` with its own context as the
    // first argument, which an API function with an optional parameter would take for itself.
    queryFn: () => fetchBackendHealth(),
  });

  return (
    <main>
      <World onToday={() => void navigate('/home#today', { state: 'fromWorld' })}>
        <Can code="vocab:stats:view">
          <details className="cosmos-summary" id="stats" ref={panel} open>
            <summary>学习统计</summary>
            <section className="cosmos-report" aria-label="学习统计">
              <Suspense fallback={<span>正在加载学习统计…</span>}>
                <StudyStats currentId={overview.data?.current?.id} />
              </Suspense>
            </section>
          </details>
        </Can>
      </World>
      <div ref={task} id="today" tabIndex={-1} className="page home">
        <div className="page-heading">
          <div>
            <Typography.Title level={1}>今日任务</Typography.Title>
            <p className="home-date">{today.format('M [月] D [日]，dddd')}</p>
          </div>
          <Can code="vocab:study:view">
            <Button onClick={() => void navigate('/vocab/review')}>单词复习</Button>
          </Can>
        </div>
        {canStudy && <TodaysTask overview={overview} />}
        <footer className="home-footer">
          <BackendStatus health={health} />
        </footer>
      </div>
    </main>
  );
}

function TodaysTask({ overview }: { overview: UseQueryResult<VocabOverview> }) {
  const navigate = useNavigate();
  if (overview.isPending) return <output className="home-waiting">正在加载今日任务…</output>;
  if (overview.isError) {
    return (
      <div className="page-notice">
        <LoadFailure of={overview} />
      </div>
    );
  }

  return (
    <div className="home-grid">
      <WordsBlock overview={overview.data} />
      <DialogueBlock dialogue={overview.data.dialogue} />
      <Can code="practice:listening:view">
        <section className="home-block home-block--side" aria-label="情景听力">
          <Typography.Title level={2}>情景听力</Typography.Title>
          <p className="home-said">听英文，按要求用中文完成任务。</p>
          <Actions>
            <Button onClick={() => void navigate('/listening')}>去听力练习</Button>
          </Actions>
        </section>
      </Can>
    </div>
  );
}

/** What the block of words says of the study, from what the overview answered. */
type Standing =
  | { kind: 'no_dictionary' }
  | { kind: 'in_hand'; task: VocabTask }
  | { kind: 'to_begin'; perDay: number; due: number; onlyReviews: boolean }
  | { kind: 'finished'; today: VocabTotals; unpassed: number }
  | { kind: 'exhausted'; finishedToday: boolean };

/**
 * Where the study stands today. A set in hand comes first: it is walked
 * through, not begun. Then whether anything is left in the dictionary at all
 * — a set finished on the last of its words says both — and then whether a
 * set was finished today or none was begun.
 */
function standingOf(overview: VocabOverview): Standing {
  // The server leaves the current dictionary out altogether when there is none.
  const current = overview.current ?? null;
  const task = overview.task ?? null;
  if (current === null) return { kind: 'no_dictionary' };
  if (task !== null) return { kind: 'in_hand', task };
  const somethingLeft = overview.new_words_left > 0 || overview.due_review_count > 0;
  const finishedToday = overview.sets_finished_today > 0;
  if (!somethingLeft) return { kind: 'exhausted', finishedToday };
  if (finishedToday && overview.new_words_left > 0) {
    return {
      kind: 'finished',
      today: overview.today_for_current,
      unpassed: overview.unpassed_today,
    };
  }
  return {
    kind: 'to_begin',
    // The set that opens holds the daily goal — or all that is left of the dictionary, when that is less.
    perDay: Math.min(overview.per_day, overview.new_words_left),
    due: overview.due_review_count,
    onlyReviews: overview.new_words_left === 0,
  };
}

/** How much of the set is done, in percent. */
const shareOf = (done: number, total: number): number =>
  total === 0 ? 0 : Math.round((done / total) * 100);

/**
 * The set as a row of keys: `done` of them filled, the rest hollow. Of a set
 * that is not on screen the page is told how many words are done, not which
 * were got right — that is the study page's to say.
 */
const keysDone = (done: number, total: number): Keycap[] => [
  ...Array<Keycap>(Math.min(done, total)).fill('done'),
  ...Array<Keycap>(Math.max(0, total - done)).fill('todo'),
];

function WordsBlock({ overview }: { overview: VocabOverview }) {
  const navigate = useNavigate();
  const go = (path: string): void => {
    void navigate(path);
  };
  const name = overview.current?.name;
  const named = name === undefined ? '单词' : `单词 · ${name}`;

  return (
    <section className="home-block home-block--words" aria-label={named}>
      <div className="home-block-head">
        <Typography.Title level={2}>{named}</Typography.Title>
        {/* The way to another dictionary is the header's: it is there in every standing. */}
        {name === undefined ? null : (
          <Can code="vocab:dictionary:view">
            <Button type="link" size="small" onClick={() => go(CATALOGUE_PATH)}>
              换词典
            </Button>
          </Can>
        )}
      </div>
      <WordStanding standing={standingOf(overview)} go={go} />
    </section>
  );
}

function WordStanding({ standing, go }: { standing: Standing; go: (path: string) => void }) {
  switch (standing.kind) {
    case 'no_dictionary':
      return (
        <>
          <p className="home-said">先选一本词典，加入后就能开始学。</p>
          <Actions>
            <Can code="vocab:dictionary:view">
              <Button type="primary" size="large" onClick={() => go(CATALOGUE_PATH)}>
                去选词典
              </Button>
            </Can>
          </Actions>
        </>
      );
    case 'in_hand': {
      const { task } = standing;
      const total = task.new_total + task.review_total;
      return (
        <>
          <Figures
            rows={[
              ['新词', String(task.new_done), `/ ${task.new_total}`],
              ['复习', String(task.review_done), `/ ${task.review_total}`],
              ['错误', String(task.wrong)],
              ['剩余', String(task.remaining), '个'],
            ]}
          />
          <div className="home-progress">
            <Keycaps
              keys={keysDone(task.done, total)}
              label="这一组学了多少"
              value={shareOf(task.done, total)}
              max={100}
              text={`${task.done} / ${total}`}
            />
            <span>
              {task.done} / {total}
            </span>
          </div>
          <Actions>
            <Button type="primary" size="large" onClick={() => go(STUDY_PATH)}>
              继续学习
            </Button>
          </Actions>
        </>
      );
    }
    case 'to_begin': {
      // Before anything was studied today the goal and what is due are all there is to show.
      const total = (standing.onlyReviews ? 0 : standing.perDay) + standing.due;
      const rows: Figure[] = [];
      if (!standing.onlyReviews) rows.push(['新词', '0', `/ ${standing.perDay}`]);
      rows.push(['复习', '0', `/ ${standing.due}`]);
      return (
        <>
          <Figures rows={rows} />
          {standing.onlyReviews ? (
            <p className="home-said">这本词典的新词学完了，只剩下复习。</p>
          ) : null}
          <div className="home-progress">
            {/* The set has not opened: its keys are all hollow, as many as the set will hold. */}
            <Keycaps
              keys={keysDone(0, total)}
              label="这一组学了多少"
              value={0}
              max={100}
              text={`0 / ${total}`}
            />
            <span>0 / {total}</span>
          </div>
          <Actions>
            <Button
              type="primary"
              size="large"
              onClick={() => go(standing.onlyReviews ? '/vocab/review' : STUDY_PATH)}
            >
              {standing.onlyReviews ? '开始复习' : '开始学习'}
            </Button>
          </Actions>
        </>
      );
    }
    case 'finished':
      return (
        <>
          <p className="home-done">今日目标完成</p>
          <p className="home-said">
            今天学了 {standing.today.words_done} 个词，错了 {standing.today.wrong_count} 次。
          </p>
          {standing.unpassed > 0 ? (
            <p className="home-said">有 {standing.unpassed} 个词会在下一组里再出现。</p>
          ) : null}
          <Keycaps
            keys={keysDone(standing.today.words_done, standing.today.words_done)}
            label="这一组学了多少"
            value={100}
            max={100}
            text={`${standing.today.words_done} 个词`}
          />
          <Actions>
            <Button type="primary" size="large" onClick={() => go(STUDY_PATH)}>
              再学一组
            </Button>
          </Actions>
        </>
      );
    case 'exhausted':
      return (
        <>
          {standing.finishedToday ? <p className="home-done">今日目标完成</p> : null}
          <p className="home-said">这本词典学完了，可以换一本，过几天再来复习。</p>
        </>
      );
  }
}

function DialogueBlock({ dialogue }: { dialogue: VocabDialogue }) {
  const navigate = useNavigate();
  return (
    <section className="home-block home-block--side" aria-label="对话">
      <Typography.Title level={2}>对话</Typography.Title>
      <Figures
        rows={[
          ['今天完成', String(dialogue.completed_today), `/ ${dialogue.daily_goal} 局`],
          ['累计', String(dialogue.completed_total), '局'],
        ]}
      />
      <Actions>
        <Can code="practice:dialogue:view">
          <Button onClick={() => void navigate(PRACTICE_PATH)}>去练习</Button>
        </Can>
      </Actions>
    </section>
  );
}

/** What a block counts: the figure, and — after it, smaller — what is said of it: a total, a unit. */
type Figure = [name: string, figure: string, said?: string];

/** What a block counts, each thing named over its number. */
function Figures({ rows }: { rows: Figure[] }) {
  return (
    <dl className="home-figures">
      {rows.map(([name, figure, said]) => (
        <div key={name}>
          <dt>{name}</dt>
          <dd>
            <b>{figure}</b>
            {said ? <span> {said}</span> : null}
          </dd>
        </div>
      ))}
    </dl>
  );
}

/** What can be done from a block, at its foot whatever the length of what is above. */
function Actions({ children }: { children: ReactNode }) {
  return <div className="home-actions">{children}</div>;
}

function BackendStatus({ health }: { health: UseQueryResult<BackendHealth> }) {
  if (health.isError) {
    const requestId = isApiError(health.error) ? health.error.requestId : '';
    const requestIdText = formatRequestId(requestId);

    return (
      <Alert
        type="error"
        showIcon
        title="后端连接异常"
        description={
          <Space orientation="vertical">
            <span>{getErrorMessage(health.error)}</span>
            {requestIdText ? <span>{requestIdText}</span> : null}
            <Button onClick={() => void health.refetch()} loading={health.isFetching}>
              重试
            </Button>
          </Space>
        }
      />
    );
  }

  if (health.isPending) {
    return (
      <p className="home-status">
        <output>正在连接后端…</output>
      </p>
    );
  }

  const checks = health.data.checks;
  const notReady = Object.values(checks).some((state) => state === FAILED);

  return (
    <p className="home-status">
      {/* One line, and the whole of it is said again when the answer comes: whoever hears the page hears the status. */}
      <output>
        <span
          className={notReady ? 'home-status-word home-status-word--waiting' : 'home-status-word'}
        >
          {notReady ? '后端未就绪' : '后端连接正常'}
        </span>
        {Object.entries(checks).map(([name, state]) => (
          <span
            key={name}
            className={
              state === FAILED ? 'home-status-check home-status-check--failed' : 'home-status-check'
            }
          >
            {name}: {state === FAILED ? '不可用' : '正常'}
          </span>
        ))}
      </output>
    </p>
  );
}

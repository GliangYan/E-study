import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useRef, useState } from 'react';
import { Link, useNavigate, useSearchParams } from 'react-router';

import {
  fetchHistory,
  fetchSuggestions,
  practiceKey,
  startPractice,
  type PracticeStart,
} from '@/shared/api/practice';
import { LoadFailure } from '@/shared/ui/LoadFailure';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { PracticeFrame } from './PracticeFrame';
import restaurant from './restaurant.png';

const pages = import.meta.env.MODE === 'pages';
const levels = [
  ['A2', '轻松起步'],
  ['B1', '日常交流'],
  ['B2', '自如表达'],
  ['C1', '进阶挑战'],
] as const;

/** As many characters as the backend reads of a topic; past it, the start is refused. */
const TOPIC_MAX_LENGTH = 120;

// The API returns one extra record if there is another page.
const HISTORY_SIZE = 20;

export function PracticeStartPage() {
  const [params, setParams] = useSearchParams();
  const [topic, setTopic] = useState(params.get('topic') ?? (pages ? '餐厅点餐' : ''));
  const initial = levels.find(([level]) => level === params.get('difficulty'))?.[0] ?? 'B1';
  const [difficulty, setDifficulty] = useState<PracticeStart['difficulty']>(initial);
  const [preparing, setPreparing] = useState(false);
  const controller = useRef<AbortController | null>(null);
  const navigate = useNavigate();
  const cache = useQueryClient();
  const requested = Number(params.get('history'));
  const page =
    Number.isInteger(requested) && requested > 0 && requested <= 0xffffffff ? requested : 0;
  const records = useRef<HTMLElement>(null);
  function setPage(next: number) {
    const search = new URLSearchParams(params);
    if (next) search.set('history', String(next));
    else search.delete('history');
    setParams(search, { replace: true });
    if (next && window.scrollY > 0) records.current?.scrollIntoView?.({ block: 'start' });
  }
  const history = useQuery({
    queryKey: ['practice-history', page],
    enabled: page > 0,
    queryFn: ({ signal }) => fetchHistory(page, signal),
    staleTime: 0,
  });
  const suggestions = useQuery({
    queryKey: ['practice-suggestions'],
    queryFn: () => fetchSuggestions(),
  });
  const start = useMutation({
    mutationFn: ({ input, signal }: { input: PracticeStart; signal: AbortSignal }) =>
      startPractice(input, signal),
  });

  useEffect(() => () => controller.current?.abort(), []);

  const begin = () => {
    if (preparing) return;
    const next = new AbortController();
    controller.current = next;
    setPreparing(true);
    start.mutate(
      {
        input: { difficulty, ...(topic.trim() ? { topic: topic.trim() } : {}) },
        signal: next.signal,
      },
      {
        onSuccess: (session) => {
          if (next.signal.aborted) return;
          cache.setQueryData(practiceKey(session.id), session);
          void navigate(`/practice/${encodeURIComponent(session.id)}`);
        },
        onSettled: () => {
          if (!next.signal.aborted) setPreparing(false);
        },
      },
    );
  };

  if (preparing)
    return (
      <PracticeFrame>
        <div className="practice-preparing">
          <h1>
            <output>正在为这一局准备插画和对话…</output>
          </h1>
          <p>通常要二十秒左右，轮数多的场景可能更久。</p>
          <button
            className="practice-button secondary"
            type="button"
            onClick={() => {
              controller.current?.abort();
              setPreparing(false);
              start.reset();
            }}
          >
            取消
          </button>
        </div>
      </PracticeFrame>
    );

  return (
    <PracticeFrame>
      <div className="practice-speaker">
        <h1>情景对话</h1>
        <button
          className="practice-text-button"
          type="button"
          aria-expanded={page > 0}
          onClick={() => setPage(page ? 0 : 1)}
        >
          {page ? '收起记录' : '练习记录'}
        </button>
      </div>
      {page > 0 ? (
        <section aria-label="练习记录" className="practice-history" ref={records}>
          <nav aria-label="记录分页" className="history-pages">
            <span aria-live="polite">
              第 {page} 页 · 每页 {HISTORY_SIZE} 条
            </span>
            <button
              className="practice-text-button"
              type="button"
              disabled={page === 1}
              onClick={() => setPage(page - 1)}
            >
              上一页
            </button>
            <button
              className="practice-text-button"
              type="button"
              disabled={(history.data?.length ?? 0) <= HISTORY_SIZE}
              onClick={() => setPage(page + 1)}
            >
              下一页
            </button>
          </nav>
          <LoadFailure of={history} />
          {history.isPending ? <output>正在读取记录…</output> : null}
          {history.data?.length === 0 ? (
            <p>{page === 1 ? '还没有已结束的对话。' : '本页没有记录，请返回上一页。'}</p>
          ) : null}
          {history.data?.slice(0, HISTORY_SIZE).map((item) => (
            <Link key={item.id} to={'/practice/' + encodeURIComponent(item.id)}>
              <strong>{item.title}</strong>
              <span>
                {item.finished} · {item.difficulty} ·{' '}
                {item.completed ? item.score + ' / ' + item.turns * 10 + ' 分' : '提前结束'}
              </span>
              <span>回顾与重听</span>
            </Link>
          ))}
        </section>
      ) : null}
      <p className="practice-lead">
        听对方说完，从四句回答里挑出最合适的一句。
        {pages ? '每次练习 4 轮。' : '每次练习 4 到 8 轮。'}
      </p>
      <div className="practice-start-grid">
        <figure className="practice-example">
          <img src={restaurant} width="1280" height="720" alt="餐厅里，服务员正等着客人点餐" />
          <figcaption>
            <p>
              <span>服务员</span>
              <q lang="en">Are you ready to order?</q>
            </p>
            <p>
              <span>你</span>
              <q lang="en">Could we have another minute, please?</q>
            </p>
          </figcaption>
        </figure>
        <section className="practice-start-card" aria-labelledby="practice-start-title">
          <form
            onSubmit={(event) => {
              event.preventDefault();
              begin();
            }}
          >
            <h2 id="practice-start-title">
              {pages ? (
                '想练习什么场景？'
              ) : (
                <label htmlFor="practice-topic">想练习什么场景？</label>
              )}
            </h2>
            {pages ? (
              <p className="demo-script" id="practice-topic">
                {topic || '随机场景'} · 四轮对话
                <br />
                <small>选择内置剧本，练习回应、语气和表达。</small>
              </p>
            ) : (
              <>
                <textarea
                  id="practice-topic"
                  value={topic}
                  maxLength={TOPIC_MAX_LENGTH}
                  rows={3}
                  onChange={(event) => setTopic(event.target.value)}
                  placeholder="在咖啡店点一杯拿铁，问问能不能换成燕麦奶。"
                />
                <div className="practice-field-help">
                  <span>留空可随机选场景</span>
                  <span>
                    {topic.length}/{TOPIC_MAX_LENGTH}
                  </span>
                </div>
              </>
            )}
            <div className="practice-suggestions" aria-label="示例场景">
              {suggestions.data?.map((item) => (
                <button
                  type="button"
                  key={item.title}
                  aria-pressed={pages ? topic === item.title : undefined}
                  onClick={() => setTopic(item.title)}
                >
                  {item.title}
                </button>
              ))}
            </div>
            {pages ? (
              <button type="button" className="practice-text-button" onClick={() => setTopic('')}>
                随机场景
              </button>
            ) : (
              <fieldset className="practice-levels">
                <legend>难度</legend>
                {levels.map(([level, label]) => (
                  <label key={level} className={difficulty === level ? 'selected' : ''}>
                    <input
                      type="radio"
                      name="difficulty"
                      value={level}
                      checked={difficulty === level}
                      onChange={() => setDifficulty(level)}
                    />
                    <strong>{level}</strong>
                    <span>{label}</span>
                  </label>
                ))}
              </fieldset>
            )}
            {start.isError ? (
              <div className="practice-error">
                <ErrorAlert error={start.error} />
                <p>可以重新开始，或换一个场景试试。</p>
              </div>
            ) : null}
            <button className="practice-button primary practice-start-button" type="submit">
              开始练习
            </button>
            <p className="practice-demo-note">
              {pages
                ? '无需登录，练习记录保存在当前浏览器。'
                : '生成服务未配置时，会使用演示对话。'}
            </p>
          </form>
        </section>
      </div>
    </PracticeFrame>
  );
}

import { useState } from 'react';
import { labels, difficulties, isKey, type Book, type Settings, type Command } from './types';
export function FlowControls({
  book,
  index,
  busy,
  run,
  select,
}: {
  book: Book;
  index: number;
  busy: boolean;
  run: (command: Command) => void;
  select: (i: number) => void;
}) {
  const f = book.workflow;
  const [ask, setAsk] = useState(false);
  if (!f) return null;
  const id = book.session ?? '';
  const w = f.wait;
  const active = (w?.index ?? index) === index;
  const perform = (
    action: 'next' | 'change_difficulty' | 'finish' | 'skip' | 'recover' | 'cancel',
    difficulty?: Settings['difficulty'],
  ) => run({ action, session: id, difficulty });
  if (f.recoverable)
    return (
      <button type="button" disabled={busy} onClick={() => perform('recover')}>
        恢复未完成操作
      </button>
    );
  if (!w)
    return (
      <span>
        {labels[f.status]} · 答对 {f.summary.correct} / {f.summary.total} 题，错题{' '}
        {f.summary.errors}
      </span>
    );
  if (!active)
    return (
      <button type="button" onClick={() => select(w.index)}>
        返回第 {w.index + 1} 题
      </button>
    );
  return (
    <>
      {w.allowed.includes('skip') && (
        <button type="button" disabled={busy} onClick={() => perform('skip')}>
          跳过
        </button>
      )}
      {w.allowed.includes('change_difficulty') && (
        <select
          disabled={busy}
          aria-label="调整下一题难度"
          value=""
          onChange={(e) => {
            if (isKey(difficulties, e.target.value)) perform('change_difficulty', e.target.value);
          }}
        >
          <option value="">
            调整难度{w.suggested ? ' · 建议 ' + difficulties[w.suggested] : ''}
          </option>
          {Object.entries(difficulties).map(
            ([k, v]) =>
              k !== w.difficulty && (
                <option key={k} value={k}>
                  剩余题换为 {v}
                </option>
              ),
          )}
        </select>
      )}
      <button
        type="button"
        disabled={busy}
        onClick={() => {
          if (ask || (!w.allowed.includes('next') && f.status === 'awaiting_next_action'))
            perform('finish');
          else setAsk(true);
        }}
      >
        {ask ? '确认结束' : '结束学习'}
      </button>
      {ask && (
        <button type="button" onClick={() => setAsk(false)}>
          继续练习
        </button>
      )}
      {w.allowed.includes('next') && (
        <button className="ec-run" type="button" disabled={busy} onClick={() => perform('next')}>
          下一题 →
        </button>
      )}
    </>
  );
}

export function WorkflowInspector({
  book,
  busy,
  run,
}: {
  book: Book;
  busy: boolean;
  run: (cmd: Command) => void;
}) {
  const f = book.workflow;
  if (!f) return null;
  return (
    <>
      <details className="ec-workflow">
        <summary>Workflow Inspector</summary>
        <p>
          {labels[f.status]} · {f.node}
        </p>
        <p>
          会话 {book.session?.slice(0, 8)} · 本题编译 {f.wait?.attempts ?? 0} 次
        </p>
        <p>
          模型调用 {f.calls} 次<br />
          Token · 输入 {f.input} / 输出 {f.output}
        </p>
        {f.saved && <small>保存于 {new Date(f.saved).toLocaleString()}</small>}
        <button
          type="button"
          disabled={busy}
          onClick={() => run({ action: 'open', session: book.session })}
        >
          恢复会话
        </button>
        {f.wait && (
          <button
            type="button"
            disabled={busy}
            onClick={() => run({ action: 'cancel', session: book.session ?? '' })}
          >
            放弃本组
          </button>
        )}
      </details>
      {f.parent && (
        <p>
          独立练习分支{' '}
          <button
            type="button"
            disabled={busy}
            onClick={() => run({ action: 'open', session: f.parent })}
          >
            查看原记录 ↗
          </button>
        </p>
      )}
    </>
  );
}

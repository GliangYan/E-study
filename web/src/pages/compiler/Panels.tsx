import { useRef, type PointerEvent } from 'react';
import { recommendation, difficulties, type Settings, type Book, type Result } from './types';

type Edge = 'explorer' | 'inspector' | 'terminal';
export function Resize({ edge }: { edge: Edge }) {
  const start = useRef({ at: 0, size: 0 });
  const vertical = edge === 'terminal';
  function move(e: PointerEvent<HTMLDivElement>) {
    const frame = e.currentTarget.closest<HTMLElement>('.ec-frame');
    if (!frame || !e.currentTarget.hasPointerCapture(e.pointerId)) return;
    const delta = (vertical ? e.clientY : e.clientX) - start.current.at;
    const limit = vertical ? frame.clientHeight * 0.6 : Math.min(380, frame.clientWidth * 0.3);
    const next = start.current.size + (edge === 'explorer' ? delta : -delta);
    frame.style.setProperty(
      '--' + edge,
      Math.min(limit, Math.max(vertical ? 108 : 168, next)) + 'px',
    );
  }
  return (
    <div
      aria-hidden="true"
      className={'ec-resize ' + edge}
      onPointerDown={(e) => {
        const panel = e.currentTarget
          .closest('.ec-frame')
          ?.querySelector(
            '.ec-' + { explorer: 'list', inspector: 'info', terminal: 'terminal' }[edge],
          );
        if (!panel) return;
        start.current = {
          at: vertical ? e.clientY : e.clientX,
          size: vertical ? panel.clientHeight : panel.clientWidth,
        };
        e.currentTarget.setPointerCapture(e.pointerId);
      }}
      onPointerMove={move}
      onDoubleClick={(e) =>
        e.currentTarget.closest<HTMLElement>('.ec-frame')?.style.removeProperty('--' + edge)
      }
    />
  );
}

export function Analysis({
  summary,
  auto,
  current,
  apply,
}: {
  summary: Book['summary'];
  auto: boolean;
  current: Settings['difficulty'];
  apply: (d: Settings['difficulty']) => void;
}) {
  const suggested = recommendation(summary, current);
  if (!summary.count) return null;
  return (
    <>
      <h2>知识点分析</h2>
      <p>
        最近 {summary.count} 题 · 首次通过 {summary.first} 题
      </p>
      {auto && (
        <p>
          {summary.count < 5
            ? '完成 5 题后提供难度建议'
            : '最近 5 题独立通过 ' + summary.independent + ' 题'}
          {suggested ? (
            <button type="button" onClick={() => apply(suggested)}>
              下一组改用 {difficulties[suggested]}
            </button>
          ) : null}
        </p>
      )}
      <details>
        <summary>无提示首次通过 / 已练习</summary>
        {Object.entries(summary.points ?? {}).map(([topic, [done, total]]) => (
          <p key={topic}>
            {topic}　{done} / {total}
          </p>
        ))}
      </details>
    </>
  );
}
export function Tests({ result }: { result: Result }) {
  const checks = result.checks ?? [];
  const pass = checks.filter((c) => c.passed).length;
  return (
    <div className="ec-tests">
      <p>
        {pass} passed, {checks.length - pass} failed
        {result.status === 'needs_review' ? ' · 尚有测试待确认' : ''}
      </p>
      {checks.map((c, i) => (
        <details key={i} open={!c.passed}>
          <summary className={c.passed ? 'passed' : 'failed'}>
            {c.passed ? 'PASS' : 'FAIL'} · {c.name}
          </summary>
          <p>
            {c.point}　{c.reason}
          </p>
          {!c.passed && <p>{c.hint}</p>}
        </details>
      ))}
    </div>
  );
}

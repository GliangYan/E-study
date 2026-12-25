import { SoundOutlined } from '@ant-design/icons';
import { useSpeech } from './useSpeech';
import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { reviewPractice, type PracticeSession } from '@/shared/api/practice';
import { LoadFailure } from '@/shared/ui/LoadFailure';

export function PracticeSummary({ session }: { session: PracticeSession }) {
  const { play, unavailable } = useSpeech();
  const listen = (label: string, text: string, path?: string | null) => (
    <button
      type="button"
      aria-label={label}
      className="practice-audio"
      onClick={() => play(text, path)}
    >
      <SoundOutlined aria-hidden="true" />
    </button>
  );
  const review = useQuery({
    queryKey: ['practice-review', session.id],
    queryFn: ({ signal }) => reviewPractice(session.id, signal),
  });
  const summary = session.summary;
  const again = new URLSearchParams({
    topic: session.topic || session.scenario.title_zh,
    difficulty: session.difficulty,
  });
  const expressions = [
    ...new Map(
      review.data?.turns
        .flatMap((turn) => turn.result?.expressions ?? [])
        .map((item) => [item.text, item]),
    ).values(),
  ];
  return (
    <div className="practice-summary">
      <section className="practice-summary-hero" aria-label="本局总结">
        <h2>{summary ? '本局总结' : '这一局已结束'}</h2>
        <div className="practice-score">
          <strong>{session.score}</strong>
          <span>/ {summary?.max_score ?? session.turn_count * 10}</span>
        </div>
        {summary ? (
          <>
            <p className="practice-rating">{summary.rating}</p>
            <p>
              {summary.first_try_turns} 轮一次选对 · 使用 {summary.hints_used} 次提示
            </p>
          </>
        ) : (
          <p>已经获得的分数会保留。</p>
        )}
        <div className="practice-summary-actions">
          <Link className="practice-button primary" to={`/practice?${again.toString()}`}>
            再练一次这个场景
          </Link>
          <Link className="practice-button secondary" to="/practice">
            换个场景
          </Link>
        </div>
      </section>
      {unavailable ? <p role="alert">语音未能播放，请检查浏览器声音权限。</p> : null}
      <LoadFailure of={review} />
      {review.isPending ? <output>正在整理对话回顾…</output> : null}
      {review.data ? (
        <div className="practice-review-grid">
          <section>
            <h2>逐轮回顾</h2>
            {review.data.turns.map((turn) => (
              <details className="practice-review-turn" key={turn.turn_no}>
                <summary>
                  <span>{String(turn.turn_no).padStart(2, '0')}</span>
                  <span lang="en">{turn.other_line}</span>
                  <b>{turn.result ? `${turn.result.points} 分` : '未作答'}</b>
                </summary>
                <div>
                  <p>
                    {turn.other_line_zh}{' '}
                    {listen(
                      '重听第 ' + turn.turn_no + ' 轮台词',
                      turn.other_line,
                      turn.other_line_audio,
                    )}
                  </p>
                  {turn.options
                    .filter((option) => option.correct)
                    .map((option) => (
                      <div key={option.text}>
                        <p className="practice-review-answer" lang="en">
                          {option.text}{' '}
                          {listen('重听第 ' + turn.turn_no + ' 轮回答', option.text, option.audio)}
                        </p>
                        <p>{option.why}</p>
                      </div>
                    ))}
                  <p className="practice-muted">
                    你的选择：
                    {turn.attempts.length
                      ? turn.attempts.map((index) => turn.options[index]?.text).join(' → ')
                      : '未选择'}
                  </p>
                </div>
              </details>
            ))}
          </section>
          <aside className="practice-expressions">
            <h2>这次学到的表达</h2>
            {expressions.length ? (
              expressions.map((item) => (
                <div key={item.text}>
                  <strong lang="en">{item.text}</strong>
                  <p>{item.meaning}</p>
                </div>
              ))
            ) : (
              <p>这一局还没有可回顾的表达。</p>
            )}
          </aside>
        </div>
      ) : null}
    </div>
  );
}

import { Link } from 'react-router';
import { useListeningHome, type Home } from '@/shared/api/listening';
import './records.css';

export function Records({ records }: { records: Home['records'] }) {
  return (
    <details className="listen-history">
      <summary>情景听力记录 · {records.length}</summary>
      {records.length === 0 && <Link to="/listening">开始情景听力</Link>}
      {records.map((r) => {
        const count = r.first + r.assisted + r.mistakes.length;
        return (
          <Link key={r.id} to={'/listening/' + r.id}>
            <strong>
              {r.card.scene.title} · {r.card.level} · {r.review_of ? '错项复习' : r.card.scene.role}
              {!r.done && ' · 继续上次'}
            </strong>
            <time>{new Date(r.time).toLocaleString('zh-CN')}</time>
            <span>
              {r.score} / {r.maximum} 分 ·{' '}
              {count
                ? '正确率 ' + Math.round(((r.first + r.assisted) * 100) / count) + '%'
                : '尚未选择'}{' '}
              · 首听正确 {r.first} · 辅助后正确 {r.assisted}
            </span>
            {r.mistakes.length > 0 && <span>听错了{r.mistakes.join('、')}</span>}
          </Link>
        );
      })}
    </details>
  );
}
export function ListeningStats() {
  const q = useListeningHome();
  return q.data ? (
    <Records records={q.data.records} />
  ) : (
    <Link to="/listening">查看情景听力记录</Link>
  );
}

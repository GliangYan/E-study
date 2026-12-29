import { useEffect, useRef, useState } from 'react';
import { Link, useLocation, useNavigate, useParams } from 'react-router';
import { ArrowRightOutlined, CustomerServiceOutlined } from '@ant-design/icons';
import { getErrorMessage } from '@/shared/api/envelope';
import {
  reviewMistakes,
  generate,
  type Brief,
  useAccount,
  useListeningHome,
  type Home,
  type Listening,
} from '@/shared/api/listening';
import { SceneSetup } from './SceneSetup';
import { Player } from './Player';
import { asset, command, empty, read, useProgress } from './progress';
import { Records } from './Records';
import { Notes, Review } from './Review';
import './listening.css';

const pages = import.meta.env.MODE === 'pages';
function useBegin() {
  const navigate = useNavigate();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const lock = useRef<AbortController | null>(null);
  useEffect(() => () => lock.current?.abort(), []);
  async function begin(input: Brief | { review_of: string }) {
    if (lock.current) return;
    const controller = new AbortController();
    lock.current = controller;
    setBusy(true);
    setError('');
    try {
      const session =
        'review_of' in input
          ? await reviewMistakes(input.review_of, controller.signal)
          : await generate(input, controller.signal);
      if (controller.signal.aborted) return;
      await navigate('/listening/' + session.id, { state: 'start-listening' });
    } catch (e) {
      if (!controller.signal.aborted) setError(getErrorMessage(e));
    } finally {
      setBusy(false);
      lock.current = null;
    }
  }
  return { begin, busy, error, cancel: () => lock.current?.abort() };
}
function Generator({ home }: { home: Home }) {
  const { begin, busy, error, cancel } = useBegin();
  const recent = home.records.find((r) => !r.done);
  const [role, setRole] = useState('');
  const [level, setLevel] = useState('进阶');
  return (
    <form
      className="ls-generator"
      onSubmit={(e) => {
        e.preventDefault();
        void begin({ role: role.trim(), level });
      }}
    >
      {recent && (
        <Link className="ls-resume" to={'/listening/' + recent.id}>
          继续上次 · {recent.card.scene.title} · {recent.card.level}
          {recent.review_of ? ' · 错项复习' : ''}
          <span>
            已录 {recent.first + recent.assisted + recent.mistakes.length} / {recent.card.total} 项
            →
          </span>
        </Link>
      )}
      {pages ? (
        <p>体验版扮演服务员，从已有录音中随机组合一张订单。</p>
      ) : (
        <SceneSetup value={role} onChange={setRole} disabled={busy} />
      )}
      <div className="ls-row ls-generate-actions">
        {!pages && (
          <fieldset className="ls-row" aria-label="听力难度">
            {['基础', '进阶', '挑战'].map((l) => (
              <button
                type="button"
                key={l}
                disabled={busy}
                aria-pressed={level === l}
                onClick={() => setLevel(l)}
              >
                {l}
              </button>
            ))}
          </fieldset>
        )}
        <button type="submit" className="primary" disabled={busy}>
          {busy ? '正在生成…' : '开始听力'} <ArrowRightOutlined aria-hidden="true" />
        </button>
        {busy && (
          <button type="button" onClick={cancel}>
            取消
          </button>
        )}
      </div>
      {busy && <output className="ls-small">正在准备六段语音和中文选项，通常需要几十秒。</output>}
      {recent && <p className="ls-small">开始新练习会保留上次进度。</p>}
      {error && <p role="alert">{error}</p>}
    </form>
  );
}
function Lobby() {
  const home = useListeningHome();
  const data = home.data;
  if (!data)
    return (
      <p>
        {home.isError ? (
          <button type="button" onClick={() => void home.refetch()}>
            记录加载失败，重试
          </button>
        ) : (
          '正在加载听力…'
        )}
      </p>
    );
  return (
    <section className="ls-lobby">
      <div>
        <h1>
          <CustomerServiceOutlined /> 情景听力
        </h1>
        <p className="ls-small">听英文，用中文记录信息。每局 6 项，满分 60 分。</p>
      </div>
      <Generator home={data} />
      <Records records={data.records} />
    </section>
  );
}
function Ticket({ s }: { s: Listening }) {
  const [open, setOpen] = useState(() => !window.matchMedia?.('(max-width: 760px)').matches);
  return (
    <details className="ls-ticket" open={open} onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary>
        {s.card.scene.receipt} · 已录 {s.answers.length} 项
      </summary>
      {s.answers.length === 0 && <p>等待录入第一项</p>}
      {s.answers.map((a) => (
        <div key={a.line.id} className="ls-row">
          <span>{a.label}</span>
          <strong>{a.selected}</strong>
          <span className={a.points ? 'ls-right' : 'ls-wrong'}>
            {a.points ? '✓' : '✕'} +{a.points}
          </span>
        </div>
      ))}
    </details>
  );
}
function Session({ id }: { id: string }) {
  const starting = useLocation().state === 'start-listening';
  const { session: s, key, pending, error, submit, auto, retry } = useProgress(id, starting);
  const { begin, busy, error: startError } = useBegin();
  const navigate = useNavigate();
  useEffect(() => {
    if (starting) void navigate('/listening/' + id, { replace: true, state: null });
  }, [navigate, id, starting]);
  const warning = error ? (
    <div role="alert">
      {pending ? '进度待确认，恢复网络后将自动同步。' : error}{' '}
      <button type="button" onClick={retry}>
        重新同步
      </button>
    </div>
  ) : null;
  if (!s)
    return (
      <section className="ls-lobby">
        <Link to="/listening">← 返回听力</Link>
        {warning ?? <p>正在恢复进度…</p>}
      </section>
    );
  if (s.done)
    return (
      <>
        {startError && <p role="alert">{startError}</p>}
        <Review
          s={s}
          busy={busy}
          begin={(review) =>
            void begin(
              review ? { review_of: review } : { role: s.card.scene.role, level: s.card.level },
            )
          }
        />
      </>
    );
  const { scene, total, level } = s.card;
  const { field, audio } = s.prompt;
  const answer = s.answered ? s.answers.at(-1) : undefined;
  const last = s.answers.length === total;
  function select(i: number) {
    const option = field.options[i];
    if (!s || !option || pending || !s.heard || s.answered) return;
    submit(command(s, 'answer', option.id, read(key + '.' + audio, empty)));
  }
  return (
    <section
      className="ls-stage"
      style={{ backgroundImage: 'url(' + asset(scene.background) + ')' }}
    >
      <header className="ls-row">
        <Link to="/listening">← 保留进度退出</Link>
        <strong>
          {s.review_of ? '错项复习' : scene.title} · {level}
        </strong>
        <span>
          {s.answers.length} / {total} 项　{s.score} / {s.maximum} 分
        </span>
      </header>
      <progress value={s.answers.length} max={total} aria-label="录入进度" />
      <div className="ls-middle">
        {scene.brief && (
          <div className="ls-identity">
            你是{scene.role} · 请听{scene.speaker}的发言
          </div>
        )}
        <Ticket s={s} />
        <Player
          key={field.id}
          src={audio}
          auto={auto}
          heard={s.heard}
          storage={key}
          onEnd={() => submit(command(s, 'heard'))}
          onChoice={select}
          disabled={!!pending}
        />
      </div>
      <footer>
        <div className="ls-row">
          <h2>{field.label}</h2>
          <small className="ls-shortcuts">空格播放或暂停　数字键 1–3 选择</small>
          <span aria-live="polite">
            {pending ? (
              pending.action === 'answer' ? (
                '正在提交…'
              ) : (
                '正在同步…'
              )
            ) : answer ? (
              <strong className={answer.points ? 'ls-right' : 'ls-wrong'}>
                {answer.points ? '✓ 录入正确' : '✕ 录入错误'}　+{answer.points} 分
              </strong>
            ) : s.heard ? (
              '请选择一项'
            ) : (
              '听完语音后选择'
            )}
          </span>
        </div>
        {warning}
        {answer ? (
          <div className="ls-feedback">
            <span>
              {answer.points
                ? '已录入' + answer.selected
                : '你选了' +
                  answer.selected +
                  '，' +
                  (scene.brief ? '正确记录是' : scene.speaker + '要的是') +
                  answer.expected}
            </span>
            <details key={field.id}>
              <summary>查看原文、翻译与关键词</summary>
              <Notes answer={answer} source={scene.title + ' · ' + level} />
            </details>
            {last && s.review_of && <small>复习单独计分，原成绩不变。</small>}
            <button
              type="button"
              disabled={!!pending}
              className="primary"
              onClick={() => submit(command(s, 'next'))}
            >
              {last ? scene.finish : '下一项'} <ArrowRightOutlined aria-hidden="true" />
            </button>
          </div>
        ) : (
          <div className="ls-choices">
            {field.options.map((o, i) => (
              <button
                type="button"
                key={o.id}
                disabled={!s.heard || !!pending}
                aria-pressed={pending?.choice === o.id}
                onClick={() => select(i)}
              >
                <kbd aria-hidden="true">{i + 1}</kbd>
                {o.text}
              </button>
            ))}
          </div>
        )}
      </footer>
    </section>
  );
}
export function Component() {
  const { id } = useParams();
  const account = useAccount();
  return (
    <main className="listening" aria-label="情景听力" key={account}>
      {id ? <Session key={id} id={id} /> : <Lobby />}
    </main>
  );
}

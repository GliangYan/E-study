import { lazy, Suspense, useEffect, useRef, useState, useCallback } from 'react';
import {
  CaretRightOutlined,
  ReloadOutlined,
  SoundOutlined,
  SettingOutlined,
  RightOutlined,
  MenuFoldOutlined,
  MenuUnfoldOutlined,
} from '@ant-design/icons';
import { useAuthStore } from '@/auth/store';
import { getErrorMessage } from '@/shared/api/envelope';
import { newId } from '@/shared/id';
import { useBrowserSpeech } from '@/shared/speech/useBrowserSpeech';
import {
  labels,
  isKey,
  validSettings,
  defaults,
  modes,
  levels,
  sources,
  difficulties,
  send,
  watch,
  position,
  type Diagnostic,
  type Book,
  type Settings,
  type Command,
  type Exercise,
} from './types';
import { FlowControls, WorkflowInspector } from './Workflow';
import { Analysis, Resize, Tests } from './Panels';
import './compiler.css';

const pages = import.meta.env.MODE === 'pages';
const Diff = lazy(() => import('./Diff'));
const Editor = lazy(() => import('./Editor'));
function options(map: Record<string, string>) {
  return Object.entries(map).map(([key, label]) => (
    <option key={key} value={key}>
      {label}
    </option>
  ));
}

export function CompilerPage() {
  const user = useAuthStore((s) => s.user?.id);
  return <Workspace key={user} memory={'estudy.compiler.' + user} />;
}
function Workspace({ memory }: { memory: string }) {
  const [events, setEvents] = useState<string[]>([]);
  const [book, setBook] = useState<Book>();
  const [config, setConfig] = useState(defaults);
  const [busy, setBusy] = useState('open');
  const [error, setError] = useState('');
  const [index, setIndex] = useState(0);
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [focus, setFocus] = useState<Diagnostic>();
  const [settings, setSettings] = useState(false);
  const [auto, setAuto] = useState(false);
  const [terminal, setTerminal] = useState(true);
  const [light, setLight] = useState(false);
  const [size, setSize] = useState(19);
  const [left, setLeft] = useState(true);
  const [right, setRight] = useState(true);
  const [tab, setTab] = useState('Terminal');
  const [style, setStyle] = useState('自然');
  const [diff, setDiff] = useState(false);
  const pending = useRef(false);
  const speech = useBrowserSpeech(true);
  const task = book?.tasks[index];
  const records = book?.records.filter((r) => r.id === task?.id) ?? [];
  const last = records[0];
  const value = task ? (drafts[task.id] ?? last?.answer ?? task.sentence) : '';
  const result = last?.answer === value ? last.result : undefined;
  const issues = result?.diagnostics ?? [];
  const session = book?.session ?? '';
  const id = task?.id ?? '';
  const flow = book?.workflow;
  const allowed =
    !flow ||
    (!flow.recoverable && flow.wait?.index === index && flow.wait.allowed.includes('submit'));
  const branch = (attempt_id: string) =>
    void dispatch({ action: 'branch', session, attempt_id, request_id: newId() });
  const missed = records.find((r) => r.result.status === 'failed');
  const mode = task?.mode ?? config.mode;
  function change(v: string) {
    setDrafts((old) => ({ ...old, [id]: v }));
  }
  const select = useCallback((i: number) => {
    setIndex(i);
    setDiff(false);
    setTab('Terminal');
    setFocus(undefined);
  }, []);
  const restore = useCallback(
    (data: Book) => {
      setBook(data);
      setDrafts({});
      select(
        data.workflow?.wait?.index ??
          Math.max(
            0,
            data.tasks.findIndex((t) => !t.done),
          ),
      );
      setStyle(data.settings?.target ? '使用目标词' : '自然');
      setConfig(
        data.settings ?? { ...defaults, level: data.preferred === 'cet6' ? 'cet6' : 'cet4' },
      );
    },
    [select],
  );
  useEffect(() => {
    let ok = true;
    const active = pages ? null : new URLSearchParams(location.search).get('session');
    void send({ action: 'open', session: active })
      .then((data) => {
        if (!ok) return undefined;
        restore(data);
        try {
          const saved: unknown = JSON.parse(localStorage.getItem(memory) ?? 'null');
          if (!pages && validSettings(saved)) setConfig(saved);
        } catch {
          /* A stale preference must not prevent resume. */
        }
        return undefined;
      })
      .catch((e: unknown) => {
        if (ok) setError(getErrorMessage(e));
      })
      .finally(() => {
        if (ok) setBusy('');
      });
    return () => {
      ok = false;
    };
  }, [memory, restore]);
  function configure(next: Partial<Settings>) {
    const updated = { ...config, ...next };
    setConfig(updated);
    try {
      localStorage.setItem(memory, JSON.stringify({ ...updated, target: '' }));
    } catch {
      /* Private browsing. */
    }
  }
  async function dispatch(command: Command, apply = false) {
    if (pending.current || busy) return;
    pending.current = true;
    setBusy(command.action);
    setError('');
    const stream = new AbortController();
    setEvents([]);
    const watchId =
      command.action === 'start' || command.action === 'branch' ? command.request_id : session;
    const timer = window.setTimeout(() => {
      if (!pages && watchId && command.action !== 'open')
        void watch(watchId, stream.signal, setEvents).catch(() => undefined);
    }, 220);
    try {
      const data = await send(command, flow);
      if (!pages && data.session && data.session !== session)
        window.history.replaceState(window.history.state, '', '/compiler?session=' + data.session);

      if (
        ['open', 'start', 'branch', 'recover', 'next', 'change_difficulty'].includes(command.action)
      )
        restore(data);
      else {
        setBook(data);
        if (command.action === 'reveal' && apply) {
          const solution = data.tasks[index]?.solution;
          if (solution) change(solution);
        }
        if (command.action === 'submit') {
          setTerminal(true);
          setDiff(!!data.records[0]?.result.rewrite);
          setTab('Terminal');
          setFocus(undefined);
        }
        if (command.action === 'hint' || command.action === 'reveal') setRight(true);
      }
    } catch (e) {
      setError(getErrorMessage(e));
    } finally {
      window.clearTimeout(timer);
      stream.abort();
      setEvents([]);
      pending.current = false;
      setBusy('');
    }
  }
  const start = () => void dispatch({ action: 'start', settings: config, request_id: newId() });
  const submit = () => {
    if (allowed && !busy && value.trim() && value.length <= 1200)
      void dispatch({
        action: 'submit',
        id,
        session,
        answer: value,
        style: mode === 'refactor' ? style : '自然',
        request_id: newId(),
      });
  };
  const reveal = () => void dispatch({ action: 'reveal', id, session });
  const quickFix = () => void dispatch({ action: 'reveal', id, session }, true);
  const progress =
    book?.tasks.filter((t) => t.done || t.revealed || t.outcome === 'skipped').length ?? 0;
  const different =
    book?.settings &&
    Object.keys(defaults).some((k) => isKey(defaults, k) && config[k] !== book.settings?.[k]);
  return (
    <main lang="zh-Hans" className="ec" data-light={light} aria-busy={!!busy}>
      <header className="ec-top">
        <h1>
          英语编译器 <small lang="en">English Compiler</small>
        </h1>
        <fieldset disabled={!!busy}>
          {!pages && (
            <>
              {' '}
              <select
                aria-label="词汇等级"
                value={config.level}
                onChange={(e) => {
                  if (isKey(levels, e.target.value)) configure({ level: e.target.value });
                }}
              >
                {options(levels)}
              </select>
              <select
                aria-label="任务难度"
                value={config.difficulty}
                onChange={(e) => {
                  if (isKey(difficulties, e.target.value))
                    configure({ difficulty: e.target.value });
                }}
              >
                {options(difficulties)}
              </select>
              <select
                aria-label="练习来源"
                value={config.source}
                onChange={(e) => {
                  if (isKey(sources, e.target.value)) configure({ source: e.target.value });
                }}
              >
                {options(sources)}
              </select>
              {config.mode === 'refactor' && (
                <input
                  aria-label="指定目标词"
                  maxLength={64}
                  placeholder="目标词（选填）"
                  value={config.target}
                  onChange={(e) => {
                    configure({ target: e.target.value.trim() });
                    if (e.target.value) setStyle('使用目标词');
                  }}
                />
              )}
            </>
          )}
          <button type="button" className="ec-start" onClick={start}>
            {busy === 'start' ? '正在出题…' : task ? '新建练习' : '开始练习'}
          </button>
        </fieldset>
        <button
          type="button"
          aria-label="设置"
          aria-expanded={settings}
          onClick={() => setSettings(!settings)}
        >
          <SettingOutlined />
        </button>
      </header>
      {settings && (
        <div className="ec-prefs">
          <label>
            字号{' '}
            <input
              type="range"
              min={15}
              max={26}
              value={size}
              onChange={(e) => setSize(Number(e.target.value))}
            />
            {size}
          </label>
          <label>
            <input type="checkbox" checked={light} onChange={(e) => setLight(e.target.checked)} />{' '}
            浅色工作区
          </label>
          {!pages && (
            <label>
              <input type="checkbox" checked={auto} onChange={(e) => setAuto(e.target.checked)} />{' '}
              Auto Difficulty · 仅建议
            </label>
          )}
        </div>
      )}
      <div className="ec-tools">
        <button
          type="button"
          aria-label="练习列表"
          aria-expanded={left}
          onClick={() => {
            setLeft(!left);
            if (matchMedia('(max-width:860px)').matches) {
              setLeft(true);
              requestAnimationFrame(() =>
                document.querySelector('.ec-list')?.scrollIntoView({ block: 'nearest' }),
              );
            }
          }}
        >
          {left ? <MenuFoldOutlined /> : <MenuUnfoldOutlined />}
        </button>
        {Object.entries(modes).map(([key, name]) => (
          <button
            type="button"
            disabled={!!busy}
            key={key}
            aria-pressed={config.mode === key}
            onClick={() => {
              if (isKey(modes, key)) {
                if (pages)
                  void dispatch({
                    action: 'start',
                    settings: { ...config, mode: key },
                    request_id: newId(),
                  });
                else configure({ mode: key, target: '' });
              }
            }}
          >
            {name}
          </button>
        ))}
        <span className="ec-count">{task && progress + ' / ' + book?.tasks.length}</span>
        <button
          type="button"
          aria-expanded={right}
          onClick={() => {
            setRight(!right);
            if (matchMedia('(max-width:860px)').matches) {
              setRight(true);
              requestAnimationFrame(() =>
                document.querySelector('.ec-info')?.scrollIntoView({ block: 'nearest' }),
              );
            }
          }}
        >
          提示
        </button>
      </div>
      {different && (
        <div className="ec-note">选项已更新，点击「新建练习」应用。当前练习仍可继续</div>
      )}
      {error && (
        <div role="alert" className="ec-note ec-error">
          {error}{' '}
          <button
            type="button"
            disabled={!!busy}
            onClick={() => void dispatch({ action: 'open', session: session || null })}
          >
            重新载入
          </button>
        </div>
      )}
      {book?.notice && <div className="ec-note">{book.notice}</div>}
      <div className="ec-frame" data-left={left} data-right={right}>
        {left && (
          <aside className="ec-list">
            <h2>当前练习</h2>
            {book?.tasks.map((t, i) => (
              <button
                type="button"
                className="ec-row"
                key={t.id}
                aria-current={i === index}
                onClick={() => select(i)}
                disabled={!!busy}
              >
                <span>{String(i + 1).padStart(2, '0')}</span>
                {t.word ?? '语境填空'}
                <small>
                  {t.done
                    ? '通过'
                    : t.revealed
                      ? '已看答案'
                      : t.outcome === 'skipped'
                        ? '已跳过'
                        : t.first === false
                          ? '待修正'
                          : '待完成'}
                </small>
              </button>
            ))}
            {!task && <p>新建练习后，可在这里切换题目</p>}
            {book?.tasks.some((t) => t.first === false) && (
              <details>
                <summary>本组错题</summary>
                {book.tasks.map(
                  (t, i) =>
                    t.first === false && (
                      <button
                        type="button"
                        key={t.id}
                        className="ec-row"
                        disabled={!!busy}
                        onClick={() => select(i)}
                      >
                        第 {i + 1} 题 · {t.done ? '已修正' : '待修正'}
                      </button>
                    ),
                )}
              </details>
            )}
            {missed && (
              <button
                type="button"
                className="ec-travel"
                disabled={!!busy}
                onClick={() => branch(missed.attempt_id)}
              >
                ↶ 从错题新建分支
              </button>
            )}
            <h2>练习记录</h2>
            {book?.history.map((h) => (
              <button
                type="button"
                className="ec-row"
                key={h.id}
                aria-current={session === h.id}
                disabled={!!busy}
                onClick={() => void dispatch({ action: 'open', session: h.id })}
              >
                <span>
                  {h.parent ? '↳ ' : ''}
                  {levels[h.settings.level]} · {modes[h.settings.mode]}
                  <br />
                  <small>
                    {h.date} · {h.status ? labels[h.status] : difficulties[h.settings.difficulty]}
                  </small>
                </span>
                <small>
                  {h.done}/{h.total}
                </small>
              </button>
            ))}
            {!book?.history.length && <p>暂无记录</p>}
          </aside>
        )}
        {left && <Resize edge="explorer" />}
        {right && <Resize edge="inspector" />}
        <section className="ec-main" data-terminal={terminal}>
          {task ? (
            <>
              <article className="ec-editor">
                <div className="ec-title">
                  <span>
                    {modes[mode]} / {String(index + 1).padStart(2, '0')}
                  </span>
                  <small>
                    {book?.settings && levels[book.settings.level]} ·{' '}
                    {book?.settings && difficulties[book.settings.difficulty]}
                    {task.offline ? ' · 词典原句' : ''}
                  </small>
                </div>
                <h2>
                  {mode === 'refactor' && value !== task.sentence
                    ? '润色自己的句子，保留原意'
                    : task.instruction}
                </h2>
                {task.requirements && (
                  <ul className="ec-requirements">
                    <li>
                      使用目标词 <b>{task.word}</b>
                    </li>
                    {task.requirements.map((r) => (
                      <li key={r}>{r}</li>
                    ))}
                  </ul>
                )}
                {task.choices?.length ? (
                  <div className="ec-choices">
                    {task.choices.map((c) => (
                      <button
                        type="button"
                        key={c}
                        disabled={!!busy}
                        onClick={() => change(value.replace('___', c))}
                      >
                        {c}
                      </button>
                    ))}
                  </div>
                ) : null}
                {mode === 'refactor' && (
                  <div className="ec-style">
                    {!pages && (
                      <>
                        {' '}
                        <select
                          aria-label="改写风格"
                          value={style}
                          onChange={(e) => {
                            setStyle(e.target.value);
                            setDiff(false);
                          }}
                        >
                          {['自然', '简洁', '口语', '正式', '学术', '使用目标词'].map((x) => (
                            <option key={x}>{x}</option>
                          ))}
                        </select>
                        <button
                          type="button"
                          disabled={!!busy}
                          onClick={() => {
                            change('');
                            setDiff(false);
                          }}
                        >
                          写自己的句子
                        </button>
                      </>
                    )}
                    {result?.rewrite && (
                      <button type="button" onClick={() => setDiff(!diff)}>
                        {diff ? '继续编辑' : '对比改写'}
                      </button>
                    )}
                  </div>
                )}
                <Suspense fallback={<p>正在加载编辑器…</p>}>
                  {diff && result?.rewrite ? (
                    <Diff before={value} after={result.rewrite} light={light} />
                  ) : (
                    <Editor
                      fix={allowed && mode === 'debug' && issues.length > 0 ? quickFix : undefined}
                      key={id}
                      value={value}
                      issues={issues}
                      focus={focus}
                      light={light}
                      busy={!!busy || !allowed}
                      size={size}
                      onChange={change}
                      run={submit}
                    />
                  )}
                </Suspense>
                <div className="ec-actions">
                  {allowed && (
                    <>
                      <button
                        type="button"
                        className="ec-run"
                        onClick={submit}
                        disabled={!value.trim() || !!busy || value.length > 1200}
                      >
                        <CaretRightOutlined />
                        {busy === 'submit'
                          ? '正在检查…'
                          : mode === 'unit'
                            ? 'Run Tests'
                            : mode === 'refactor'
                              ? 'Refactor'
                              : 'Compile'}
                      </button>
                      <button
                        type="button"
                        disabled={!!busy}
                        onClick={() => {
                          change(task.sentence);
                          setDiff(false);
                        }}
                      >
                        <ReloadOutlined /> 重置
                      </button>
                      <small>{value.length > 1200 ? '超过 1200 字符' : '⌘ / Ctrl + Enter'}</small>
                    </>
                  )}
                  {book && flow ? (
                    <FlowControls
                      key={flow.interrupt_id}
                      book={book}
                      index={index}
                      busy={!!busy}
                      run={(cmd) => void dispatch(cmd)}
                      select={select}
                    />
                  ) : (
                    <button
                      type="button"
                      disabled={!!busy}
                      onClick={() => {
                        if (index + 1 < (book?.tasks.length ?? 0)) select(index + 1);
                        else start();
                      }}
                    >
                      {index + 1 === (book?.tasks.length ?? 0) ? '新一组' : '下一题'}
                      <RightOutlined />
                    </button>
                  )}
                </div>
              </article>
              <div className="ec-terminal">
                {terminal && <Resize edge="terminal" />}
                <div className="ec-tabs">
                  {['Terminal', 'Problems', 'History'].map((t) => (
                    <button
                      type="button"
                      key={t}
                      aria-pressed={t === tab}
                      onClick={() => {
                        setTab(t);
                        setTerminal(true);
                      }}
                    >
                      {t}
                      {t === 'Problems' && issues.length ? ' · ' + issues.length : ''}
                    </button>
                  ))}
                  <button
                    type="button"
                    aria-expanded={terminal}
                    onClick={() => setTerminal(!terminal)}
                  >
                    {terminal ? '收起' : '展开'}
                  </button>
                </div>
                <div hidden={!terminal} className="ec-log" aria-live="polite">
                  {flow && tab === 'Terminal' && (
                    <div className="ec-trace">
                      <details open={!!events.length}>
                        <summary>
                          {labels[flow.status]}{' '}
                          {flow.wait?.outcome && labels[flow.wait.outcome]
                            ? ' · ' +
                              (flow.wait.outcome === 'failed'
                                ? '请修正'
                                : labels[flow.wait.outcome])
                            : ''}
                        </summary>
                        {(events.length ? events : flow.events).map((e, i) => (
                          <div key={i}>› {e}</div>
                        ))}
                      </details>
                    </div>
                  )}
                  {tab === 'History' ? (
                    records.length ? (
                      records.map((r, i) => (
                        <div key={r.attempt_id}>
                          <button
                            type="button"
                            key={i}
                            disabled={!!busy}
                            onClick={() => {
                              change(r.answer);
                              setDiff(false);
                            }}
                          >
                            {r.result.status} · {r.answer}
                            <br />
                            {r.result.feedback} {r.result.rewrite}
                          </button>
                          {r.result.status === 'failed' && (
                            <button
                              type="button"
                              className="ec-travel"
                              disabled={!!busy}
                              onClick={() => branch(r.attempt_id)}
                            >
                              ↶ 时间旅行 · 从这次错误新建分支
                            </button>
                          )}
                        </div>
                      ))
                    ) : (
                      '尚未提交'
                    )
                  ) : (
                    <>
                      {tab === 'Terminal' &&
                        (result ? (
                          <>
                            <strong className={result.status}>
                              {
                                {
                                  passed: 'COMPILATION SUCCESSFUL',
                                  failed: 'COMPILATION FAILED',
                                  needs_review: 'NEEDS REVIEW',
                                }[result.status]
                              }
                            </strong>{' '}
                            ·{' '}
                            {
                              { local: '本地校验', cache: '复用记录', model: '模型判断' }[
                                result.source
                              ]
                            }
                            <p>{result.feedback}</p>
                            {allowed && mode === 'debug' && issues.length > 0 && (
                              <button
                                type="button"
                                disabled={!!busy}
                                className="ec-fix"
                                onClick={quickFix}
                              >
                                Quick Fix · 应用参考答案
                              </button>
                            )}
                            {result.changes?.map((edit, i) => (
                              <div key={i} className="ec-change">
                                <span className="failed">{edit.before}</span> →{' '}
                                <span className="passed">{edit.after}</span>
                                <p>
                                  {edit.grammar ? '语法修正' : '风格优化'} · {edit.reason}
                                </p>
                                <p>
                                  语义 · {edit.meaning}　场合 · {edit.scene}
                                </p>
                              </div>
                            ))}
                            {mode === 'unit' ? (
                              <Tests result={result} />
                            ) : (
                              <div className="ec-checks">
                                {result.checks?.map((c) => (
                                  <span key={c.name} className={c.passed ? 'passed' : 'failed'}>
                                    {c.passed ? 'PASS' : 'FAIL'} · {c.name}
                                  </span>
                                ))}
                              </div>
                            )}
                          </>
                        ) : busy === 'submit' ? (
                          '检查语法与语境…'
                        ) : task.mode === 'compile' ? (
                          '替换 ___ 后提交完整句子，保留题干与标点'
                        ) : (
                          '编辑英文后提交检查'
                        ))}
                      {tab === 'Problems' && !issues.length && '当前没有已定位的问题'}
                      {issues.map((d, i) => {
                        const pos = position(value, d);
                        return (
                          <button
                            type="button"
                            key={i}
                            disabled={!pos}
                            onClick={() => setFocus({ ...d })}
                          >
                            <b>{d.code}</b> {pos && 'Ln ' + pos.line + ' · Col ' + pos.column}　
                            {d.message} {d.hint}
                          </button>
                        );
                      })}
                    </>
                  )}
                </div>
              </div>
            </>
          ) : (
            <div className="ec-empty">
              <small>English Compiler</small>
              <h2>
                {busy === 'open'
                  ? '正在恢复练习…'
                  : busy === 'start'
                    ? '正在准备练习…'
                    : {
                        compile: '把认识的词，放进句子里',
                        debug: '找出原句中的问题',
                        refactor: '换一种方式表达',
                        unit: '写一句经得起检验的英语',
                      }[config.mode]}
              </h2>
              <p>
                {levels[config.level]} · {difficulties[config.difficulty]} ·{' '}
                {sources[config.source]}
              </p>
              <p>点击「开始练习」从词库选题。输入时不调用模型，已完成的练习会保存在这里。</p>
            </div>
          )}
        </section>
        {right && (
          <aside className="ec-info">
            {book && (
              <WorkflowInspector book={book} busy={!!busy} run={(cmd) => void dispatch(cmd)} />
            )}
            <h2>AI Inspector</h2>
            {task?.word ? (
              <>
                <h3>
                  {task.word}{' '}
                  <button
                    type="button"
                    aria-label="播放发音"
                    onClick={() => speech.speak(task.word ?? '', true)}
                  >
                    <SoundOutlined />
                  </button>
                </h3>
                <p>{task.phonetic}</p>
                {task.meanings?.slice(0, 3).map((m, i) => (
                  <p key={i}>
                    {m.pos} {m.zh}
                  </p>
                ))}
                <p>{task.points?.join(' · ')}</p>
                {task.example && <p lang="en">{task.example}</p>}
              </>
            ) : (
              <p>答对或查看答案后，显示目标词、音标和例句</p>
            )}
            {task && (
              <Hints
                task={task}
                busy={!!busy || !allowed}
                reveal={reveal}
                hint={() =>
                  void dispatch({ action: 'hint', session, id, step: task.hints.length + 1 })
                }
              />
            )}
            {book && (
              <Analysis
                summary={book.summary}
                auto={auto}
                current={config.difficulty}
                apply={(difficulty) => configure({ difficulty })}
              />
            )}
          </aside>
        )}
      </div>
    </main>
  );
}
function Hints({
  task,
  busy,
  reveal,
  hint,
}: {
  task: Exercise;
  busy: boolean;
  reveal: () => void;
  hint: () => void;
}) {
  return (
    <>
      <h2>逐步提示 · {task.hints.length}/3</h2>
      {task.hints.map((h, i) => (
        <p key={i}>
          {i + 1}　{h}
        </p>
      ))}
      {task.solution ? (
        <>
          <h2>参考表达</h2>
          <p lang="en">{task.solution}</p>
          <p>{task.translation}</p>
          <p>{task.explanation}</p>
        </>
      ) : (
        <div className="ec-help">
          {task.hints.length < 3 && (
            <button type="button" disabled={busy} onClick={hint}>
              提示 {task.hints.length + 1}
            </button>
          )}
          <button type="button" disabled={busy} onClick={reveal}>
            查看答案
          </button>
        </div>
      )}
    </>
  );
}

import { createRoot } from 'react-dom/client';
import { createHashRouter, Link, Navigate, Outlet, useLocation } from 'react-router';
import { RouterProvider } from 'react-router/dom';
import { AppProviders } from '@/app/providers';
import { Brand } from '@/layouts/Brand';
import { PageNavigation } from '@/layouts/PrimaryNavigation';
import { World } from '@/pages/home/world/World';
import { Backdrop } from '@/shared/space/Backdrop';
import { http } from '@/shared/api/http';
import { GithubOutlined, ArrowRightOutlined } from '@ant-design/icons';
import { compiler, runs } from './compiler';
import { dialogue, games } from './dialogue';
import { memory, vocab } from './words';
import { clearDemo } from './storage';
import '@/styles/tokens.css';
import '@/styles/global.css';
import './pages.css';

// Shared by the GitHub Pages and Vercel demo builds. No login, API forwarding or server tokens.
http.raw.defaults.adapter = async (config) => {
  const path = config.url ?? '';
  const parsed: unknown = typeof config.data === 'string' ? JSON.parse(config.data) : {};
  const body = parsed && typeof parsed === 'object' ? parsed : {};
  const params: unknown = config.params;
  const review =
    !!params && typeof params === 'object' && 'review' in params && params.review === true;
  try {
    let data: unknown;
    if (path.startsWith('/compiler/')) data = compiler(path, body);
    else if (path.startsWith('/listening'))
      data = await (await import('./listening')).listening(path, body);
    else if (path.startsWith('/practice/')) data = dialogue(path, body);
    else if (path.startsWith('/vocab/')) data = vocab(path, review, body);
    else throw Error('该操作需要自托管版本。');
    return {
      config,
      headers: {},
      status: 200,
      statusText: 'OK',
      data: { code: 'OK', message: '', request_id: 'demo', data },
    };
  } catch (error) {
    return {
      config,
      headers: {},
      status: 400,
      statusText: 'Error',
      data: {
        code: 'DEMO_ERROR',
        message: error instanceof Error ? error.message : '请重新打开练习。',
        request_id: 'demo',
      },
    };
  }
};
const repo = 'https://github.com/GliangYan/E-study';
const entries = [
  {
    code: 'compiler',
    name: '英语编译器',
    path: '/compiler',
    description: '修改订位句子里的错误，逐步查看提示，从错题新建分支。',
  },
  {
    code: 'practice:dialogue:view',
    name: '情景对话',
    path: '/practice',
    description: '选一段四轮剧本，听台词、选回应，逐句复盘。',
  },
  {
    code: 'practice:listening:view',
    name: '情景听力',
    path: '/listening',
    description: '扮演服务员，听英语录音，完成随机组合的订单。',
  },
  {
    code: 'vocab:study:view',
    name: '单词学习',
    path: '/vocab/study',
    description: '跟写、拼写、听写、默写，每组七个场景词。',
  },
  {
    code: 'review',
    name: '猫咪复习',
    path: '/vocab/review',
    description: '看释义或听发音，和小猫一起敲出单词，再练错词。',
  },
].map((e) => ({ ...e, key: e.path, children: [], icon: '' }));

export function Home() {
  const history = games();
  const active = history.find((g) => g.session.status === 'active');
  const results = runs().flatMap((r) => r.tasks);
  const count = new Set(memory().map((e) => e.word_id)).size;
  const completed = history.filter((g) => g.session.status === 'completed');
  const progress = [
    results.filter((t) => t.done).length + ' 题通过',
    completed.length + ' 局完成',
    count + ' 个词练过',
  ];
  return (
    <main>
      <World
        onToday={() =>
          document.getElementById('demo-today')?.scrollIntoView({ behavior: 'smooth' })
        }
      >
        <aside className="demo-summary" aria-label="本机学习记录">
          <h2>我的进度</h2>
          {progress.map((p) => (
            <p key={p}>{p}</p>
          ))}
          {!active && (
            <Link to="/compiler">
              开始语法练习 <ArrowRightOutlined />
            </Link>
          )}
          {active && (
            <Link to={'/practice/' + active.session.id}>
              继续{active.session.topic} <ArrowRightOutlined />
            </Link>
          )}
        </aside>
      </World>
      <section id="demo-today">
        <h1>今日任务</h1>
        <p>免登录体验 · 练习记录仅保存在当前浏览器，使用预置题目和本地判题。</p>
        <div className="demo-list">
          {entries.map((e, i) => (
            <Link key={e.key} to={i === 1 && active ? '/practice/' + active.session.id : e.path}>
              <span>0{i + 1}</span>
              <strong>{i === 1 && active ? '继续' + active.session.topic : e.name}</strong>
              <span>{e.description}</span>
              <ArrowRightOutlined />
            </Link>
          ))}
        </div>
        <footer>
          <a href={repo + '#快速开始'}>自托管完整版 ↗</a>
          <button
            type="button"
            onClick={() => {
              if (confirm('清除本浏览器中的练习记录、错词和收藏？')) clearDemo();
            }}
          >
            清除体验记录
          </button>
        </footer>
      </section>
    </main>
  );
}
export function Layout() {
  const { pathname } = useLocation();
  const home = pathname === '/home';
  return (
    <div className={'app-shell demo-shell ' + (home ? 'space-shell' : 'learning-shell')}>
      {!home && <Backdrop kind="orbit" />}
      <header className="app-header">
        <Link to="/home" className="app-brand">
          <Brand />
        </Link>
        {!home && <PageNavigation key={pathname} entries={entries} />}
        <span className="demo-label">在线体验</span>
        <a
          className="demo-source"
          href={repo}
          target="_blank"
          rel="noreferrer"
          aria-label="GitHub 源码"
        >
          <GithubOutlined />
          <span> GitHub</span>
        </a>
      </header>
      <div className="app-body">
        <div className="app-content">
          <Outlet context={entries} />
        </div>
      </div>
      <output className="demo-temporary">浏览器存储不可用，刷新后记录可能丢失。</output>
    </div>
  );
}
const router = createHashRouter([
  {
    path: '/',
    Component: Layout,
    children: [
      { path: 'home', Component: Home },
      {
        path: 'compiler',
        lazy: async () => ({
          Component: (await import('@/pages/compiler/CompilerPage')).CompilerPage,
        }),
      },
      { path: 'listening/:id?', lazy: () => import('@/pages/listening/ListeningPage') },
      {
        path: 'practice/:id?',
        lazy: async () => ({
          Component: (await import('@/pages/practice/PracticePage')).PracticePage,
        }),
      },
      {
        path: 'vocab/study',
        lazy: async () => ({ Component: (await import('@/pages/vocab/StudyPage')).StudyPage }),
      },
      {
        path: 'vocab/review',
        lazy: async () => ({
          Component: (await import('@/pages/vocab/review/ReviewPage')).ReviewPage,
        }),
      },
      { path: '*', element: <Navigate to="/home" replace /> },
    ],
  },
]);
router.subscribe((state) => {
  if (state.navigation.state === 'idle') window.scrollTo(0, 0);
});
const root = document.getElementById('root');
if (!root) throw Error('Missing #root');
createRoot(root).render(
  <AppProviders>
    <RouterProvider router={router} />
  </AppProviders>,
);

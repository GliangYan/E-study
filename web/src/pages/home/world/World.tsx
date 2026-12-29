import { PrimaryNavigation } from '@/layouts/PrimaryNavigation';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { useNavigate, useOutletContext } from 'react-router';
import { PauseOutlined, CaretRightOutlined, ReloadOutlined, DownOutlined } from '@ant-design/icons';
import { isFolder, type SidebarEntry } from '@/layouts/sidebar';
import type { createScene } from './scene';
import './world.css';

const english: Record<string, string> = {
  'practice:listening:view': 'Listening',
  'practice:dialogue:view': 'Conversation',
  'vocab:study:view': 'Vocabulary',
  compiler: 'English Compiler',
  'system:manage:view': 'Administration',
  'vocab:dictionary:view': 'Dictionaries',
};

export function World({ onToday, children }: { onToday: () => void; children: ReactNode }) {
  const entries = useOutletContext<SidebarEntry[]>();
  const navigate = useNavigate();
  const canvas = useRef<HTMLCanvasElement>(null);
  const labels = useRef<(HTMLElement | null)[]>([]);
  const scene = useRef<Awaited<ReturnType<typeof createScene>>>(undefined);
  const [ready, setReady] = useState(false);
  const [open, setOpen] = useState(-1);
  const [hot, setHot] = useState(-1);
  const [reduced] = useState(
    () => window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false,
  );
  const [paused, setPaused] = useState(reduced);
  const [supported, setSupported] = useState(() => typeof WebGL2RenderingContext !== 'undefined');
  // A deep link may open the calendar below the fold. Defer the full asset pack.
  const [seen, setSeen] = useState(false);
  useEffect(() => {
    const element = canvas.current;
    if (!element || !supported || seen) return undefined;
    const observer = new IntersectionObserver(
      ([entry]) => {
        if (entry?.isIntersecting) setSeen(true);
      },
      { rootMargin: '-1px 0px' },
    );
    observer.observe(element);
    return () => observer.disconnect();
  }, [supported, seen]);
  useEffect(() => {
    const element = canvas.current;
    if (!supported || !seen || !element) return undefined;
    const controller = new AbortController();
    const { signal } = controller;
    const failed = () => {
      if (!signal.aborted) setSupported(false);
    };
    element.addEventListener('webglcontextlost', failed, { signal });
    void import('./scene')
      .then(({ createScene }) =>
        createScene(
          element,
          signal,
          reduced,
          labels.current.slice(0, entries.length),
          entries.map(isFolder),
          setHot,
          (index) => {
            const entry = entries[index];
            if (!entry || signal.aborted) return;
            if (entry.path) void navigate(entry.path);
            else setOpen(index);
          },
        ),
      )
      .then((value) => {
        if (value && !signal.aborted) {
          scene.current = value;
          setReady(true);
        }
        return value;
      })
      .catch(failed);
    return () => {
      controller.abort();
      scene.current = undefined;
    };
  }, [reduced, supported, seen, entries, navigate]);

  useEffect(() => {
    if (ready) scene.current?.focus(open);
  }, [ready, open]);

  return (
    <section
      className={supported ? 'cosmos' : 'cosmos cosmos-fallback'}
      aria-label="语言，通向世界的阶梯"
    >
      {supported && (
        <canvas
          ref={canvas}
          aria-label="左键或单指拖动环绕，右键平移，滚轮或双指缩放，移动鼠标展开阶梯"
        />
      )}
      <header>
        <p>语言，通向世界的阶梯</p>
        <div lang="en">A Stairway to the World</div>
      </header>
      {children}
      <PrimaryNavigation
        entries={entries}
        open={open}
        setOpen={setOpen}
        hot={hot}
        sceneRef={supported && ready ? scene : undefined}
      />
      {supported &&
        entries.map((entry, i) => (
          <span
            key={entry.key}
            className="stone-caption"
            aria-hidden="true"
            ref={(el) => {
              labels.current[i] = el;
            }}
          >
            <span>
              {entry.name}
              {english[entry.code] && <small lang="en">{english[entry.code]}</small>}
            </span>
          </span>
        ))}
      {supported && !ready && <output>正在载入地球…</output>}
      <a
        className="cosmos-credit"
        href={import.meta.env.BASE_URL + 'world/credits.txt'}
        target="_blank"
        rel="noreferrer"
      >
        ESO / S. Brunier
      </a>
      <footer>
        {supported && ready && (
          <>
            <div className="cosmos-hint">
              <svg
                viewBox="0 0 24 24"
                width="20"
                height="20"
                stroke="currentColor"
                fill="none"
                strokeWidth="1.6"
                aria-hidden="true"
              >
                <rect width="14" height="21" x="5" y="1.5" rx="7" />
                <path d="M12 6v4" />
              </svg>
              <span>拖动环绕 · 滚轮缩放</span>
              {entries.length > 0 && (
                <button type="button" onClick={() => scene.current?.activity()}>
                  展开阶梯
                </button>
              )}
            </div>
            <div className="cosmos-tools">
              <button type="button" aria-label="重置视角" onClick={() => scene.current?.reset()}>
                <ReloadOutlined />
                <span>重置视角</span>
              </button>
              <button
                type="button"
                aria-label={paused ? '播放地球动画' : '暂停地球动画'}
                onClick={() => {
                  scene.current?.play(paused);
                  setPaused(!paused);
                }}
              >
                {paused ? <CaretRightOutlined /> : <PauseOutlined />}
                <span>{paused ? '播放' : '暂停'}</span>
              </button>
            </div>
          </>
        )}
        <button type="button" className="cosmos-today" aria-label="查看今日任务" onClick={onToday}>
          今日任务 <DownOutlined />
        </button>
      </footer>
    </section>
  );
}

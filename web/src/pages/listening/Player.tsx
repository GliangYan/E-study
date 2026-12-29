import { useEffect, useRef, useState } from 'react';
import {
  CaretRightOutlined,
  PauseOutlined,
  ReloadOutlined,
  SoundOutlined,
} from '@ant-design/icons';
import { asset, empty, read, store, type Aid } from './progress';

type Props = {
  src: string;
  auto: boolean;
  heard: boolean;
  onEnd: () => void;
  storage: string;
  onChoice: (i: number) => void;
  disabled: boolean;
};

export function Player({ src, auto, heard, onEnd, storage, onChoice, disabled }: Props) {
  const [backup, setBackup] = useState(false);
  const [initial] = useState({ auto, heard });
  const [rate, setRate] = useState(() => read(storage + '.rate', 1));
  const [volume, setVolume] = useState(() => read(storage + '.volume', 1));
  const [status, setStatus] = useState<
    'idle' | 'loading' | 'playing' | 'paused' | 'failed' | 'blocked' | 'ended'
  >('idle');
  const audio = useRef<HTMLAudioElement | null>(null);
  const newPlay = useRef(true);
  const active = useRef(false);
  const play = useRef<(replay?: boolean, alternate?: boolean) => void>(() => {});
  const aidKey = storage + '.' + src;
  useEffect(() => {
    const el = new Audio(asset(src));
    audio.current = el;
    el.volume = read(storage + '.volume', 1);
    el.playbackRate = read(storage + '.rate', 1);
    let live = true;
    let attempt = 0;
    function pause() {
      active.current = false;
      el.pause();
      if (live && !el.ended) setStatus('paused');
    }
    const hidden = () => {
      if (document.hidden && active.current) pause();
    };
    const fail = () => {
      if (live) {
        active.current = false;
        setStatus('failed');
      }
    };
    el.onerror = fail;
    el.onpause = () => {
      if (live && active.current && !el.ended) {
        active.current = false;
        setStatus('paused');
      }
    };
    el.onwaiting = () => {
      if (active.current) setStatus('loading');
    };
    el.onplaying = () => {
      if (!active.current || document.hidden) {
        pause();
        return;
      }
      const aid = read(aidKey, initial.heard ? { plays: 1, slow: false } : empty);
      store(aidKey, {
        plays: aid.plays + Number(newPlay.current),
        slow: aid.slow || el.playbackRate < 1,
      });
      newPlay.current = false;
      setStatus('playing');
    };

    play.current = (replay = false, alternate) => {
      if (document.hidden) return;
      if (alternate !== undefined) {
        setBackup(alternate);
        el.src = asset(alternate ? src.replace(/\.wav$/, '.m4a') : src);
      } else if (el.error) el.load();
      if (replay || el.ended) {
        el.currentTime = 0;
        newPlay.current = true;
      }
      active.current = true;
      setStatus('loading');
      el.playbackRate = read(storage + '.rate', 1);
      const token = ++attempt;
      void el.play().catch((err: unknown) => {
        if (!live || !active.current || attempt !== token) return;
        if (
          (err instanceof Error || err instanceof DOMException) &&
          err.name === 'NotAllowedError'
        ) {
          active.current = false;
          setStatus('blocked');
        } else fail();
      });
    };
    const stop = () => {
      if (active.current) pause();
    };
    window.addEventListener('pagehide', stop);
    document.addEventListener('visibilitychange', hidden);
    if (initial.auto && !initial.heard) play.current();
    return () => {
      live = false;
      active.current = false;
      el.onpause = el.onended = el.onplaying = el.onerror = el.onwaiting = null;
      el.pause();
      el.removeAttribute('src');
      el.load();
      audio.current = null;
      window.removeEventListener('pagehide', stop);
      document.removeEventListener('visibilitychange', hidden);
    };
    // The player is keyed by the step. Resynchronising the same receipt must never restart it.
  }, [aidKey, src, storage, initial]);
  useEffect(() => {
    const el = audio.current;
    if (el)
      el.onended = () => {
        active.current = false;
        newPlay.current = true;
        setStatus('ended');
        if (!heard) onEnd();
      };
    function keys(e: KeyboardEvent) {
      if (
        e.repeat ||
        e.altKey ||
        e.ctrlKey ||
        e.metaKey ||
        (e.target instanceof HTMLElement &&
          e.target.closest('input,textarea,select,[contenteditable=true]'))
      )
        return;
      if (e.code === 'Space') {
        e.preventDefault();
        toggle();
      } else if (/^[123]$/.test(e.key)) onChoice(Number(e.key) - 1);
    }
    window.addEventListener('keydown', keys);
    return () => window.removeEventListener('keydown', keys);
  });
  function toggle() {
    if (disabled) return;
    if (active.current) {
      active.current = false;
      audio.current?.pause();
      setStatus('paused');
    } else play.current();
  }
  const label = {
    idle: '播放',
    loading: '暂停',
    playing: '暂停',
    paused: '继续',
    ended: '播放',
    failed: '重试播放',
    blocked: '点击播放',
  }[status];
  return (
    <section className="ls-player" aria-label="语音播放器">
      <div className="ls-row">
        <SoundOutlined />
        <strong aria-live="polite">
          {
            {
              idle: heard ? '已听完' : '等待播放',
              loading: '正在加载',
              playing: '播放中',
              paused: '已暂停',
              ended: '已听完',
              failed: '语音不可用',
              blocked: '浏览器已阻止自动播放',
            }[status]
          }
        </strong>
        <label>
          音量{' '}
          <input
            aria-label="音量"
            type="range"
            min="0"
            max="1"
            step=".05"
            value={volume}
            onChange={(e) => {
              const v = Number(e.target.value);
              setVolume(v);
              store(storage + '.volume', v);
              if (audio.current) audio.current.volume = v;
            }}
          />
        </label>
      </div>
      <div className="ls-controls">
        <button type="button" onClick={toggle} disabled={disabled}>
          {status === 'playing' || status === 'loading' ? (
            <PauseOutlined aria-hidden="true" />
          ) : (
            <CaretRightOutlined aria-hidden="true" />
          )}
          {label}
        </button>
        <button type="button" disabled={disabled} onClick={() => play.current(true)}>
          <ReloadOutlined aria-hidden="true" />
          重听
        </button>
        <button
          type="button"
          disabled={disabled}
          aria-pressed={rate < 1}
          onClick={() => {
            const next = rate === 1 ? 0.8 : 1;
            setRate(next);
            store(storage + '.rate', next);
            if (audio.current) audio.current.playbackRate = next;
            if (status === 'playing' && next < 1)
              store(aidKey, { ...read<Aid>(aidKey, empty), slow: true });
          }}
        >
          {rate === 1 ? '原速' : '0.8 倍慢速'}
        </button>
      </div>
      {status === 'failed' && (
        <div role="alert">
          {src.endsWith('.wav') && (
            <button type="button" onClick={() => play.current(false, !backup)}>
              {backup ? '切回原音源' : '切换备用音源'}
            </button>
          )}
          <p>若此版本资源已下线，可保留进度退出并重新开始。</p>
        </div>
      )}
    </section>
  );
}

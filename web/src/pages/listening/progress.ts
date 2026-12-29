import { useCallback, useEffect, useRef, useState } from 'react';
import { newId } from '@/shared/id';
import { request, useAccount, type Listening, type Move } from '@/shared/api/listening';
import { getErrorMessage } from '@/shared/api/envelope';

export const asset = (path: string) => import.meta.env.BASE_URL + path;
const fallback = new Map<string, string>();
export function store(key: string, value: unknown) {
  const raw = JSON.stringify(value);
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, raw);
    fallback.delete(key);
  } catch {
    fallback.set(key, raw);
  }
}
export function read<T>(key: string, initial: T): T {
  try {
    const raw = fallback.get(key) ?? localStorage.getItem(key);
    // oxlint-disable-next-line typescript/no-unsafe-type-assertion -- private versioned client checkpoint
    return raw ? (JSON.parse(raw) as T) : initial;
  } catch {
    return initial;
  }
}
export type Aid = { plays: number; slow: boolean };
export const empty: Aid = { plays: 0, slow: false };
export function command(s: Listening, action: Move['action'], choice?: string, aid = empty): Move {
  return {
    request_id: newId(),
    action,
    choice,
    step: s.prompt.field.id,
    revision: s.revision,
    replays: Math.max(0, aid.plays - 1),
    slow: aid.slow,
  };
}

// Always query before replaying an unacknowledged write. A higher revision can
// belong to another tab, in which case that receipt wins without another POST.
export async function reconcile(id: string, pending: Move | null) {
  let s = await request(id);
  if (!pending || s.revision !== pending.revision || s.done || s.prompt.field.id !== pending.step)
    return s;
  if (pending.action === 'answer' && !s.heard) s = await request(id, command(s, 'heard'));
  if (s.revision !== pending.revision || (pending.action === 'heard' && s.heard)) return s;
  return request(id, pending);
}

export function useProgress(id: string, autoStart: boolean) {
  const account = useAccount();
  const key =
    (account === undefined ? 'estudy.pages.v1.' : 'estudy.' + account + '.') + 'listening.v1.' + id;
  const [session, setSession] = useState<Listening>();
  const [pending, setPending] = useState(() => read<Move | null>(key, null));
  const [error, setError] = useState('');
  const [autoRevision, setAutoRevision] = useState(autoStart ? 0 : -1);
  const sequence = useRef(0);
  const lock = useRef(pending);
  const alive = useRef(false);
  const sync = useCallback(
    async (move?: Move) => {
      const generation = ++sequence.current;
      setError('');
      const saved = move ?? lock.current ?? read<Move | null>(key, null);
      try {
        const latest = move ? await request(id, move) : await reconcile(id, saved);
        if (!alive.current || generation !== sequence.current) return;
        if (
          saved &&
          saved.revision === latest.revision &&
          !(saved.action === 'heard' && latest.heard)
        )
          throw Error('未确认提交，请同步进度。');
        if (saved && read<Move | null>(key, null)?.request_id === saved.request_id)
          store(key, null);
        lock.current = null;
        setPending(null);
        setSession(latest);
        if (move?.action === 'next' && !document.hidden) setAutoRevision(move.revision + 1);
        if (saved) store(key + '.sync', latest.revision);
      } catch (e) {
        if (alive.current && generation === sequence.current) setError(getErrorMessage(e));
      }
    },
    [id, key],
  );
  useEffect(() => {
    alive.current = true;
    const refresh = () => void sync();
    const changed = (e: StorageEvent) => {
      if (e.key === key + '.sync') refresh();
    };
    refresh();
    window.addEventListener('online', refresh);
    window.addEventListener('focus', refresh);
    window.addEventListener('storage', changed);
    return () => {
      alive.current = false;
      window.removeEventListener('online', refresh);
      window.removeEventListener('focus', refresh);
      window.removeEventListener('storage', changed);
    };
  }, [key, sync]);
  function submit(m: Move) {
    // A local ended event also unlocks selection while offline. The saved
    // answer supersedes the pending "heard" message and syncs both in order.
    const previous = lock.current ?? read<Move | null>(key, null);
    if (previous && !(previous.action === 'heard' && m.action === 'answer')) {
      if (!lock.current) {
        lock.current = previous;
        setPending(previous);
        void sync();
      }
      return;
    }
    lock.current = m;
    store(key, m);
    setPending(m);
    void sync(previous ? undefined : m);
  }
  const localHeard = pending?.action === 'heard' && session?.revision === pending.revision;
  return {
    session: localHeard && session ? { ...session, heard: true } : session,
    key,
    pending: localHeard ? null : pending,
    error,
    submit,
    auto: session?.revision === autoRevision,
    retry: () => void sync(),
  };
}

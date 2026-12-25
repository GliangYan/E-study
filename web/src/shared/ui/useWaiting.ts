import { useEffect, useState } from 'react';

/**
 * A wait the backend has asked for, counted down.
 *
 * `waitFor(seconds)` starts one; `secondsLeft` says how much of it is left,
 * moving once a second while there is any. What waits is a moment in time,
 * not a number of ticks, so a tab that was asleep in the background wakes up
 * to the truth and not to where it dozed off.
 */
export function useWaiting() {
  const [waitUntil, setWaitUntil] = useState<number | null>(null);
  const [now, setNow] = useState(0);
  const waiting = waitUntil !== null;

  useEffect(() => {
    if (!waiting) return undefined;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [waiting]);

  const secondsLeft = waitUntil === null ? 0 : Math.max(0, Math.ceil((waitUntil - now) / 1000));
  const waitFor = (seconds: number): void => {
    const startedAt = Date.now();
    setNow(startedAt);
    setWaitUntil(startedAt + seconds * 1000);
  };

  return { secondsLeft, waitFor };
}

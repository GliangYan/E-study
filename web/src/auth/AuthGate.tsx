import { useEffect } from 'react';
import { Outlet } from 'react-router';

import { FullscreenNotice } from '@/shared/ui/FullscreenNotice';

import { useAuthStore } from './store';

/**
 * The first thing every page goes through. It finds out whether the browser's
 * cookie still opens a session, and shows nothing but a notice until it knows:
 * a page drawn for the wrong answer would flash and be replaced.
 */
export function AuthGate() {
  const status = useAuthStore((state) => state.status);

  useEffect(() => {
    // Once, when the application opens. Asking again would change nothing:
    // `restore` returns at once once the answer is known.
    void useAuthStore.getState().restore();
  }, []);

  return status === 'restoring' ? <FullscreenNotice>正在加载…</FullscreenNotice> : <Outlet />;
}

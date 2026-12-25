import { Navigate } from 'react-router';

import { HOME_PATH, LOGIN_PATH } from '@/auth/destination';
import { useAuthStore } from '@/auth/store';
import { FullscreenNotice } from '@/shared/ui/FullscreenNotice';

/** Where `/` goes: home for whoever is signed in, the sign-in page for everybody else. */
export function Entry() {
  const signedIn = useAuthStore((state) => state.status === 'authenticated');
  return <Navigate to={signedIn ? HOME_PATH : LOGIN_PATH} replace />;
}

/** Shown while the first page's code is still on its way, so that the first paint is not blank. */
export function Loading() {
  return <FullscreenNotice>正在加载…</FullscreenNotice>;
}

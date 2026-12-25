import { Navigate, Outlet, useLocation } from 'react-router';

import { LOGIN_PATH, PASSWORD_PATH } from './destination';
import { useAuthStore } from './store';

/**
 * Everything behind the sign-in. A visitor is sent to sign in and brought
 * back to where they were going; a user still on an initial password is held
 * at the page where it is changed, because the backend answers little else
 * for them.
 */
export function RequireAuth() {
  const status = useAuthStore((state) => state.status);
  const mustChangePassword = useAuthStore((state) => state.user?.must_change_password === true);
  const { pathname, search } = useLocation();
  // Where they were going, as a query parameter for the page that sends them back.
  const from = encodeURIComponent(pathname + search);

  if (status === 'restoring') return null;
  if (status === 'anonymous') {
    return <Navigate to={`${LOGIN_PATH}?from=${from}`} replace />;
  }
  if (mustChangePassword && pathname !== PASSWORD_PATH) {
    return <Navigate to={`${PASSWORD_PATH}?from=${from}`} replace />;
  }
  return <Outlet />;
}

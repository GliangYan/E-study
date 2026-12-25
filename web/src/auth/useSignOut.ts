import { useQueryClient } from '@tanstack/react-query';

import { logout } from '@/shared/api/auth';
import { isApiError } from '@/shared/api/envelope';

import { useAuthStore } from './store';

/**
 * Signs the user out: ends the session on the backend first, so that it lets
 * go of the cookie it gave this browser, and only then forgets the user here
 * and everything fetched for them.
 *
 * Rejects when the backend could not be told. The session may still be open
 * then, and this browser would walk straight back into it on the next load,
 * so the page must not pretend otherwise — except when the backend answers
 * that there is no session left to end.
 */
export function useSignOut(): () => Promise<void> {
  const queryClient = useQueryClient();

  return async () => {
    try {
      await logout();
    } catch (error) {
      if (!isApiError(error) || error.status !== 401) throw error;
    }
    // Nothing fetched for this user may be shown to the next one.
    queryClient.clear();
    useAuthStore.getState().signOut();
  };
}

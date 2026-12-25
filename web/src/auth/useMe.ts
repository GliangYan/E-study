import { useQuery } from '@tanstack/react-query';

import { fetchMe } from '@/shared/api/auth';

/** Where the answer of `/auth/me` is kept, for whoever reads it and whoever has a newer one. */
export const ME_QUERY_KEY = ['me'] as const;

/**
 * Who is signed in, as the backend tells it now rather than as it was at
 * sign-in: a role, a display name or a password flag may have changed since.
 */
export function useMe() {
  return useQuery({ queryKey: ME_QUERY_KEY, queryFn: () => fetchMe() });
}

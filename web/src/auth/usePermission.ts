import { useMemo } from 'react';

import type { DataScope } from '@/shared/api/types';

import { useAuthStore } from './store';

/** What the super administrator holds instead of a list: everything, including what is added later. */
export const WILDCARD = '*';

/** What the signed-in user may do, by permission code. */
export function usePermission(): {
  has(code: string): boolean;
  isSuperuser: boolean;
  /** Whose rows the user gets to see. */
  dataScope: DataScope;
} {
  const user = useAuthStore((state) => state.user);

  return useMemo(() => {
    const permissions = user?.permissions;
    // The backend says it two ways: a flag on the user, and the wildcard in
    // the list. Either is enough for the other to be a mistake.
    const isSuperuser = user?.is_superuser === true || permissions?.includes(WILDCARD) === true;
    return {
      isSuperuser,
      dataScope: user?.data_scope ?? 'SELF',
      has: (code: string) => isSuperuser || permissions?.includes(code) === true,
    };
  }, [user]);
}

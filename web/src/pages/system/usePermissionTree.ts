import { useQuery } from '@tanstack/react-query';

import { PERMISSIONS_KEY } from '@/shared/api/keys';
import { fetchPermissionTree } from '@/shared/api/permissions';

/**
 * The whole tree of permissions, asked for when something first needs to
 * show it — a form that gives some, a page that edits them — and kept after
 * that, so a second dialog does not ask again.
 */
export function usePermissionTree({ enabled = true }: { enabled?: boolean } = {}) {
  return useQuery({ queryKey: PERMISSIONS_KEY, queryFn: () => fetchPermissionTree(), enabled });
}

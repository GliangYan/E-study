import type { ReactNode } from 'react';

import { usePermission } from './usePermission';

/**
 * Shows what it wraps to whoever holds `code`, and renders nothing to anybody
 * else: the third place a permission is enforced, after the route and the menu.
 *
 * A convenience and nothing more. The backend refuses the call all the same
 * when a page finds a way to make it; what this keeps off the page is a button
 * that can only end in "没有权限".
 */
export function Can({ code, children }: { code: string; children: ReactNode }) {
  const permission = usePermission();

  return permission.has(code) ? children : null;
}

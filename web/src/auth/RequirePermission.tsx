import type { ReactNode } from 'react';

import { ForbiddenPage } from '@/pages/ForbiddenPage';

import { usePermission } from './usePermission';

/**
 * A page that needs a permission. Typed into the address bar or linked from
 * an old bookmark, it shows the forbidden page to whoever lacks it. The menu
 * does not offer it to them in the first place; and the backend refuses the
 * page's requests regardless, which is what makes this no more than courtesy.
 */
export function RequirePermission({ code, children }: { code: string; children: ReactNode }) {
  const permission = usePermission();

  return permission.has(code) ? children : <ForbiddenPage />;
}

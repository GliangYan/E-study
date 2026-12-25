import type { PermissionNode } from '@/shared/api/types';

function permissionsByCode(
  permissions: PermissionNode[],
  byCode = new Map<string, PermissionNode>(),
): Map<string, PermissionNode> {
  for (const permission of permissions) {
    byCode.set(permission.code, permission);
    permissionsByCode(permission.children, byCode);
  }
  return byCode;
}

/**
 * Of the codes a role is said to hold, the ones that can be given: in the
 * tree, and switched on.
 *
 * The rest is left out — of what is shown as ticked, and of what is sent.
 * A permission that has been switched off since the role was given it cannot
 * be unticked by anybody, and the backend would refuse the whole list for it.
 */
export function giveableCodes(tree: PermissionNode[], codes: string[]): string[] {
  const byCode = permissionsByCode(tree);
  return codes.filter((code) => byCode.get(code)?.enabled === true);
}

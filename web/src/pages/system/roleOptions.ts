import type { RoleView } from '@/shared/api/types';

/**
 * The roles as a menu of them offers each one: by its number, under its name,
 * and not there to be given while it is switched off — the backend refuses a
 * role that is off, and a choice that can only be refused is no choice.
 */
export function roleOptions(
  roles: RoleView[],
): { value: number; label: string; disabled: boolean }[] {
  return roles.map((role) => ({ value: role.id, label: role.name, disabled: !role.enabled }));
}

import type { CreateRole, RoleView, SetPermissions, UpdateRole } from './types';

import { http } from './http';

// The administration of roles. Shapes come from `types.ts`, which names what
// the interface document says; nothing is described here.

/** The role that holds every permission, and whose permissions are nobody's to give (`permission/seed.rs` on that side). */
export const SUPER_ADMINISTRATOR_ROLE = 'super_admin';

/** Every role there is, with the permissions each holds. There is no paging to it: there are not that many. */
export function fetchRoles(): Promise<RoleView[]> {
  return http.get<RoleView[]>('/system/roles');
}

/** Makes a role. Its code is its own for good, and cannot be one that was ever used. */
export function createRole(input: CreateRole): Promise<RoleView> {
  return http.post<RoleView>('/system/roles', input);
}

/** Changes what a role is called, how far it reaches, and whether it is switched on. Never its code. */
export function updateRole(id: number, input: UpdateRole): Promise<RoleView> {
  return http.put<RoleView>(`/system/roles/${id}`, input);
}

/** Makes the role grant exactly these permissions, from the next request of whoever holds it. */
export function setRolePermissions(id: number, permissionCodes: string[]): Promise<RoleView> {
  const input: SetPermissions = { permission_codes: permissionCodes };
  return http.put<RoleView>(`/system/roles/${id}/permissions`, input);
}

/** Deletes a role. One that users hold cannot be, until they stop holding it. */
export function deleteRole(id: number): Promise<null> {
  return http.delete<null>(`/system/roles/${id}`);
}

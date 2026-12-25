import type { CreatePermission, PermissionNode, UpdatePermission } from './types';

import { http } from './http';

// The administration of the catalogue of permissions. Shapes come from
// `types.ts`, which names what the interface document says; nothing is
// described here.

/**
 * The whole tree of permissions, switched-off ones included — otherwise
 * nobody could switch one back on.
 */
export function fetchPermissionTree(): Promise<PermissionNode[]> {
  return http.get<PermissionNode[]>('/system/permissions');
}

/** Makes a permission. Its code is its own for good, and cannot be one that was ever used. */
export function createPermission(input: CreatePermission): Promise<PermissionNode> {
  return http.post<PermissionNode>('/system/permissions', input);
}

/**
 * Changes what a permission is called, where it sits, and whether it is
 * switched on. Never its code, nor what it stands for.
 *
 * `enabled` is in what is sent, always: a request without it is read by the
 * backend as "switch it on", and a permission switched off would come back on
 * by being renamed.
 */
export function updatePermission(id: number, input: UpdatePermission): Promise<PermissionNode> {
  return http.put<PermissionNode>(`/system/permissions/${id}`, input);
}

/** Deletes a permission. One that has children, or that roles use, cannot be until they are gone. */
export function deletePermission(id: number): Promise<null> {
  return http.delete<null>(`/system/permissions/${id}`);
}

import type {
  CreateUser,
  PageResponse,
  ResetPassword,
  SetRoles,
  SetStatus,
  UpdateUser,
  UserStatus,
  UserView,
} from './types';

import { http } from './http';

// The administration of users. Shapes come from `types.ts`, which names what
// the interface document says; nothing is described here.

/** A page of users as it is asked for. */
export interface UserQuery {
  /** From 1. */
  page: number;
  pageSize: number;
  /** Part of a username, in any case. */
  username?: string;
  /** Left out: everybody who is not deleted. */
  status?: UserStatus;
}

/**
 * One page of users, newest first. Whoever has a data scope of `SELF` is
 * answered only with themselves.
 */
export function fetchUsers(query: UserQuery): Promise<PageResponse<UserView>> {
  return http.get<PageResponse<UserView>>('/system/users', {
    // The names are the backend's own; what was left out is left out of the
    // query too, where the backend reads it as "no filter".
    params: {
      page: query.page,
      page_size: query.pageSize,
      username: query.username || undefined,
      status: query.status || undefined,
    },
  });
}

/** Creates an account. Its password is the one to change at the first sign-in. */
export function createUser(input: CreateUser): Promise<UserView> {
  return http.post<UserView>('/system/users', input);
}

/** Changes what a user is called and how they are reached. */
export function updateUser(id: number, input: UpdateUser): Promise<UserView> {
  return http.put<UserView>(`/system/users/${id}`, input);
}

/** Makes the user hold exactly these roles, from the next request on. */
export function setUserRoles(id: number, roleIds: number[]): Promise<UserView> {
  const input: SetRoles = { role_ids: roleIds };
  return http.put<UserView>(`/system/users/${id}/roles`, input);
}

/**
 * Sets a new password for a user. They are signed out everywhere, and have to
 * change it again at their next sign-in.
 */
export function resetUserPassword(id: number, newPassword: string): Promise<null> {
  const input: ResetPassword = { new_password: newPassword };
  return http.put<null>(`/system/users/${id}/password`, input);
}

/** Switches a user on, or off — off ends every session of theirs at once. */
export function setUserStatus(id: number, status: SetStatus['status']): Promise<UserView> {
  const input: SetStatus = { status };
  return http.put<UserView>(`/system/users/${id}/status`, input);
}

/** Deletes a user: the account is switched off, its name is free again, and its sessions end. */
export function deleteUser(id: number): Promise<null> {
  return http.delete<null>(`/system/users/${id}`);
}

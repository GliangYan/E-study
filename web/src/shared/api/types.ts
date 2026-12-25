// Names for the shapes of the API that are pleasant to write.
//
// Every one of them is the generated type under another name (`schema.d.ts`,
// from the interface document): nothing in this file describes a shape by hand.

import type { components } from './schema';

type Schemas = components['schemas'];

/** A data structure of the interface document, by the name it has there. */
export type Schema<Name extends keyof Schemas> = Schemas[Name];

/**
 * The `data` inside one of the document's envelopes, which are named `ApiEnvelope_<shape>`.
 */
export type Data<Envelope extends keyof Schemas> = Schemas[Envelope] extends { data: infer Payload }
  ? Payload
  : never;

/** Who is signed in, and what they may do: the answer of `/auth/me`. */
export type Profile = Schema<'Profile'>;
export type MenuNode = Schema<'MenuNode'>;
export type DataScope = Schema<'DataScope'>;
/** The access token of a login or a renewal, and who it was given to. */
export type TokenPair = Schema<'TokenPair'>;
export type Captcha = Schema<'Captcha'>;
export type RegisteredUser = Schema<'RegisteredUser'>;

export type LoginRequest = Schema<'LoginRequest'>;
export type RegisterRequest = Schema<'RegisterRequest'>;
export type ChangePasswordRequest = Schema<'ChangePasswordRequest'>;
export type UpdateProfileRequest = Schema<'UpdateProfileRequest'>;

export type UserView = Schema<'UserView'>;
export type UserStatus = Schema<'UserStatus'>;
export type CreateUser = Schema<'CreateUser'>;
export type UpdateUser = Schema<'UpdateUser'>;
export type SetRoles = Schema<'SetRoles'>;
export type ResetPassword = Schema<'ResetPassword'>;
export type SetStatus = Schema<'SetStatus'>;

export type RoleView = Schema<'RoleView'>;
export type CreateRole = Schema<'CreateRole'>;
export type UpdateRole = Schema<'UpdateRole'>;
export type SetPermissions = Schema<'SetPermissions'>;

export type PermissionNode = Schema<'PermissionNode'>;
export type PermissionKind = Schema<'PermissionKind'>;
export type CreatePermission = Schema<'CreatePermission'>;
export type UpdatePermission = Schema<'UpdatePermission'>;

export type SessionView = Schema<'SessionView'>;
export type Ended = Schema<'Ended'>;

export type LoginLogView = Schema<'LoginLogView'>;
export type OperationLogView = Schema<'OperationLogView'>;

/**
 * What the backend sends in `data` when it refuses a request: which field it
 * objected to, and how long to wait, when there is waiting to do.
 */
export type RefusalDetail = Schema<'RefusalDetail'>;

/**
 * One page of a list. What surrounds the rows is read off a generated page, so
 * it cannot drift from what a list endpoint answers.
 */
type PageShape = Data<'ApiEnvelope_PageResponse_UserView'>;
export type PageResponse<Item> = Omit<PageShape, 'items'> & { items: Item[] };

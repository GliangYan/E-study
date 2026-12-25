import { http } from './http';
import type {
  Captcha,
  ChangePasswordRequest,
  LoginRequest,
  Profile,
  RegisterRequest,
  RegisteredUser,
  TokenPair,
  UpdateProfileRequest,
} from './types';

// The requests of signing in and out. Shapes come from `types.ts`, which
// names what the interface document says; nothing is described here.

/**
 * Signs in. Refused with `CAPTCHA_REQUIRED` when the account has failed too
 * often to be tried without one, `ACCOUNT_LOCKED` while it is locked, and
 * `INVALID_CREDENTIALS` when the name or the password is wrong — it does not
 * say which.
 */
export function login(input: LoginRequest): Promise<TokenPair> {
  return http.post<TokenPair>('/auth/login', input, { skipAuth: true });
}

export function register(input: RegisterRequest): Promise<RegisteredUser> {
  return http.post<RegisteredUser>('/auth/register', input, { skipAuth: true });
}

export function fetchCaptcha(): Promise<Captcha> {
  return http.get<Captcha>('/auth/captcha', { skipAuth: true });
}

/** Who is signed in, and what they may do, as of now. */
export function fetchMe(): Promise<Profile> {
  return http.get<Profile>('/auth/me');
}

/** Ends the session; the backend forgets it, and the browser drops its cookie. */
export function logout(): Promise<null> {
  return http.post<null>('/auth/logout', {});
}

/**
 * Changes the signed-in user's password. A wrong `old_password` is a 400 that
 * names the field — and counts towards the account's lock, as a wrong password
 * at the door does.
 */
export function changePassword(input: ChangePasswordRequest): Promise<null> {
  return http.post<null>('/me/password', input);
}

export function updateProfile(input: UpdateProfileRequest): Promise<Profile> {
  return http.put<Profile>('/me/profile', input);
}

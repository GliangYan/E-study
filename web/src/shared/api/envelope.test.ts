import { describe, expect, it } from 'vitest';

import {
  API_CODES,
  ApiError,
  describeStatus,
  fieldProblemOf,
  refusalOf,
  secondsToWait,
} from '@/shared/api/envelope';

const refused = (details: unknown): ApiError =>
  new ApiError({
    code: API_CODES.VALIDATION_ERROR,
    message: '请求参数有误',
    status: 400,
    requestId: 'req-1',
    details,
  });

describe('the answers the backend gives without an envelope of its own', () => {
  it.each([
    [423, API_CODES.ACCOUNT_LOCKED],
    [428, API_CODES.CAPTCHA_REQUIRED],
    [429, API_CODES.RATE_LIMITED],
  ] as const)('a bare %i is named by its code', (status, code) => {
    expect(describeStatus(status).code).toBe(code);
  });

  it('names every code the backend can answer a sign-in with', () => {
    for (const code of [
      'INVALID_CREDENTIALS',
      'CAPTCHA_REQUIRED',
      'INVALID_CAPTCHA',
      'ACCOUNT_LOCKED',
      'ACCOUNT_DISABLED',
      'PASSWORD_CHANGE_REQUIRED',
      'REFRESH_TOKEN_INVALID',
      'REGISTRATION_DISABLED',
    ]) {
      expect(Object.values(API_CODES)).toContain(code);
    }
  });
});

describe('what the backend says when it refuses', () => {
  it('is read when it is shaped as the document says', () => {
    const detail = refusalOf(
      refused({ field: 'email', message: '邮箱格式不正确', retry_after_secs: null, detail: null }),
    );

    expect(detail).toEqual({
      field: 'email',
      message: '邮箱格式不正确',
      retry_after_secs: null,
      detail: null,
    });
  });

  it('is nothing when there is nothing to read', () => {
    expect(refusalOf(new Error('not from the backend'))).toBeNull();
    expect(refusalOf(refused(null))).toBeNull();
    expect(refusalOf(refused('just a string'))).toBeNull();
    // Shaped like something else: none of it is trusted.
    expect(refusalOf(refused({ field: 7, message: {} }))).toBeNull();
  });

  it('names the field when it objects to one', () => {
    const problem = fieldProblemOf(refused({ field: 'old_password', message: '原密码不正确' }));

    expect(problem).toEqual({ field: 'old_password', message: '原密码不正确' });
    expect(fieldProblemOf(refused({ message: '没有字段' }))).toBeNull();
    expect(fieldProblemOf(refused(null))).toBeNull();
  });

  it('says how long to wait when there is waiting to do', () => {
    expect(secondsToWait(refused({ retry_after_secs: 42 }))).toBe(42);
    // Zero and nothing are not a wait.
    expect(secondsToWait(refused({ retry_after_secs: 0 }))).toBeNull();
    expect(secondsToWait(refused({ retry_after_secs: null }))).toBeNull();
    expect(secondsToWait(new Error('not from the backend'))).toBeNull();
  });
});

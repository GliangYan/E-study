import type { AxiosResponse } from 'axios';

import type { RefusalDetail } from './types';

/**
 * The shape of every answer from the Rust backend, and the error type every request
 * rejects with.
 *
 * The contract, identical on the server side:
 *
 *     { "code": "OK", "message": "ok", "data": ..., "request_id": "..." }
 *
 * A success has `code: "OK"`. Everything else has a stable machine-readable `code`,
 * an HTTP status that tells the truth, and a message that is safe to show.
 */

/** Codes the backend sends, plus the few that only exist on this side of the network. */
export const API_CODES = {
  OK: 'OK',
  VALIDATION_ERROR: 'VALIDATION_ERROR',
  UNAUTHORIZED: 'UNAUTHORIZED',
  FORBIDDEN: 'FORBIDDEN',
  NOT_FOUND: 'NOT_FOUND',
  CONFLICT: 'CONFLICT',
  RATE_LIMITED: 'RATE_LIMITED',
  INTERNAL_ERROR: 'INTERNAL_ERROR',
  UPSTREAM_UNAVAILABLE: 'UPSTREAM_UNAVAILABLE',
  METHOD_NOT_ALLOWED: 'METHOD_NOT_ALLOWED',
  PAYLOAD_TOO_LARGE: 'PAYLOAD_TOO_LARGE',
  REQUEST_TIMEOUT: 'REQUEST_TIMEOUT',
  UNSUPPORTED_MEDIA_TYPE: 'UNSUPPORTED_MEDIA_TYPE',
  // What a sign-in, or a request on an initial password, can be refused with.
  INVALID_CREDENTIALS: 'INVALID_CREDENTIALS',
  REFRESH_TOKEN_INVALID: 'REFRESH_TOKEN_INVALID',
  CAPTCHA_REQUIRED: 'CAPTCHA_REQUIRED',
  INVALID_CAPTCHA: 'INVALID_CAPTCHA',
  ACCOUNT_LOCKED: 'ACCOUNT_LOCKED',
  ACCOUNT_DISABLED: 'ACCOUNT_DISABLED',
  PASSWORD_CHANGE_REQUIRED: 'PASSWORD_CHANGE_REQUIRED',
  REGISTRATION_DISABLED: 'REGISTRATION_DISABLED',
  // The request never reached the backend, or the answer was not an envelope.
  NETWORK_ERROR: 'NETWORK_ERROR',
  REQUEST_CANCELED: 'REQUEST_CANCELED',
  INVALID_RESPONSE: 'INVALID_RESPONSE',
  ERROR: 'ERROR',
} as const;

export const REQUEST_ID_HEADER = 'X-Request-ID';

export const GENERIC_ERROR_MESSAGE = '请求未能完成，请稍后再试';

const INVALID_RESPONSE_MESSAGE = '服务器返回了无法识别的内容，请稍后再试';

export interface ApiEnvelope<T> {
  code: string;
  /** Safe to show to the user. */
  message: string;
  data: T;
  /** Names one request in the backend log. */
  request_id: string;
}

export interface ApiErrorInit {
  code: string;
  message: string;
  /** HTTP status of the answer, or 0 when there was none. */
  status: number;
  /** Empty when the request never reached the backend. */
  requestId: string;
  /** What the server sent in `data` for this error, such as field-level validation details. */
  details?: unknown;
  cause?: unknown;
}

/** The one error type a request rejects with. */
export class ApiError extends Error {
  readonly code: string;
  readonly status: number;
  readonly requestId: string;
  readonly details: unknown;

  constructor(init: ApiErrorInit) {
    super(init.message, { cause: init.cause });
    this.name = 'ApiError';
    this.code = init.code;
    this.status = init.status;
    this.requestId = init.requestId;
    this.details = init.details;
  }
}

export function isApiError(value: unknown): value is ApiError {
  return value instanceof ApiError;
}

/** The same table the Rust backend uses, so one failure reads the same whichever side names it. */
export function describeStatus(status: number): { code: string; message: string } {
  switch (status) {
    case 400:
      return { code: API_CODES.VALIDATION_ERROR, message: '请求参数有误' };
    case 401:
      return { code: API_CODES.UNAUTHORIZED, message: '请先登录' };
    case 403:
      return { code: API_CODES.FORBIDDEN, message: '没有权限执行此操作' };
    case 404:
      return { code: API_CODES.NOT_FOUND, message: '请求的资源不存在' };
    case 405:
      return { code: API_CODES.METHOD_NOT_ALLOWED, message: '该接口不支持这种请求方法' };
    case 408:
      return { code: API_CODES.REQUEST_TIMEOUT, message: '请求处理超时，请稍后重试' };
    case 409:
      return { code: API_CODES.CONFLICT, message: '请求与当前状态冲突' };
    case 413:
      return { code: API_CODES.PAYLOAD_TOO_LARGE, message: '请求内容过大' };
    case 415:
      return { code: API_CODES.UNSUPPORTED_MEDIA_TYPE, message: '请求的内容格式不受支持' };
    case 422:
      return { code: API_CODES.VALIDATION_ERROR, message: '请求参数未通过校验' };
    case 423:
      return { code: API_CODES.ACCOUNT_LOCKED, message: '账号已锁定，请稍后再试' };
    case 428:
      return { code: API_CODES.CAPTCHA_REQUIRED, message: '请先完成验证' };
    case 429:
      return { code: API_CODES.RATE_LIMITED, message: '请求过于频繁，请稍后再试' };
    case 502:
    case 503:
    case 504:
      return { code: API_CODES.UPSTREAM_UNAVAILABLE, message: '依赖的服务暂时不可用，请稍后再试' };
    default:
      return status >= 500
        ? { code: API_CODES.INTERNAL_ERROR, message: '服务内部出错了，请稍后再试' }
        : { code: API_CODES.ERROR, message: GENERIC_ERROR_MESSAGE };
  }
}

/**
 * Turns a failed answer into an `ApiError`: the envelope when the backend wrote one,
 * otherwise what the status alone says.
 */
export function errorFromResponse(response: AxiosResponse): ApiError {
  const body: unknown = response.data;
  const headerRequestId = requestIdOf(response.headers);
  const { status } = response;

  if (isEnvelope(body)) {
    return new ApiError({
      code: body.code,
      message: body.message || describeStatus(status).message,
      status,
      requestId: body.request_id || headerRequestId,
      details: body.data,
    });
  }
  if (status >= 200 && status < 300) {
    // For example a static server answering an API path with the page itself.
    return new ApiError({
      code: API_CODES.INVALID_RESPONSE,
      message: INVALID_RESPONSE_MESSAGE,
      status,
      requestId: headerRequestId,
    });
  }
  return new ApiError({ ...describeStatus(status), status, requestId: headerRequestId });
}

/**
 * The payload of a successful envelope; an `ApiError` for anything else.
 *
 * The body is checked here at run time, so callers hand over whatever arrived and
 * state with `T` what a successful envelope is expected to carry.
 */
// The type parameter is the point: it is how a caller states what the payload should be.
// oxlint-disable-next-line no-unnecessary-type-parameters
export function unwrap<T>(response: AxiosResponse<unknown>): T {
  const body: unknown = response.data;
  if (!isEnvelope(body) || body.code !== API_CODES.OK) throw errorFromResponse(response);
  // Nothing at run time can confirm T: the server decides what `data` holds.
  // oxlint-disable-next-line no-unsafe-type-assertion
  return body.data as T;
}

/** The error for a request that ended before there was an answer to read. */
export function errorWithoutAnswer(code: string, message: string, cause?: unknown): ApiError {
  return new ApiError({ code, message, status: 0, requestId: '', cause });
}

type Text = string | null;
/** `undefined` when the value is there and is not what the document says it is. */
function textOrNothing(value: unknown): Text | undefined {
  if (value === undefined || value === null) return null;
  return typeof value === 'string' ? value : undefined;
}

function numberOrNothing(value: unknown): number | null | undefined {
  if (value === undefined || value === null) return null;
  return typeof value === 'number' && Number.isFinite(value) ? value : undefined;
}

/**
 * What the backend said in `data` when it refused, when that is shaped as the
 * interface document says it is; nothing otherwise.
 *
 * None of it is trusted past its shape: a refusal that says something in a
 * shape the document does not describe is not read at all.
 */
export function refusalOf(error: unknown): RefusalDetail | null {
  if (!(error instanceof ApiError)) return null;
  const details: unknown = error.details;
  if (typeof details !== 'object' || details === null) return null;
  const said: Partial<Record<keyof RefusalDetail, unknown>> = { ...details };

  const field = textOrNothing(said.field);
  const message = textOrNothing(said.message);
  const seconds = numberOrNothing(said.retry_after_secs);
  const detail = textOrNothing(said.detail);
  if (
    field === undefined ||
    message === undefined ||
    seconds === undefined ||
    detail === undefined
  ) {
    return null;
  }
  return { field, message, retry_after_secs: seconds, detail };
}

/** Which field the backend objected to, and why, when it objected to one. */
export function fieldProblemOf(error: unknown): { field: string; message: string } | null {
  const refusal = refusalOf(error);
  return refusal?.field && refusal.message
    ? { field: refusal.field, message: refusal.message }
    : null;
}

/** How many seconds to wait before trying again, when there is waiting to do. */
export function secondsToWait(error: unknown): number | null {
  const seconds = refusalOf(error)?.retry_after_secs;
  return seconds !== null && seconds !== undefined && seconds > 0 ? seconds : null;
}

/** A message that is always safe to show, whatever went wrong. */
export function getErrorMessage(error: unknown): string {
  if (error instanceof ApiError) return error.message || GENERIC_ERROR_MESSAGE;
  if (error instanceof Error) return error.message || GENERIC_ERROR_MESSAGE;
  if (typeof error === 'string' && error.trim()) return error;
  return GENERIC_ERROR_MESSAGE;
}

/** The request id in the shape a user can quote when asking for help, or nothing. */
export function formatRequestId(requestId: string): string {
  return requestId ? `请求编号：${requestId}` : '';
}

function isEnvelope(value: unknown): value is ApiEnvelope<unknown> {
  if (typeof value !== 'object' || value === null) return false;
  const candidate = value as Partial<Record<keyof ApiEnvelope<unknown>, unknown>>;
  return (
    typeof candidate.code === 'string' &&
    typeof candidate.message === 'string' &&
    typeof candidate.request_id === 'string'
  );
}

/** Header names arrive in any case, so the lookup must not care about it. */
function requestIdOf(headers: unknown): string {
  if (typeof headers !== 'object' || headers === null) return '';
  const wanted = REQUEST_ID_HEADER.toLowerCase();
  for (const [name, value] of Object.entries(headers)) {
    if (name.toLowerCase() !== wanted) continue;
    const first: unknown = Array.isArray(value) ? value[0] : value;
    return typeof first === 'string' ? first : '';
  }
  return '';
}

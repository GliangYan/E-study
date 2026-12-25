import type { AxiosResponse, InternalAxiosRequestConfig } from 'axios';

import { AxiosError, AxiosHeaders } from 'axios';
import { describe, expect, it } from 'vitest';

import { API_CODES, ApiError, getErrorMessage, isApiError, unwrap } from './envelope';
import { API_PREFIX, createHttp } from './http';
import { adapterFailingWith, adapterPlaying, envelopeError, envelopeOf } from '@/test/axios';

const configOf = (headers?: Record<string, string>): InternalAxiosRequestConfig => ({
  headers: new AxiosHeaders(headers ?? {}),
});

/** The error a request rejected with, checked to really be an `ApiError`. */
async function rejectionOf(promise: Promise<unknown>): Promise<ApiError> {
  const error = await promise.catch((reason: unknown) => reason);
  if (!isApiError(error)) throw new Error(`expected an ApiError but got ${String(error)}`);
  return error;
}

describe('unwrap', () => {
  const responseOf =
    (status = 200, requestId = 'req-header') =>
    (data: unknown): AxiosResponse<unknown> => ({
      status,
      statusText: 'OK',
      headers: { 'x-request-id': requestId },
      config: configOf(),
      data,
    });

  it('returns the payload when the code is OK', () => {
    const payload = unwrap(
      responseOf()({ code: API_CODES.OK, message: 'ok', data: { id: 7 }, request_id: 'req-1' }),
    );

    expect(payload).toEqual({ id: 7 });
  });

  it('throws an ApiError carrying the code, message and request id when the code is not OK', () => {
    const response = responseOf(
      403,
      'req-header',
    )({
      code: API_CODES.FORBIDDEN,
      message: '没有权限执行此操作',
      data: null,
      request_id: 'req-body',
    });

    expect(() => unwrap(response)).toThrowError(
      expect.objectContaining({
        name: 'ApiError',
        code: API_CODES.FORBIDDEN,
        status: 403,
        message: '没有权限执行此操作',
        requestId: 'req-body',
      }),
    );
  });

  it('rejects a successful answer that is not an envelope', () => {
    // A misconfigured static server answers API paths with the page itself.
    const response = responseOf()('<!doctype html><html>…</html>');

    expect(() => unwrap(response)).toThrowError(
      expect.objectContaining({ code: API_CODES.INVALID_RESPONSE }),
    );
  });
});

describe('getErrorMessage', () => {
  it('prefers the message the server sent', () => {
    const error = new ApiError({
      code: API_CODES.CONFLICT,
      message: '用户名已被占用',
      status: 409,
      requestId: 'req-1',
    });

    expect(getErrorMessage(error)).toBe('用户名已被占用');
  });

  it('keeps the message of an ordinary error', () => {
    expect(getErrorMessage(new Error('boom'))).toBe('boom');
  });

  it('falls back to a generic message for anything else', () => {
    expect(getErrorMessage(undefined)).toBe('请求未能完成，请稍后再试');
    expect(getErrorMessage('')).toBe('请求未能完成，请稍后再试');
    expect(getErrorMessage({ code: 500 })).toBe('请求未能完成，请稍后再试');
  });
});

describe('http client', () => {
  it('resolves to the payload of a successful envelope', async () => {
    const http = createHttp({
      adapter: adapterPlaying([envelopeOf(API_CODES.OK, 'ok', { id: 7 }, 'req-1')]),
    });

    await expect(http.get<{ id: number }>('/things')).resolves.toEqual({ id: 7 });
  });

  it('sends the body of a post request as JSON', async () => {
    let sent: unknown;
    const http = createHttp({
      adapter: adapterPlaying([
        (config) => {
          sent = config.data;
          return envelopeOf(API_CODES.OK, 'ok', { ok: true }, 'req-1')(config);
        },
      ]),
    });

    await http.post<{ ok: boolean }>('/things', { name: '餐厅点餐' });

    expect(sent).toBe(JSON.stringify({ name: '餐厅点餐' }));
  });

  it('puts every path under the API prefix', async () => {
    const http = createHttp({
      adapter: adapterPlaying([envelopeOf(API_CODES.OK, 'ok', {}, 'req-1')]),
    });

    // What axios would actually request, computed without sending anything.
    expect(http.raw.getUri({ url: '/things' })).toBe(`${API_PREFIX}/things`);
    // Endpoints outside the envelope opt out of the prefix explicitly.
    expect(http.raw.getUri({ url: '/readyz', baseURL: '/' })).toBe('/readyz');
  });

  it('rejects with the code, message and request id the server sent', async () => {
    const http = createHttp({
      adapter: adapterPlaying([envelopeError(401, API_CODES.UNAUTHORIZED, '请先登录', 'req-401')]),
    });

    const error = await rejectionOf(http.get('/me'));

    expect(error).toMatchObject({
      code: API_CODES.UNAUTHORIZED,
      status: 401,
      message: '请先登录',
      requestId: 'req-401',
    });
  });

  it('keeps the field-level details of a validation error', async () => {
    const details = [{ field: 'email', message: '格式不正确' }];
    const http = createHttp({
      adapter: adapterPlaying([
        envelopeError(422, API_CODES.VALIDATION_ERROR, '请求参数未通过校验', 'req-422', details),
      ]),
    });

    const error = await rejectionOf(http.post('/things', {}));

    expect(error.details).toEqual(details);
  });

  it('maps an answer that is not an envelope, such as a gateway error page, by its status', async () => {
    const http = createHttp({
      adapter: adapterPlaying([
        (config) => ({
          config,
          status: 502,
          statusText: 'Bad Gateway',
          headers: { 'x-request-id': 'proxy-req-9' },
          data: '<html><body>502 Bad Gateway</body></html>',
        }),
      ]),
    });

    const error = await rejectionOf(http.get('/things'));

    expect(error).toMatchObject({
      code: API_CODES.UPSTREAM_UNAVAILABLE,
      status: 502,
      message: '依赖的服务暂时不可用，请稍后再试',
      requestId: 'proxy-req-9',
    });
  });

  it('reports a lost connection', async () => {
    const http = createHttp({
      adapter: adapterFailingWith(
        (config) => new AxiosError('Network Error', AxiosError.ERR_NETWORK, config),
      ),
    });

    const error = await rejectionOf(http.get('/things'));

    expect(error).toMatchObject({ code: API_CODES.NETWORK_ERROR, status: 0, requestId: '' });
    expect(error.message).toBe('无法连接服务器，请检查网络后重试');
  });

  it('reports a timeout', async () => {
    const http = createHttp({
      adapter: adapterFailingWith(
        (config) => new AxiosError('timeout exceeded', AxiosError.ECONNABORTED, config),
      ),
    });

    const error = await rejectionOf(http.get('/things'));

    expect(error.code).toBe(API_CODES.REQUEST_TIMEOUT);
  });

  it('reports a cancelled request as cancelled, not as a failure', async () => {
    const http = createHttp({
      adapter: adapterFailingWith(
        (config) => new AxiosError('canceled', AxiosError.ERR_CANCELED, config),
      ),
    });

    const error = await rejectionOf(http.get('/things'));

    expect(error.code).toBe(API_CODES.REQUEST_CANCELED);
  });

  it('uses the request id from the header when the body has none', async () => {
    const http = createHttp({
      adapter: adapterPlaying([
        (config) => ({
          config,
          status: 404,
          statusText: 'Not Found',
          headers: { 'x-request-id': 'edge-req-2' },
          data: { code: 'NOT_FOUND', message: '请求的资源不存在', data: null },
        }),
      ]),
    });

    const error = await rejectionOf(http.get('/things'));

    expect(error.requestId).toBe('edge-req-2');
  });
});

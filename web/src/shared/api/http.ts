import type { AxiosInstance, AxiosRequestConfig, InternalAxiosRequestConfig } from 'axios';

import axios, { AxiosError } from 'axios';

import {
  API_CODES,
  GENERIC_ERROR_MESSAGE,
  ApiError,
  errorFromResponse,
  errorWithoutAnswer,
  unwrap,
} from './envelope';

declare module 'axios' {
  interface AxiosRequestConfig {
    /**
     * The request goes without an access token, and is not renewed when it is
     * refused: signing in, signing up, asking for a captcha, and the renewal
     * itself.
     */
    skipAuth?: boolean;
    /** Set by the client on the one request it sends again after a renewal, so that that one is not renewed in its turn. */
    renewed?: boolean;
  }
}

/** Default deadline. Synchronous dialogue generation sets its own longer deadline. */
export const DEFAULT_TIMEOUT_MS = 15_000;

/** Every API path is relative to this. Same-origin, so the development server proxies it. */
export const API_PREFIX = '/api/v1';

/**
 * What lets a request that was refused back in. The session installs itself
 * here once (see `session.ts`). A client without credentials sends no token
 * and renews nothing.
 */
export interface Credentials {
  /** The access token to send, when there is one. */
  token(): string | null;
  /**
   * Gets a fresh token. Rejects, with the backend's answer, when the session
   * cannot be continued.
   */
  renew(): Promise<void>;
}

export interface HttpOptions {
  /** Replaces `API_PREFIX` as the base of every request. */
  baseURL?: string;
  timeoutMs?: number;
  /** Replaces the transport; tests script answers through it. */
  adapter?: AxiosRequestConfig['adapter'];
}

export interface HttpClient {
  /**
   * The axios instance behind these helpers, for endpoints that do not answer with an
   * envelope (`/healthz`, `/readyz`). They sit outside the API prefix, so pass
   * `baseURL: '/'` for them.
   */
  raw: AxiosInstance;
  get<T>(url: string, config?: AxiosRequestConfig): Promise<T>;
  post<T>(url: string, data?: unknown, config?: AxiosRequestConfig): Promise<T>;
  put<T>(url: string, data?: unknown, config?: AxiosRequestConfig): Promise<T>;
  patch<T>(url: string, data?: unknown, config?: AxiosRequestConfig): Promise<T>;
  delete<T>(url: string, config?: AxiosRequestConfig): Promise<T>;
  /** Lets the session in: from then on, requests carry its token and a refused one is renewed and sent once more. */
  useCredentials(credentials: Credentials): void;
}

/** What axios reports when a request ends before there is an answer. */
const NO_ANSWER: Record<string, [code: string, message: string]> = {
  [AxiosError.ECONNABORTED]: [API_CODES.REQUEST_TIMEOUT, '请求超时，请稍后重试'],
  [AxiosError.ETIMEDOUT]: [API_CODES.REQUEST_TIMEOUT, '请求超时，请稍后重试'],
  [AxiosError.ERR_CANCELED]: [API_CODES.REQUEST_CANCELED, '请求已取消'],
};

const CONNECTION_LOST: [code: string, message: string] = [
  API_CODES.NETWORK_ERROR,
  '无法连接服务器，请检查网络后重试',
];

/**
 * Builds the client every API module shares. Each helper resolves to the `data` of a
 * successful envelope and rejects with an `ApiError` for every failure, so pages never
 * touch axios or the envelope shape themselves.
 */
export function createHttp(options: HttpOptions = {}): HttpClient {
  const raw = axios.create({
    baseURL: options.baseURL ?? API_PREFIX,
    timeout: options.timeoutMs ?? DEFAULT_TIMEOUT_MS,
    // The login session lives in an httpOnly cookie the browser must send along.
    withCredentials: true,
    adapter: options.adapter,
  });

  let credentials: Credentials | null = null;

  raw.interceptors.request.use((config) => {
    const token = config.skipAuth ? null : credentials?.token();
    if (token) config.headers.set('Authorization', `Bearer ${token}`);
    return config;
  });

  raw.interceptors.response.use(undefined, async (error: unknown) => {
    const config = axios.isAxiosError(error) ? error.config : undefined;
    const session = credentials;
    if (config && session && renewable(toApiError(error), config)) {
      // The token was refused: get another, and send the request once more
      // with it. When the session cannot be continued, `renew` rejects with
      // the backend's answer, and that is what the caller gets.
      await session.renew();
      return raw.request({ ...config, renewed: true });
    }
    throw toApiError(error);
  });

  const request = async <T>(config: AxiosRequestConfig): Promise<T> =>
    unwrap<T>(await raw.request<unknown>(config));

  return {
    raw,
    useCredentials(installed) {
      credentials = installed;
    },
    get: <T>(url: string, config?: AxiosRequestConfig) =>
      request<T>({ ...config, url, method: 'GET' }),
    post: <T>(url: string, data?: unknown, config?: AxiosRequestConfig) =>
      request<T>({ ...config, url, data, method: 'POST' }),
    put: <T>(url: string, data?: unknown, config?: AxiosRequestConfig) =>
      request<T>({ ...config, url, data, method: 'PUT' }),
    patch: <T>(url: string, data?: unknown, config?: AxiosRequestConfig) =>
      request<T>({ ...config, url, data, method: 'PATCH' }),
    delete: <T>(url: string, config?: AxiosRequestConfig) =>
      request<T>({ ...config, url, method: 'DELETE' }),
  };
}

/**
 * Whether a refused request is worth sending again: it carried a token, it is
 * not already the retry of one that did, and what was refused is the token —
 * a 401 is how the backend says so, and says nothing else that way.
 *
 * A request that carried no token was refused because nobody is signed in.
 * Renewing would be signing somebody in as a side effect of a stranger's
 * request; that is what the sign-in page and the start of the application
 * are for.
 */
function renewable(failure: ApiError, config: InternalAxiosRequestConfig): boolean {
  return (
    !config.skipAuth &&
    config.renewed !== true &&
    failure.status === 401 &&
    config.headers.has('Authorization')
  );
}

function toApiError(error: unknown): ApiError {
  if (error instanceof ApiError) return error;
  if (!axios.isAxiosError(error)) {
    // Not from axios: a fault in our own code. The cause stays attached for the log.
    return errorWithoutAnswer(API_CODES.ERROR, GENERIC_ERROR_MESSAGE, error);
  }
  if (error.response) return errorFromResponse(error.response);
  const [code, message] = NO_ANSWER[error.code ?? ''] ?? CONNECTION_LOST;
  return errorWithoutAnswer(code, message, error);
}

/** The client the application uses: same-origin, so the development server proxies it. */
export const http = createHttp();

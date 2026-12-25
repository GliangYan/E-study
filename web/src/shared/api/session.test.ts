import { AxiosError } from 'axios';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { API_CODES, ApiError } from '@/shared/api/envelope';
import { http } from '@/shared/api/http';
import { session } from '@/shared/api/session';
import { adapterPlaying, envelopeError, envelopeOf, type Answer } from '@/test/axios';
import { tokenPair } from '@/test/fixtures';

// Nothing of the application is mocked here: only the wire under axios. Every
// request the session makes, the refused one and the renewal alike, travels
// through one script, so the order of them is part of what is asserted.

/** What reached the wire, one entry per request. */
interface Sent {
  url: string;
  authorization: string | null;
  body: unknown;
}

/** A successful envelope around `data`. */
const ok =
  (data: unknown): Answer =>
  (config) =>
    envelopeOf(API_CODES.OK, 'ok', data, 'req-1')(config);
/** The token was refused: what the backend answers a request whose token is no good. */
const refused = (): Answer => (config) =>
  envelopeError(401, API_CODES.UNAUTHORIZED, '登录已失效，请重新登录', 'req-2')(config);
const renewed =
  (accessToken: string): Answer =>
  (config) =>
    ok(tokenPair({ access_token: accessToken }))(config);

/** Scripts the answers to the next requests, and keeps what was sent for each. */
function wire(...answers: Answer[]): Sent[] {
  const sent: Sent[] = [];
  const recording = answers.map((answer): Answer => (config) => {
    const authorization = config.headers.get('Authorization');
    sent.push({
      url: config.url ?? '',
      authorization: authorization == null ? null : String(authorization),
      body: config.data,
    });
    return answer(config);
  });
  http.raw.defaults.adapter = adapterPlaying(recording);
  return sent;
}

/** A network that goes down, as axios reports it: no answer at all. */
const wireCut = (): Answer => () => {
  throw new AxiosError('Network Error', AxiosError.ERR_NETWORK);
};

/** The browser's lock manager, with one lock that others may hold. */
class LockManager {
  private held = false;
  private waiting: Array<() => void> = [];

  request(_name: string, work: () => Promise<unknown>): Promise<unknown> {
    const run = () => {
      this.held = true;
      return Promise.resolve()
        .then(work)
        .finally(() => {
          this.held = false;
          this.waiting.shift()?.();
        });
    };
    if (!this.held) return run();
    return new Promise((resolve, reject) => {
      this.waiting.push(() => {
        run().then(resolve, reject);
      });
    });
  }
}

/** `navigator.locks` as a browser that supports it would have it. */
function withLocks<T>(work: (locks: LockManager) => Promise<T>): Promise<T> {
  const locks = new LockManager();
  Object.defineProperty(navigator, 'locks', { value: locks, configurable: true });
  return work(locks).finally(() => {
    Reflect.deleteProperty(navigator, 'locks');
  });
}

const urls = (sent: Sent[]) => sent.map((entry) => entry.url);
const renewals = (sent: Sent[]) => sent.filter((entry) => entry.url === '/auth/refresh').length;

/** Everything a page can keep about a visit: both storages, the cookies it can read, the address. */
function everythingThePageCanKeep(): string {
  const entries = (storage: Storage) =>
    Object.keys(storage).map((key) => `${key}=${storage.getItem(key)}`);
  return JSON.stringify([
    entries(localStorage),
    entries(sessionStorage),
    document.cookie,
    window.location.href,
  ]);
}

describe('the session on the wire', () => {
  const originalAdapter = http.raw.defaults.adapter;

  beforeEach(() => {
    session.drop();
  });

  afterEach(() => {
    http.raw.defaults.adapter = originalAdapter;
    session.drop();
  });

  it('keeps the token in memory only', async () => {
    const spies = [
      vi.spyOn(Storage.prototype, 'setItem'),
      vi.spyOn(Document.prototype, 'cookie', 'set'),
      vi.spyOn(console, 'log'),
      vi.spyOn(console, 'info'),
      vi.spyOn(console, 'warn'),
      vi.spyOn(console, 'error'),
      vi.spyOn(console, 'debug'),
    ];
    const sent = wire(refused(), renewed('token-2'), ok({ items: [] }));

    session.adopt(tokenPair());
    await http.get('/system/users');

    for (const spy of spies) expect(spy).not.toHaveBeenCalled();
    const kept = everythingThePageCanKeep();
    expect(kept).not.toContain('token-1');
    expect(kept).not.toContain('token-2');
    // On the wire, where it belongs, and nowhere else.
    expect(sent.map((entry) => entry.authorization)).toEqual([
      'Bearer token-1',
      null,
      'Bearer token-2',
    ]);
  });

  it('attaches the token to the requests that need it, and to no others', async () => {
    session.adopt(tokenPair());
    const sent = wire(ok(null), ok(null), ok(null));

    await http.get('/auth/me');
    await http.post('/auth/login', {}, { skipAuth: true });
    await http.get('/auth/captcha', { skipAuth: true });

    expect(sent.map((entry) => entry.authorization)).toEqual(['Bearer token-1', null, null]);
  });

  it('sends nothing when nobody is signed in', async () => {
    const sent = wire(ok(null));

    await http.get('/auth/me');

    expect(sent[0]?.authorization).toBeNull();
  });

  it('renews once and retries when a request is refused', async () => {
    const sent = wire(refused(), renewed('token-2'), ok({ id: 7 }));

    session.adopt(tokenPair());
    const answer = await http.get<{ id: number }>('/auth/me');

    expect(answer).toEqual({ id: 7 });
    expect(urls(sent)).toEqual(['/auth/me', '/auth/refresh', '/auth/me']);
    expect(sent[0]?.authorization).toBe('Bearer token-1');
    expect(sent[2]?.authorization).toBe('Bearer token-2');
    // The renewal carries the refresh cookie, which the browser adds by itself;
    // the body says nothing.
    expect(sent[1]?.body).toBe('{}');
    expect(session.current()).toBe('token-2');
  });

  it('renews once for many requests refused at the same time', async () => {
    const sent = wire(refused(), refused(), refused(), renewed('token-2'), ok(1), ok(2), ok(3));

    session.adopt(tokenPair());
    const answers = await Promise.all([
      http.get<number>('/auth/me'),
      http.get<number>('/system/users'),
      http.get<number>('/system/roles'),
    ]);

    expect(answers).toEqual([1, 2, 3]);
    expect(renewals(sent)).toBe(1);
  });

  it('does not renew for the login, register, refresh or captcha requests', async () => {
    const sent = wire(
      envelopeError(401, 'INVALID_CREDENTIALS', '用户名或密码不正确', 'req-3'),
      envelopeError(401, 'INVALID_CREDENTIALS', '用户名或密码不正确', 'req-3'),
      envelopeError(401, 'REFRESH_TOKEN_INVALID', '登录已失效，请重新登录', 'req-4'),
    );

    session.adopt(tokenPair());
    await expect(http.post('/auth/login', {}, { skipAuth: true })).rejects.toMatchObject({
      code: 'INVALID_CREDENTIALS',
    });
    await expect(http.post('/auth/register', {}, { skipAuth: true })).rejects.toMatchObject({
      code: 'INVALID_CREDENTIALS',
    });
    await expect(http.post('/auth/refresh', {}, { skipAuth: true })).rejects.toMatchObject({
      code: 'REFRESH_TOKEN_INVALID',
    });

    expect(urls(sent)).toEqual(['/auth/login', '/auth/register', '/auth/refresh']);
    // A refused sign-in is about the credentials, not about a session.
    expect(session.current()).toBe('token-1');
  });

  it('retries a request only once', async () => {
    const sent = wire(refused(), renewed('token-2'), refused());

    session.adopt(tokenPair());
    const failure = await http.get('/auth/me').catch((error: unknown) => error);

    expect(failure).toBeInstanceOf(ApiError);
    expect(failure).toMatchObject({ status: 401, code: API_CODES.UNAUTHORIZED });
    expect(renewals(sent)).toBe(1);
  });

  it('does not renew for a request that was refused while nobody is signed in', async () => {
    const sent = wire(envelopeError(401, 'UNAUTHORIZED', '请先登录', 'req-5'));

    await expect(http.get('/auth/me')).rejects.toMatchObject({ status: 401 });

    expect(urls(sent)).toEqual(['/auth/me']);
  });

  it('ends the session when the renewal is refused', async () => {
    const sent = wire(
      refused(),
      envelopeError(401, 'REFRESH_TOKEN_INVALID', '登录已失效', 'req-6'),
    );
    let ended = 0;
    session.adopt(tokenPair());
    session.onEnded(() => {
      ended += 1;
    });

    await expect(http.get('/auth/me')).rejects.toMatchObject({
      status: 401,
      code: 'REFRESH_TOKEN_INVALID',
    });

    expect(session.current()).toBeNull();
    expect(ended).toBe(1);
    expect(urls(sent)).toEqual(['/auth/me', '/auth/refresh']);
  });

  it('does not end the session when the network is down', async () => {
    const sent = wire(refused(), wireCut());
    let ended = 0;
    session.adopt(tokenPair());
    session.onEnded(() => {
      ended += 1;
    });

    await expect(http.get('/auth/me')).rejects.toMatchObject({
      code: API_CODES.NETWORK_ERROR,
    });

    // Nothing was said about the session; the next request may well get through.
    expect(session.current()).toBe('token-1');
    expect(ended).toBe(0);
    expect(urls(sent)).toEqual(['/auth/me', '/auth/refresh']);
  });

  it('does not end the session when the renewal is asked to slow down', async () => {
    wire(
      refused(),
      envelopeError(429, API_CODES.RATE_LIMITED, '请求过于频繁', 'req-7', {
        retry_after_secs: 3,
      }),
    );
    let ended = 0;
    session.adopt(tokenPair());
    session.onEnded(() => {
      ended += 1;
    });

    await expect(http.get('/auth/me')).rejects.toMatchObject({ code: API_CODES.RATE_LIMITED });

    expect(session.current()).toBe('token-1');
    expect(ended).toBe(0);
  });

  it('renews at most once for calls that arrive together', async () => {
    const sent = wire(renewed('token-2'));

    const [first, second] = await Promise.all([session.refresh(), session.refresh()]);

    expect(first).toEqual(second);
    expect(renewals(sent)).toBe(1);
  });

  it('lets one tab renew at a time', async () => {
    await withLocks(async (locks) => {
      let release = (): void => {};
      // Another tab of the same browser is renewing right now, and holds the lock.
      const otherTab = locks.request('estudy:refresh', () => {
        return new Promise<void>((resolve) => {
          release = resolve;
        });
      });
      const sent = wire(renewed('token-3'));

      const refreshing = session.refresh();
      await Promise.resolve();
      await Promise.resolve();
      expect(sent).toEqual([]);

      release();
      await otherTab;
      const pair = await refreshing;

      expect(urls(sent)).toEqual(['/auth/refresh']);
      expect(pair.access_token).toBe('token-3');
    });
  });

  it('does not send the token again once the session has ended', async () => {
    session.adopt(tokenPair());
    session.end();
    const sent = wire(ok(null));

    await http.get('/auth/me');

    expect(sent[0]?.authorization).toBeNull();
  });
});

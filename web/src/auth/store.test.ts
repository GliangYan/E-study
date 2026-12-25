import type { TokenPair } from '@/shared/api/types';

import { beforeEach, describe, expect, it, vi } from 'vitest';

import { useAuthStore } from '@/auth/store';
import { ApiError } from '@/shared/api/envelope';
import { profile, tokenPair } from '@/test/fixtures';

// The wire is not what is under test here; what the store does with the
// session is. The session module is replaced by one that can be told what to
// answer, and whose listeners can be called by hand.
const sessionModule = vi.hoisted(() => ({
  refresh: vi.fn<() => Promise<TokenPair>>(),
  adopt: vi.fn<(pair: TokenPair) => void>(),
  drop: vi.fn<() => void>(),
  listeners: new Set<() => void>(),
}));

vi.mock('@/shared/api/session', () => ({
  session: {
    refresh: sessionModule.refresh,
    adopt: sessionModule.adopt,
    drop: sessionModule.drop,
    onEnded: (listener: () => void) => {
      sessionModule.listeners.add(listener);
      return () => sessionModule.listeners.delete(listener);
    },
  },
}));

const signedOut = { user: null, status: 'restoring' } as const;

beforeEach(() => {
  sessionModule.refresh.mockReset();
  sessionModule.adopt.mockReset();
  sessionModule.drop.mockReset();
  useAuthStore.setState(signedOut);
});

describe('the signed-in state', () => {
  it('starts not knowing whether anybody is signed in', () => {
    expect(useAuthStore.getState()).toMatchObject({ user: null, status: 'restoring' });
  });

  it('is opened by the session the cookie still holds', async () => {
    sessionModule.refresh.mockResolvedValue(tokenPair({ user: profile({ username: 'grace' }) }));

    await useAuthStore.getState().restore();

    expect(useAuthStore.getState()).toMatchObject({
      status: 'authenticated',
      user: { username: 'grace' },
    });
  });

  it('asks for that session only once, however many ask at the same time', async () => {
    sessionModule.refresh.mockResolvedValue(tokenPair());
    const store = useAuthStore.getState();

    await Promise.all([store.restore(), store.restore(), store.restore()]);

    expect(sessionModule.refresh).toHaveBeenCalledTimes(1);
  });

  it('does not ask again once it knows', async () => {
    sessionModule.refresh.mockResolvedValue(tokenPair());
    await useAuthStore.getState().restore();

    await useAuthStore.getState().restore();

    expect(sessionModule.refresh).toHaveBeenCalledTimes(1);
  });

  it('ends as a visitor when the cookie opens nothing', async () => {
    sessionModule.refresh.mockRejectedValue(
      new ApiError({
        code: 'REFRESH_TOKEN_INVALID',
        message: '登录已失效',
        status: 401,
        requestId: 'req-1',
      }),
    );

    await useAuthStore.getState().restore();

    expect(useAuthStore.getState()).toMatchObject({ user: null, status: 'anonymous' });
  });

  it('ends as a visitor when the backend cannot be reached', async () => {
    sessionModule.refresh.mockRejectedValue(
      new ApiError({ code: 'NETWORK_ERROR', message: '无法连接服务器', status: 0, requestId: '' }),
    );

    await useAuthStore.getState().restore();

    expect(useAuthStore.getState().status).toBe('anonymous');
  });

  it('keeps the token and the user of a sign-in', () => {
    const pair = tokenPair({ user: profile({ username: 'ada' }) });

    useAuthStore.getState().signIn(pair);

    expect(sessionModule.adopt).toHaveBeenCalledWith(pair);
    expect(useAuthStore.getState()).toMatchObject({
      status: 'authenticated',
      user: { username: 'ada' },
    });
  });

  it('forgets the user on sign-out', () => {
    useAuthStore.getState().signIn(tokenPair());

    useAuthStore.getState().signOut();

    expect(sessionModule.drop).toHaveBeenCalled();
    expect(useAuthStore.getState()).toMatchObject({ user: null, status: 'anonymous' });
  });

  it('follows the backend when it ends the session on its own', () => {
    useAuthStore.getState().signIn(tokenPair());
    expect(sessionModule.listeners.size).toBeGreaterThan(0);

    for (const listener of sessionModule.listeners) listener();

    expect(useAuthStore.getState()).toMatchObject({ user: null, status: 'anonymous' });
  });

  it('replaces the user when the backend says they changed', () => {
    useAuthStore.getState().signIn(tokenPair());

    useAuthStore.getState().setUser(profile({ username: 'ada', display_name: 'Ada Lovelace' }));

    expect(useAuthStore.getState().user).toMatchObject({ display_name: 'Ada Lovelace' });
  });
});

import { screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';

import { useAuthStore } from '@/auth/store';
import { http } from '@/shared/api/http';
import { session } from '@/shared/api/session';
import { adapterPlaying, envelopeError, envelopeOf } from '@/test/axios';
import { profile, tokenPair } from '@/test/fixtures';
import { renderApp } from '@/test/render';

// Nothing in the application is mocked here: only the transport underneath
// axios. These tests are for the wire between the application's start — "is
// anybody still signed in?" — and the guards that act on the answer.

const originalAdapter = http.raw.defaults.adapter;

afterEach(() => {
  http.raw.defaults.adapter = originalAdapter;
  session.drop();
  useAuthStore.setState({ user: null, status: 'restoring' });
});

const address = () => `${window.location.pathname}${window.location.search}`;

describe('the application, wired to the real session', () => {
  it('ends a visitor whose cookie opens nothing on the sign-in page, remembering where they were going', async () => {
    const requested: string[] = [];
    http.raw.defaults.adapter = adapterPlaying([
      (config) => {
        requested.push(config.url ?? '');
        return envelopeError(
          401,
          'REFRESH_TOKEN_INVALID',
          '登录已失效，请重新登录',
          'req-1',
        )(config);
      },
    ]);

    renderApp('/system/users', { user: null, status: 'restoring' });

    expect(await screen.findByRole('heading', { level: 1, name: '登录' })).toBeInTheDocument();
    expect(address()).toBe('/login?from=%2Fsystem%2Fusers');
    expect(requested).toEqual(['/auth/refresh']);
    expect(session.current()).toBeNull();
  });

  it('takes a visitor whose cookie still opens back where they were going', async () => {
    const requested: string[] = [];
    http.raw.defaults.adapter = adapterPlaying([
      (config) => {
        requested.push(config.url ?? '');
        return envelopeOf(
          'OK',
          'ok',
          tokenPair({ user: profile({ is_superuser: true, permissions: ['*'] }) }),
          'req-2',
        )(config);
      },
    ]);

    renderApp('/system/users', { user: null, status: 'restoring' });

    expect(await screen.findByRole('heading', { level: 1, name: '用户管理' })).toBeInTheDocument();
    expect(address()).toBe('/system/users');
    expect(requested).toEqual(['/auth/refresh']);
    expect(session.current()).toBe('token-1');
  });

  it('makes a visitor of everybody when the backend cannot be reached at the start', async () => {
    http.raw.defaults.adapter = adapterPlaying([
      () => {
        throw new Error('connection refused');
      },
    ]);

    renderApp('/home', { user: null, status: 'restoring' });

    expect(await screen.findByRole('heading', { level: 1, name: '登录' })).toBeInTheDocument();
  });
});

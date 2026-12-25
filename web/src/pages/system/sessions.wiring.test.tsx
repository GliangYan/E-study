import type { InternalAxiosRequestConfig } from 'axios';

import { screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, expect, it, vi } from 'vitest';

import { http } from '@/shared/api/http';
import { session } from '@/shared/api/session';
import { adapterAnswering, envelopeError, envelopeOf } from '@/test/axios';
import { administrator, pageOf, sessionView, tokenPair } from '@/test/fixtures';
import { renderApp } from '@/test/render';

// Nothing in the application is mocked here: only the transport underneath
// axios. This is for the wire from the page of online sessions to the
// backend: what is asked for, what ending a session sends, and what happens
// to the one who ends their own.

const originalAdapter = http.raw.defaults.adapter;

interface OnTheWire {
  method: string | undefined;
  url: string;
  authorization: string | null;
  params: unknown;
  body: unknown;
}

const wire: OnTheWire[] = [];

/** Writes a request down before answering it. */
function noted(config: InternalAxiosRequestConfig): { requestId: string } {
  wire.push({
    method: config.method,
    url: config.url ?? '',
    authorization: config.headers.get('Authorization')
      ? String(config.headers.get('Authorization'))
      : null,
    params: config.params ?? null,
    body: typeof config.data === 'string' ? JSON.parse(config.data) : (config.data ?? null),
  });
  return { requestId: `req-${wire.length}` };
}

const notFound = envelopeError(404, 'NOT_FOUND', '请求的资源不存在', 'req-0');

afterEach(() => {
  http.raw.defaults.adapter = originalAdapter;
  session.drop();
  wire.length = 0;
});

it('asks for the sessions with the token, and ends one with a request that names it', async () => {
  const user = userEvent.setup();
  http.raw.defaults.adapter = adapterAnswering((config) => {
    const { requestId } = noted(config);
    if (config.url === '/system/online/sessions') {
      return envelopeOf('OK', 'ok', pageOf([sessionView()]), requestId)(config);
    }
    if (config.url === '/system/online/sessions/sid-grace') {
      return envelopeOf(
        'OK',
        'ok',
        { session_id: 'sid-grace', user_id: 9, username: 'grace' },
        requestId,
      )(config);
    }
    return notFound(config);
  });
  session.adopt(tokenPair({ user: administrator() }));
  renderApp('/system/online', { user: administrator() });
  await screen.findByRole('row', { name: /grace/ });

  expect(wire).toEqual([
    {
      method: 'get',
      url: '/system/online/sessions',
      authorization: 'Bearer token-1',
      params: { page: 1, page_size: 20 },
      body: null,
    },
  ]);

  const row = screen
    .getAllByRole('row')
    .find((candidate) => candidate.textContent?.includes('grace'));
  await user.click(within(row ?? document.body).getByRole('button', { name: '下线' }));
  await user.click(await screen.findByRole('button', { name: '确定' }));

  expect(await screen.findByText('已让 grace 下线。')).toBeInTheDocument();
  expect(wire.filter((request) => request.method === 'delete')).toEqual([
    {
      method: 'delete',
      url: '/system/online/sessions/sid-grace',
      authorization: 'Bearer token-1',
      params: null,
      body: null,
    },
  ]);
  // Asked for again, to show who is online now.
  expect(wire.filter((request) => request.method === 'get')).toHaveLength(2);
});

it('is signed out when the session it ended was the one it is on', async () => {
  const user = userEvent.setup();
  let ended = false;
  http.raw.defaults.adapter = adapterAnswering((config) => {
    const { requestId } = noted(config);
    if (config.url === '/system/online/sessions/sid-ada' && config.method === 'delete') {
      ended = true;
      return envelopeOf(
        'OK',
        'ok',
        { session_id: 'sid-ada', user_id: 7, username: 'ada' },
        requestId,
      )(config);
    }
    // Its own access token died with the session: refused, and the refresh
    // cookie renews nothing, so there is nothing left to be signed in with.
    if (config.url === '/system/online/sessions' && ended) {
      return envelopeError(401, 'UNAUTHORIZED', '登录已失效，请重新登录', requestId)(config);
    }
    if (config.url === '/auth/refresh') {
      return envelopeError(
        401,
        'REFRESH_TOKEN_INVALID',
        '登录已失效，请重新登录',
        requestId,
      )(config);
    }
    if (config.url === '/system/online/sessions') {
      return envelopeOf(
        'OK',
        'ok',
        pageOf([sessionView({ id: 'sid-ada', username: 'ada', user_id: 7, current: true })]),
        requestId,
      )(config);
    }
    return notFound(config);
  });
  session.adopt(tokenPair({ user: administrator() }));
  renderApp('/system/online', { user: administrator() });
  await screen.findByRole('row', { name: /ada/ });

  await user.click(screen.getByRole('button', { name: '下线' }));
  await user.click(await screen.findByRole('button', { name: '确定' }));

  // The list is asked for again, refused, the renewal is refused: signed out,
  // and sent back to where they were once they sign in again.
  await vi.waitFor(() => expect(window.location.pathname).toBe('/login'));
  expect(window.location.search).toBe('?from=%2Fsystem%2Fonline');
  expect(session.current()).toBeNull();
  expect(wire.filter((request) => request.url === '/auth/refresh')).toHaveLength(1);
});

import type { AxiosResponse, InternalAxiosRequestConfig } from 'axios';

import { screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, expect, it } from 'vitest';

import { useAuthStore } from '@/auth/store';
import { http } from '@/shared/api/http';
import { session } from '@/shared/api/session';
import { adapterPlaying, envelopeOf, type Answer } from '@/test/axios';
import { profile, tokenPair } from '@/test/fixtures';
import { renderApp } from '@/test/render';

// Nothing in the application is mocked here: only the transport underneath
// axios. This is for the wire from "sign out" in the header to the request
// that ends the session.

const originalAdapter = http.raw.defaults.adapter;

interface OnTheWire {
  method: string | undefined;
  url: string;
  authorization: string | null;
  contentType: string | null;
  body: unknown;
}

const wire: OnTheWire[] = [];

/** Records what the request put on the wire, then answers it. */
function recorded(answer: Answer) {
  return (config: InternalAxiosRequestConfig): AxiosResponse => {
    wire.push({
      method: config.method,
      url: config.url ?? '',
      authorization: String(config.headers.get('Authorization') ?? ''),
      contentType: String(config.headers.get('Content-Type') ?? ''),
      body: config.data,
    });
    return answer(config);
  };
}

afterEach(() => {
  http.raw.defaults.adapter = originalAdapter;
  session.drop();
  wire.length = 0;
});

const address = () => `${window.location.pathname}${window.location.search}`;

it('ends the session on the backend with the token it was given, then leaves', async () => {
  const user = userEvent.setup();
  wire.length = 0;
  http.raw.defaults.adapter = adapterPlaying([recorded(envelopeOf('OK', 'ok', null, 'req-1'))]);
  // A session as the application holds it after a sign-in: the token in memory,
  // never anywhere a page could read it back. The page is one that asks the
  // backend for nothing, so that the one scripted answer is the sign-out's.
  session.adopt(tokenPair());
  const view = renderApp('/account/password', { user: profile() });

  await user.click(await screen.findByRole('button', { name: 'Ada' }));
  await user.click(await screen.findByRole('menuitem', { name: '退出登录' }));

  expect(await screen.findByRole('heading', { level: 1, name: '登录' })).toBeInTheDocument();
  expect(address()).toBe('/login?from=%2Faccount%2Fpassword');
  expect(session.current()).toBeNull();
  expect(useAuthStore.getState()).toMatchObject({ status: 'anonymous', user: null });

  expect(wire).toEqual([
    {
      method: 'post',
      url: '/auth/logout',
      authorization: 'Bearer token-1',
      // The backend answers 415 to a request without a JSON content type.
      contentType: 'application/json',
      body: '{}',
    },
  ]);
  view.unmount();
});

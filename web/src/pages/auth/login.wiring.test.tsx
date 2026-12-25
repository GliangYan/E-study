import type { AxiosResponse, InternalAxiosRequestConfig } from 'axios';

import { screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it } from 'vitest';

import { http } from '@/shared/api/http';
import { session } from '@/shared/api/session';
import { adapterPlaying, envelopeError, envelopeOf, type Answer } from '@/test/axios';
import { profile, tokenPair } from '@/test/fixtures';
import { renderApp } from '@/test/render';

// Nothing in the application is mocked here: only the transport underneath
// axios. This is for the wire from the sign-in form through the session to
// the request that follows it.

const PASSWORD = 'correct horse battery staple';

const originalAdapter = http.raw.defaults.adapter;

afterEach(() => {
  http.raw.defaults.adapter = originalAdapter;
  session.drop();
});

interface OnTheWire {
  url: string;
  authorization: string | null;
  body: unknown;
}

/** Records what each request put on the wire, then answers it. */
function recorded(answer: Answer): Answer {
  return (config: InternalAxiosRequestConfig): AxiosResponse => {
    const authorization = config.headers.get('Authorization');
    wire.push({
      url: config.url ?? '',
      authorization: authorization == null ? null : String(authorization),
      body: config.data,
    });
    return answer(config);
  };
}

const wire: OnTheWire[] = [];

async function signIn(user: ReturnType<typeof userEvent.setup>): Promise<void> {
  await user.type(await screen.findByRole('textbox', { name: '用户名' }), 'ada');
  await user.type(screen.getByLabelText('密码'), PASSWORD);
  await user.click(screen.getByRole('button', { name: '登录' }));
}

describe('signing in, wired to the real request layer', () => {
  it('sends what was typed, keeps the token off the page, and carries it to the next request', async () => {
    const user = userEvent.setup();
    wire.length = 0;
    http.raw.defaults.adapter = adapterPlaying([
      recorded(envelopeOf('OK', 'ok', tokenPair(), 'req-1')),
      recorded(envelopeOf('OK', 'ok', profile({ display_name: 'Ada' }), 'req-2')),
    ]);
    renderApp('/login?from=%2Faccount%2Fprofile', { user: null, status: 'anonymous' });

    await signIn(user);

    expect(await screen.findByRole('heading', { level: 1, name: '个人资料' })).toBeInTheDocument();
    expect(wire.map((request) => request.url)).toEqual(['/auth/login', '/auth/me']);
    expect(JSON.parse(String(wire[0]?.body))).toEqual({
      username: 'ada',
      password: PASSWORD,
      captcha_id: null,
      captcha_code: null,
    });
    // The sign-in carries no token; the request after it carries the one it got.
    expect(wire[0]?.authorization).toBeNull();
    expect(wire[1]?.authorization).toBe('Bearer token-1');
  });

  it('ends on the sign-in page, with the reason, when the credentials are wrong', async () => {
    const user = userEvent.setup();
    http.raw.defaults.adapter = adapterPlaying([
      recorded(envelopeError(401, 'INVALID_CREDENTIALS', '用户名或密码不正确', 'req-3')),
    ]);
    renderApp('/login', { user: null, status: 'anonymous' });

    await signIn(user);

    expect(await screen.findByText('用户名或密码不正确')).toBeInTheDocument();
    expect(session.current()).toBeNull();
  });
});

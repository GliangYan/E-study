import { screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, expect, it } from 'vitest';

import { http } from '@/shared/api/http';
import { session } from '@/shared/api/session';
import { adapterAnswering, envelopeError, envelopeOf } from '@/test/axios';
import { administrator, pageOf, roleView, userView } from '@/test/fixtures';
import { renderApp } from '@/test/render';

// Nothing in the application is mocked here: only the transport underneath
// axios. This is for the wire from the page of users to the backend: what a
// page is asked for, and what switching a user off sends.

const originalAdapter = http.raw.defaults.adapter;

interface OnTheWire {
  method: string | undefined;
  url: string;
  params: unknown;
  authorization: string | null;
  body: unknown;
}

const wire: OnTheWire[] = [];

/** Answers what the page of users asks for, recording each request first. */
const answering = adapterAnswering((config) => {
  wire.push({
    method: config.method,
    url: config.url ?? '',
    params: config.params ?? null,
    authorization: config.headers.get('Authorization')
      ? String(config.headers.get('Authorization'))
      : null,
    body: typeof config.data === 'string' ? JSON.parse(config.data) : (config.data ?? null),
  });
  const requestId = `req-${wire.length}`;
  if (config.url === '/system/users') {
    return envelopeOf('OK', 'ok', pageOf([userView()]), requestId)(config);
  }
  if (config.url === '/system/roles') {
    return envelopeOf('OK', 'ok', [roleView()], requestId)(config);
  }
  if (config.url === '/system/users/9/status') {
    return envelopeOf('OK', 'ok', userView({ status: 'disabled' }), requestId)(config);
  }
  return envelopeError(404, 'NOT_FOUND', '请求的资源不存在', requestId)(config);
});

afterEach(() => {
  http.raw.defaults.adapter = originalAdapter;
  session.drop();
  wire.length = 0;
});

it('asks for the page with its filters in the query string, carrying the token', async () => {
  http.raw.defaults.adapter = answering;
  session.adopt({
    access_token: 'token-1',
    expires_in: 900,
    token_type: 'Bearer',
    user: administrator(),
  });

  renderApp('/system/users?username=ada&status=disabled&page=2', { user: administrator() });
  await screen.findByRole('row', { name: /grace/ });

  expect(wire).toEqual([
    {
      method: 'get',
      url: '/system/users',
      // The names are the backend's, and what was left out is left out.
      params: { page: 2, page_size: 20, username: 'ada', status: 'disabled' },
      authorization: 'Bearer token-1',
      body: null,
    },
    expect.objectContaining({
      method: 'get',
      url: '/system/roles',
      authorization: 'Bearer token-1',
    }),
  ]);
});

it('switches a user off with a request that says exactly that', async () => {
  const user = userEvent.setup();
  http.raw.defaults.adapter = answering;
  session.adopt({
    access_token: 'token-1',
    expires_in: 900,
    token_type: 'Bearer',
    user: administrator(),
  });
  renderApp('/system/users', { user: administrator() });
  await screen.findByRole('row', { name: /grace/ });
  const row = screen
    .getAllByRole('row')
    .find((candidate) => candidate.textContent?.includes('grace'));

  await user.click(within(row ?? document.body).getByRole('button', { name: '停用' }));
  await user.click(await screen.findByRole('button', { name: '确定' }));

  expect(await screen.findByText('已停用 grace。')).toBeInTheDocument();
  expect(wire.filter((request) => request.method === 'put')).toEqual([
    {
      method: 'put',
      url: '/system/users/9/status',
      params: null,
      authorization: 'Bearer token-1',
      body: { status: 'disabled' },
    },
  ]);
  // The list is asked for again, to show the user as they now are.
  expect(wire.filter((request) => request.url === '/system/users')).toHaveLength(2);
});

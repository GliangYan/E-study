import { screen } from '@testing-library/react';
import { afterEach, expect, it } from 'vitest';

import { http } from '@/shared/api/http';
import { session } from '@/shared/api/session';
import { adapterAnswering, envelopeError, envelopeOf } from '@/test/axios';
import { administrator, loginLogView, operationLogView, pageOf, tokenPair } from '@/test/fixtures';
import { renderApp } from '@/test/render';

// Nothing in the application is mocked here: only the transport underneath
// axios. This is for the wire from the page of logs to the backend: how the
// filters in the address become the query string the backend reads.

const originalAdapter = http.raw.defaults.adapter;

interface OnTheWire {
  method: string | undefined;
  url: string;
  authorization: string | null;
  params: unknown;
}

const wire: OnTheWire[] = [];

const answering = adapterAnswering((config) => {
  wire.push({
    method: config.method,
    url: config.url ?? '',
    authorization: config.headers.get('Authorization')
      ? String(config.headers.get('Authorization'))
      : null,
    params: config.params ?? null,
  });
  const requestId = `req-${wire.length}`;
  if (config.url === '/system/logs/login') {
    return envelopeOf('OK', 'ok', pageOf([loginLogView()]), requestId)(config);
  }
  if (config.url === '/system/logs/operation') {
    return envelopeOf('OK', 'ok', pageOf([operationLogView()]), requestId)(config);
  }
  return envelopeError(404, 'NOT_FOUND', '请求的资源不存在', requestId)(config);
});

afterEach(() => {
  http.raw.defaults.adapter = originalAdapter;
  session.drop();
  wire.length = 0;
});

it('asks for the login attempts with the filters as the backend reads them, carrying the token', async () => {
  http.raw.defaults.adapter = answering;
  session.adopt(tokenPair({ user: administrator() }));
  renderApp(
    '/system/logs?username=grace&result=failure&from=2026-12-01T00%3A00%3A00%2B08%3A00&to=2026-12-11T23%3A59%3A59%2B08%3A00&page=2',
    { user: administrator() },
  );
  await screen.findByRole('row', { name: /grace/ });

  expect(wire).toEqual([
    {
      method: 'get',
      url: '/system/logs/login',
      authorization: 'Bearer token-1',
      // The backend's own names, and the moments as they stand in the address.
      params: {
        page: 2,
        page_size: 20,
        username: 'grace',
        result: 'failure',
        from: '2026-12-01T00:00:00+08:00',
        to: '2026-12-11T23:59:59+08:00',
      },
    },
  ]);
});

it('asks for the writes with their module, and for the other list not at all', async () => {
  http.raw.defaults.adapter = answering;
  session.adopt(tokenPair({ user: administrator() }));
  renderApp('/system/logs?tab=operation&module=role', { user: administrator() });
  await screen.findByRole('row', { name: /ada/ });

  expect(wire).toEqual([
    {
      method: 'get',
      url: '/system/logs/operation',
      authorization: 'Bearer token-1',
      params: { page: 1, page_size: 20, module: 'role' },
    },
  ]);
});

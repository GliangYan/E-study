import { screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, expect, it } from 'vitest';

import { http } from '@/shared/api/http';
import { session } from '@/shared/api/session';
import { adapterAnswering, envelopeError, envelopeOf } from '@/test/axios';
import { administrator, permissionNode, systemPermissions, tokenPair } from '@/test/fixtures';
import { renderApp } from '@/test/render';

// Nothing in the application is mocked here: only the transport underneath
// axios. This is for the wire from the page of permissions to the backend:
// what is asked for, and what making a permission sends.

const originalAdapter = http.raw.defaults.adapter;

interface OnTheWire {
  method: string | undefined;
  url: string;
  authorization: string | null;
  body: unknown;
}

const wire: OnTheWire[] = [];

/** Answers what the page of permissions asks for, recording each request first. */
const answering = adapterAnswering((config) => {
  wire.push({
    method: config.method,
    url: config.url ?? '',
    authorization: config.headers.get('Authorization')
      ? String(config.headers.get('Authorization'))
      : null,
    body: typeof config.data === 'string' ? JSON.parse(config.data) : (config.data ?? null),
  });
  const requestId = `req-${wire.length}`;
  if (config.url === '/system/permissions') {
    const made = permissionNode({
      id: 70,
      name: '导入用户',
      code: 'system:user:import',
      kind: 'button',
    });
    return envelopeOf(
      'OK',
      'ok',
      config.method === 'post' ? made : systemPermissions(),
      requestId,
    )(config);
  }
  return envelopeError(404, 'NOT_FOUND', '请求的资源不存在', requestId)(config);
});

afterEach(() => {
  http.raw.defaults.adapter = originalAdapter;
  session.drop();
  wire.length = 0;
});

it('asks for the tree with the token, and makes a permission with a request that says exactly what', async () => {
  const user = userEvent.setup();
  http.raw.defaults.adapter = answering;
  session.adopt(tokenPair({ user: administrator() }));
  renderApp('/system/permissions', { user: administrator() });
  await screen.findByRole('row', { name: /用户管理/ });

  // The tree once, for the list: there is nothing else to ask for until something is done.
  expect(wire).toEqual([
    { method: 'get', url: '/system/permissions', authorization: 'Bearer token-1', body: null },
  ]);

  const row = screen
    .getAllByRole('row')
    .find((candidate) => candidate.textContent?.includes('用户管理'));
  await user.click(within(row ?? document.body).getByRole('button', { name: '添加下级' }));
  const drawer = await screen.findByRole('dialog');
  await user.type(within(drawer).getByRole('textbox', { name: '名称' }), '导入用户');
  await user.type(within(drawer).getByRole('textbox', { name: '权限码' }), 'system:user:import');
  await user.click(within(drawer).getByRole('button', { name: '保存' }));

  expect(await screen.findByText('已创建权限 system:user:import。')).toBeInTheDocument();
  expect(wire.filter((request) => request.method === 'post')).toEqual([
    {
      method: 'post',
      url: '/system/permissions',
      authorization: 'Bearer token-1',
      body: {
        parent_id: 10,
        name: '导入用户',
        code: 'system:user:import',
        kind: 'button',
        sort_order: 0,
      },
    },
  ]);
  // The tree is asked for again, to show what there is now.
  expect(wire.filter((request) => request.method === 'get')).toHaveLength(2);
});

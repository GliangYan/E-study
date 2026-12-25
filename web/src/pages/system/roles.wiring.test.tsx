import { screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, expect, it } from 'vitest';

import { http } from '@/shared/api/http';
import { session } from '@/shared/api/session';
import { adapterAnswering, envelopeError, envelopeOf } from '@/test/axios';
import { administrator, roleView, systemPermissions, tokenPair } from '@/test/fixtures';
import { renderApp } from '@/test/render';

// Nothing in the application is mocked here: only the transport underneath
// axios. This is for the wire from the page of roles to the backend: what is
// asked for, and what giving a role a permission sends.

const originalAdapter = http.raw.defaults.adapter;

interface OnTheWire {
  method: string | undefined;
  url: string;
  authorization: string | null;
  body: unknown;
}

const wire: OnTheWire[] = [];

/** Answers what the page of roles asks for, recording each request first. */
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
  if (config.url === '/system/roles') {
    return envelopeOf('OK', 'ok', [roleView()], requestId)(config);
  }
  if (config.url === '/system/permissions') {
    return envelopeOf('OK', 'ok', systemPermissions(), requestId)(config);
  }
  if (config.url === '/system/roles/3/permissions') {
    return envelopeOf('OK', 'ok', roleView(), requestId)(config);
  }
  return envelopeError(404, 'NOT_FOUND', '请求的资源不存在', requestId)(config);
});

afterEach(() => {
  http.raw.defaults.adapter = originalAdapter;
  session.drop();
  wire.length = 0;
});

it('asks for the roles with the token, and gives a permission with a request that says exactly which', async () => {
  const user = userEvent.setup();
  http.raw.defaults.adapter = answering;
  session.adopt(tokenPair({ user: administrator() }));
  renderApp('/system/roles', { user: administrator() });
  await screen.findByRole('row', { name: /学习者/ });

  expect(wire).toEqual([
    { method: 'get', url: '/system/roles', authorization: 'Bearer token-1', body: null },
  ]);

  const row = screen
    .getAllByRole('row')
    .find((candidate) => candidate.textContent?.includes('学习者'));
  await user.click(within(row ?? document.body).getByRole('button', { name: '分配权限' }));
  const dialog = await screen.findByRole('dialog');
  const node = within(dialog).getByRole('treeitem', { name: /^编辑角色/ });
  await user.click(node.querySelector('.ant-tree-checkbox') ?? node);
  await user.click(within(dialog).getByRole('button', { name: '保存' }));

  expect(await screen.findByText('已更新 学习者 的权限。')).toBeInTheDocument();
  expect(wire.filter((request) => request.url === '/system/roles/3/permissions')).toEqual([
    {
      method: 'put',
      url: '/system/roles/3/permissions',
      authorization: 'Bearer token-1',
      // Exactly these: the backend makes the role hold what is sent, and nothing else.
      body: { permission_codes: ['system:role:update'] },
    },
  ]);
  // The roles are asked for again, to show what the role may do now.
  expect(wire.filter((request) => request.url === '/system/roles')).toHaveLength(2);
});

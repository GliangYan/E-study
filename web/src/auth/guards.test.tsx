import { screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { profile } from '@/test/fixtures';
import { renderApp } from '@/test/render';

// The guards are asked about states of the application, not about requests.
// A restore that never answers keeps the application in the state a test put
// it in.
vi.mock('@/shared/api/session', () => ({
  session: {
    refresh: vi.fn<() => Promise<never>>(() => new Promise<never>(() => {})),
    adopt: vi.fn<(pair: unknown) => void>(),
    drop: vi.fn<() => void>(),
    end: vi.fn<() => void>(),
    current: () => null,
    onEnded: () => () => {},
  },
}));

const address = () => `${window.location.pathname}${window.location.search}`;

describe('who gets into the application', () => {
  it('shows nothing but a notice while it is not known who is signed in', async () => {
    renderApp('/home', { user: null, status: 'restoring' });

    await waitFor(() => expect(screen.getByText('正在加载…')).toBeInTheDocument());
    expect(screen.queryByRole('heading')).not.toBeInTheDocument();
  });

  it('sends a visitor to sign in, and remembers where they were going', async () => {
    renderApp('/system/users?page=2', { user: null, status: 'anonymous' });

    expect(await screen.findByRole('heading', { level: 1, name: '登录' })).toBeInTheDocument();
    expect(address()).toBe('/login?from=%2Fsystem%2Fusers%3Fpage%3D2');
  });

  it('lets the pages that need no sign-in be reached without one', async () => {
    renderApp('/register', { user: null, status: 'anonymous' });

    expect(await screen.findByRole('heading', { level: 1, name: '注册' })).toBeInTheDocument();
    expect(address()).toBe('/register');
  });

  it('takes the application to the home page for whoever is signed in', async () => {
    renderApp('/', { user: profile() });

    expect(await screen.findByRole('heading', { level: 1, name: '今日任务' })).toBeInTheDocument();
    expect(address()).toBe('/home');
  });

  it('holds a user on an initial password at the page where it is changed', async () => {
    renderApp('/home', { user: profile({ must_change_password: true }) });

    expect(await screen.findByRole('heading', { level: 1, name: '修改密码' })).toBeInTheDocument();
    expect(address()).toBe('/account/password?from=%2Fhome');
  });

  it('lets that user stay on the page where the password is changed', async () => {
    renderApp('/account/password', { user: profile({ must_change_password: true }) });

    expect(await screen.findByRole('heading', { level: 1, name: '修改密码' })).toBeInTheDocument();
    expect(address()).toBe('/account/password');
  });

  it('shows the forbidden page, and not the page asked for, without the permission', async () => {
    renderApp('/system/users', { user: profile({ permissions: [] }) });

    expect(await screen.findByRole('heading', { level: 1, name: '没有权限' })).toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: '用户管理' })).not.toBeInTheDocument();
  });

  it.each([
    ['who holds it', ['system:user:view']],
    ['the super administrator, who holds everything', ['*']],
  ])('lets in %s', async (_case, permissions) => {
    renderApp('/system/users', { user: profile({ permissions }) });

    expect(await screen.findByRole('heading', { level: 1, name: '用户管理' })).toBeInTheDocument();
  });

  it.each([
    ['/system/roles', '角色管理', 'system:role:view'],
    ['/system/permissions', '权限管理', 'system:permission:view'],
    ['/system/online', '在线用户', 'system:online:view'],
    ['/system/logs', '日志查询', 'system:log:view'],
  ])('asks for the permission behind %s', async (path, title, permission) => {
    const refused = renderApp(path, { user: profile({ permissions: [] }) });
    expect(await refused.findByRole('heading', { level: 1, name: '没有权限' })).toBeInTheDocument();
    refused.unmount();

    renderApp(path, { user: profile({ permissions: [permission ?? ''] }) });
    expect(await screen.findByRole('heading', { level: 1, name: title ?? '' })).toBeInTheDocument();
  });

  it('shows the not-found page for an address that matches no route', async () => {
    renderApp('/no-such-page', { user: profile() });

    expect(
      await screen.findByRole('heading', { level: 1, name: '页面不存在' }),
    ).toBeInTheDocument();
  });

  it('shows the not-found page to a visitor as well, without sending them anywhere', async () => {
    renderApp('/no-such-page', { user: null, status: 'anonymous' });

    expect(
      await screen.findByRole('heading', { level: 1, name: '页面不存在' }),
    ).toBeInTheDocument();
    expect(address()).toBe('/no-such-page');
  });
});

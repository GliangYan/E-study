import type { QueryClient } from '@tanstack/react-query';

import { screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { useAuthStore } from '@/auth/store';
import { fetchMe, logout } from '@/shared/api/auth';
import { ApiError } from '@/shared/api/envelope';
import { profile, systemMenus } from '@/test/fixtures';
import { renderApp } from '@/test/render';
import { NARROW_WINDOW } from './AppLayout';

vi.mock('@/shared/api/auth');

const logoutMock = vi.mocked(logout);
const fetchMeMock = vi.mocked(fetchMe);

/** Whoever holds every system permission, with the sidebar that goes with it. */
const admin = (): ReturnType<typeof profile> =>
  profile({ is_superuser: true, permissions: ['*'], menus: systemMenus() });

const address = () => `${window.location.pathname}${window.location.search}`;

const navigation = (): HTMLElement | null => screen.queryByRole('navigation', { name: '主导航' });

async function signOutFrom(user: ReturnType<typeof userEvent.setup>): Promise<void> {
  await user.click(await screen.findByRole('button', { name: 'Ada' }));
  await user.click(await screen.findByRole('menuitem', { name: '退出登录' }));
}

beforeEach(() => {
  logoutMock.mockReset();
  fetchMeMock.mockReset();
  fetchMeMock.mockResolvedValue(profile({ display_name: 'Ada' }));
  window.localStorage.removeItem('estudy.sidebar');
});

describe('the layout around the pages', () => {
  it('shows the pages the user may see, and no others', async () => {
    // The backend sent the whole sidebar; the permissions say one page is open.
    renderApp('/system/users', {
      user: profile({ permissions: ['system:user:view'], menus: systemMenus() }),
    });

    expect(await screen.findByRole('link', { name: '用户管理' })).toBeInTheDocument();
    expect(screen.getByText('系统管理')).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: '角色管理' })).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: '日志查询' })).not.toBeInTheDocument();
  });

  it('has no sidebar at all when there is nothing to put in it', async () => {
    renderApp('/home', { user: profile() });

    expect(await screen.findByRole('heading', { level: 1 })).toBeInTheDocument();
    expect(navigation()).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '收起菜单' })).not.toBeInTheDocument();
    // The way home is there whoever is signed in.
    expect(screen.getByRole('link', { name: 'E study' })).toHaveAttribute('href', '/home');
  });

  it('starts with the folder of the current page open', async () => {
    renderApp('/system/logs', { user: admin() });

    expect(await screen.findByRole('link', { name: '日志查询' })).toBeInTheDocument();
  });

  it('marks the page the user is on', async () => {
    renderApp('/system/roles', { user: admin() });

    expect(await screen.findByRole('link', { name: '角色管理' })).toHaveAttribute(
      'aria-current',
      'page',
    );
    expect(screen.getByRole('link', { name: '用户管理' })).not.toHaveAttribute('aria-current');
  });

  it('goes where a page of the sidebar leads', async () => {
    const user = userEvent.setup();
    renderApp('/system/users', { user: admin() });
    await screen.findByRole('link', { name: '角色管理' });

    await user.click(screen.getByRole('link', { name: '角色管理' }));

    expect(await screen.findByRole('heading', { level: 1, name: '角色管理' })).toBeInTheDocument();
    expect(address()).toBe('/system/roles');
    expect(screen.getByRole('link', { name: '角色管理' })).toHaveAttribute('aria-current', 'page');
  });

  it('names the user in the header', async () => {
    const user = userEvent.setup();
    renderApp('/home', { user: admin() });

    await user.click(await screen.findByRole('button', { name: 'Ada' }));

    expect(await screen.findByRole('menuitem', { name: '个人资料' })).toBeInTheDocument();
    expect(screen.getByRole('menuitem', { name: '修改密码' })).toBeInTheDocument();
    expect(screen.getByRole('menuitem', { name: '退出登录' })).toBeInTheDocument();
  });

  it('brings the user to their profile and to the page where the password is changed', async () => {
    const user = userEvent.setup();
    renderApp('/home', { user: admin() });

    await user.click(await screen.findByRole('button', { name: 'Ada' }));
    await user.click(await screen.findByRole('menuitem', { name: '个人资料' }));

    expect(await screen.findByRole('heading', { level: 1, name: '个人资料' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Ada' }));
    await user.click(await screen.findByRole('menuitem', { name: '修改密码' }));

    expect(await screen.findByRole('heading', { level: 1, name: '修改密码' })).toBeInTheDocument();
    expect(address()).toBe('/account/password');
  });

  it('collapses the sidebar, says which way it is, and remembers', async () => {
    const user = userEvent.setup();
    const first = renderApp('/system/users', { user: admin() });
    const fold = await screen.findByRole('button', { name: '收起菜单' });
    expect(fold).toHaveAttribute('aria-expanded', 'true');

    await user.click(fold);

    expect(screen.getByRole('button', { name: '展开菜单' })).toHaveAttribute(
      'aria-expanded',
      'false',
    );
    first.unmount();

    renderApp('/system/users', { user: admin() });

    expect(await screen.findByRole('button', { name: '展开菜单' })).toHaveAttribute(
      'aria-expanded',
      'false',
    );
  });

  it('starts with the menu folded on a narrow window, and opens it when asked', async () => {
    const user = userEvent.setup();
    // jsdom has no window to measure: the layout is told it is too narrow for a page beside an open menu.
    const real = window.matchMedia;
    window.matchMedia = (query) =>
      Object.defineProperty(real(query), 'matches', { value: query === NARROW_WINDOW });
    try {
      renderApp('/system/users', { user: admin() });

      const unfold = await screen.findByRole('button', { name: '展开菜单' });
      expect(unfold).toHaveAttribute('aria-expanded', 'false');

      await user.click(unfold);

      expect(screen.getByRole('button', { name: '收起菜单' })).toHaveAttribute(
        'aria-expanded',
        'true',
      );
      // What was asked for is what the next page starts with.
      expect(window.localStorage.getItem('estudy.sidebar')).toBe('expanded');
    } finally {
      window.matchMedia = real;
    }
  });

  it('folds the overlay after following a link on a narrow screen', async () => {
    const user = userEvent.setup();
    const real = window.matchMedia;
    window.matchMedia = (query) =>
      Object.defineProperty(real(query), 'matches', { value: query === NARROW_WINDOW });
    try {
      renderApp('/system/users', { user: admin() });
      await user.click(await screen.findByRole('button', { name: '展开菜单' }));
      await user.click(await screen.findByRole('link', { name: '角色管理' }));
      await screen.findByRole('heading', { level: 1, name: '角色管理' });
      expect(screen.getByRole('button', { name: '展开菜单' })).toHaveAttribute(
        'aria-expanded',
        'false',
      );
    } finally {
      window.matchMedia = real;
    }
  });

  it('lets a keyboard go straight past the sidebar to the content', async () => {
    renderApp('/home', { user: admin() });

    const skip = await screen.findByRole('link', { name: '跳到主要内容' });
    const content = document.getElementById(skip.getAttribute('href')?.slice(1) ?? '');

    expect(content).not.toBeNull();
    expect(content).toContainElement(screen.getByRole('heading', { level: 1 }));
  });

  it('gives every button words to be known by', async () => {
    renderApp('/system/users', { user: admin() });
    await screen.findByRole('link', { name: '用户管理' });
    // What assistive technology would read: the label given, or the words on it.
    const wordsOf = (button: HTMLElement): string =>
      button.getAttribute('aria-label') ?? button.textContent?.trim() ?? '';

    const nameless = screen.getAllByRole('button').filter((button) => wordsOf(button) === '');

    expect(nameless.map((button) => button.outerHTML)).toEqual([]);
  });
});

describe('signing out', () => {
  /** The keys of everything still in the cache that holds data: what was fetched and not forgotten. */
  const fetchedStill = (queryClient: QueryClient): unknown[] =>
    queryClient
      .getQueryCache()
      .getAll()
      .filter((query) => query.state.data !== undefined)
      .map((query) => query.queryKey);

  it('ends the session, forgets what was fetched, and leaves', async () => {
    const user = userEvent.setup();
    logoutMock.mockResolvedValue(null);
    const { queryClient } = renderApp('/system/users', { user: admin() });
    const fetchedForTheUser = ['something', 'fetched', 'for', 'this', 'user'];
    queryClient.setQueryData(fetchedForTheUser, { rows: [1, 2] });
    await screen.findByRole('link', { name: '用户管理' });
    expect(fetchedStill(queryClient)).toEqual([fetchedForTheUser]);

    await signOutFrom(user);

    await waitFor(() => expect(address()).toBe('/login?from=%2Fsystem%2Fusers'));
    expect(logoutMock).toHaveBeenCalledTimes(1);
    expect(useAuthStore.getState()).toMatchObject({ status: 'anonymous', user: null });
    expect(fetchedStill(queryClient)).toEqual([]);
    expect(await screen.findByRole('heading', { level: 1, name: '登录' })).toBeInTheDocument();
  });

  it('stays signed in, and says so, when the backend cannot be told', async () => {
    const user = userEvent.setup();
    logoutMock.mockRejectedValue(
      new ApiError({
        code: 'NETWORK_ERROR',
        message: '无法连接到服务器',
        status: 0,
        requestId: '',
      }),
    );
    renderApp('/system/users', { user: admin() });
    await screen.findByRole('link', { name: '用户管理' });

    await signOutFrom(user);

    expect(await screen.findByText('无法连接到服务器')).toBeInTheDocument();
    expect(screen.getByText('还没有退出登录，请重试。')).toBeInTheDocument();
    expect(address()).toBe('/system/users');
    expect(useAuthStore.getState().status).toBe('authenticated');
  });

  it('quotes the request of a sign-out the backend refused', async () => {
    const user = userEvent.setup();
    logoutMock.mockRejectedValue(
      new ApiError({
        code: 'INTERNAL_ERROR',
        message: '服务内部出错了，请稍后再试',
        status: 500,
        requestId: 'req-12',
      }),
    );
    renderApp('/home', { user: admin() });
    await screen.findByRole('button', { name: 'Ada' });

    await signOutFrom(user);

    expect(await screen.findByText('服务内部出错了，请稍后再试')).toBeInTheDocument();
    expect(screen.getByText('请求编号：req-12')).toBeInTheDocument();
  });

  it('leaves anyway when the backend says there is no session left to end', async () => {
    const user = userEvent.setup();
    logoutMock.mockRejectedValue(
      new ApiError({ code: 'UNAUTHORIZED', message: '请先登录', status: 401, requestId: 'req-13' }),
    );
    const { queryClient } = renderApp('/home', { user: admin() });
    queryClient.setQueryData(['something', 'fetched'], { rows: [1] });
    await screen.findByRole('button', { name: 'Ada' });

    await signOutFrom(user);

    await waitFor(() => expect(address()).toBe('/login?from=%2Fhome'));
    expect(useAuthStore.getState().status).toBe('anonymous');
    expect(fetchedStill(queryClient)).toEqual([]);
  });
});

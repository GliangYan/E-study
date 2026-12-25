import dayjs from 'dayjs';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { endSession, fetchSessions } from '@/shared/api/sessions';
import { ApiError } from '@/shared/api/envelope';
import { administrator, pageOf, sessionView } from '@/test/fixtures';
import { renderApp } from '@/test/render';

vi.mock('@/shared/api/sessions');

const fetchSessionsMock = vi.mocked(fetchSessions);
const endSessionMock = vi.mocked(endSession);

/** What a moment comes to in the reader's own time. */
const local = (moment: string) => dayjs(moment).format('YYYY-MM-DD HH:mm:ss');

const rowOf = (text: string): HTMLElement => {
  const row = screen.getAllByRole('row').find((candidate) => candidate.textContent?.includes(text));
  if (!row) throw new Error(`there is no row with ${text} in it`);
  return row;
};

function renderSessions(url = '/system/online', permissions: string[] = ['*']) {
  const everything = permissions.includes('*');
  return renderApp(url, {
    user: administrator({
      is_superuser: everything,
      permissions,
      roles: everything ? ['super_admin'] : ['viewer'],
    }),
  });
}

beforeEach(() => {
  fetchSessionsMock.mockReset().mockResolvedValue(pageOf([sessionView()]));
  endSessionMock
    .mockReset()
    .mockResolvedValue({ session_id: 'sid-grace', user_id: 9, username: 'grace' });
});

describe('the sessions that are online', () => {
  it('lists them: whose, since when, last seen when, from where and on what', async () => {
    renderSessions();

    const row = await screen.findByRole('row', { name: /grace/ });
    expect(within(row).getByText(local('2026-12-11T08:30:00Z'))).toBeInTheDocument();
    expect(within(row).getByText(local('2026-12-11T08:58:00Z'))).toBeInTheDocument();
    expect(within(row).getByText('203.0.113.7')).toBeInTheDocument();
    expect(within(row).getByText('Safari 17 · iPad')).toBeInTheDocument();
  });

  it('marks the one the user is signed in with', async () => {
    fetchSessionsMock.mockResolvedValue(
      pageOf([sessionView({ id: 'sid-ada', username: 'ada', current: true })]),
    );
    renderSessions();

    const row = await screen.findByRole('row', { name: /ada/ });
    expect(within(row).getByText('当前会话')).toBeInTheDocument();
  });

  it('asks for the sessions of the user named, and keeps that in the address', async () => {
    const user = userEvent.setup();
    renderSessions();
    await screen.findByRole('row', { name: /grace/ });

    await user.type(screen.getByRole('textbox', { name: '用户名' }), 'ada');
    await user.click(screen.getByRole('button', { name: '查询' }));

    await waitFor(() => expect(window.location.search).toBe('?username=ada'));
    expect(fetchSessionsMock).toHaveBeenLastCalledWith({ page: 1, pageSize: 20, username: 'ada' });
  });

  it('opens again with the user and the page the address says', async () => {
    renderSessions('/system/online?username=ada&page=2');
    await screen.findByRole('row', { name: /grace/ });

    expect(screen.getByRole('textbox', { name: '用户名' })).toHaveValue('ada');
    expect(fetchSessionsMock).toHaveBeenCalledWith({ page: 2, pageSize: 20, username: 'ada' });
  });

  it('says when it cannot be loaded, quotes the request, and offers to try again', async () => {
    const user = userEvent.setup();
    fetchSessionsMock.mockRejectedValueOnce(
      new ApiError({
        code: 'INTERNAL_ERROR',
        message: '服务内部出错了，请稍后再试',
        status: 500,
        requestId: 'req-71',
      }),
    );
    renderSessions();

    expect(await screen.findByText('服务内部出错了，请稍后再试')).toBeInTheDocument();
    expect(screen.getByText('请求编号：req-71')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: '重试' }));

    expect(await screen.findByRole('row', { name: /grace/ })).toBeInTheDocument();
  });
});

describe('putting a session offline', () => {
  it('does it once that is confirmed, and says whose it was', async () => {
    const user = userEvent.setup();
    renderSessions();
    await screen.findByRole('row', { name: /grace/ });

    await user.click(within(rowOf('grace')).getByRole('button', { name: '下线' }));
    expect(await screen.findByText('让 grace 下线？')).toBeInTheDocument();
    expect(
      screen.getByText('那个浏览器里的登录立刻失效，下一次操作就回到登录页。'),
    ).toBeInTheDocument();
    expect(endSessionMock).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: '确定' }));

    await waitFor(() => expect(endSessionMock).toHaveBeenCalledWith('sid-grace'));
    expect(await screen.findByText('已让 grace 下线。')).toBeInTheDocument();
    // Asked for again, to show who is online now.
    expect(fetchSessionsMock).toHaveBeenCalledTimes(2);
  });

  it('says of the current session that ending it signs this one out too', async () => {
    const user = userEvent.setup();
    fetchSessionsMock.mockResolvedValue(
      pageOf([sessionView({ id: 'sid-ada', username: 'ada', current: true })]),
    );
    renderSessions();
    await screen.findByRole('row', { name: /ada/ });

    await user.click(within(rowOf('ada')).getByRole('button', { name: '下线' }));
    expect(await screen.findByText('让 ada 下线？')).toBeInTheDocument();
    expect(screen.getByText('这是你自己现在用的会话，下线后要重新登录。')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: '确定' }));

    await waitFor(() => expect(endSessionMock).toHaveBeenCalledWith('sid-ada'));
  });

  it('says why the backend refused, quotes the request, and keeps the session', async () => {
    const user = userEvent.setup();
    endSessionMock.mockRejectedValue(
      new ApiError({
        code: 'FORBIDDEN',
        message: '没有权限执行此操作',
        status: 403,
        requestId: 'req-72',
      }),
    );
    renderSessions();
    await screen.findByRole('row', { name: /grace/ });

    await user.click(within(rowOf('grace')).getByRole('button', { name: '下线' }));
    await user.click(await screen.findByRole('button', { name: '确定' }));

    expect(await screen.findByText('没有权限执行此操作')).toBeInTheDocument();
    expect(screen.getByText('请求编号：req-72')).toBeInTheDocument();
    expect(rowOf('grace')).toBeInTheDocument();
  });
});

describe('what there is to do', () => {
  it('is nothing that needs a permission the user does not hold', async () => {
    renderSessions('/system/online', ['system:online:view']);
    await screen.findByRole('row', { name: /grace/ });

    expect(screen.queryByRole('button', { name: '下线' })).not.toBeInTheDocument();
  });
});

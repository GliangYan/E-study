import dayjs from 'dayjs';
import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { fetchLoginLogs, fetchOperationLogs } from '@/shared/api/logs';
import { ApiError } from '@/shared/api/envelope';
import { administrator, loginLogView, operationLogView, pageOf } from '@/test/fixtures';
import { renderApp } from '@/test/render';

vi.mock('@/shared/api/logs');

const fetchLoginLogsMock = vi.mocked(fetchLoginLogs);
const fetchOperationLogsMock = vi.mocked(fetchOperationLogs);

/** What a moment comes to in the reader's own time. */
const local = (moment: string) => dayjs(moment).format('YYYY-MM-DD HH:mm:ss');
/** How the backend takes a moment in a query string (RFC 3339). */
const RFC_3339 = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})$/;

function renderLogs(url = '/system/logs', permissions: string[] = ['*']) {
  const everything = permissions.includes('*');
  return renderApp(url, {
    user: administrator({
      is_superuser: everything,
      permissions,
      roles: everything ? ['super_admin'] : ['viewer'],
    }),
  });
}

/**
 * Types a moment into one of the pickers, the way a person does, and leaves
 * it for the next field. (Enter would ask with what was typed so far, as it
 * does in any field of the filters.)
 */
async function typeMoment(user: ReturnType<typeof userEvent.setup>, picker: string, text: string) {
  const field = screen.getByRole('textbox', { name: picker });
  await user.type(field, text);
  await user.tab();
}

beforeEach(() => {
  fetchLoginLogsMock.mockReset().mockResolvedValue(pageOf([loginLogView()]));
  fetchOperationLogsMock.mockReset().mockResolvedValue(pageOf([operationLogView()]));
});

describe('the login attempts', () => {
  it('lists them: whose, whether it worked and why not, from where and on what, when', async () => {
    renderLogs();

    const row = await screen.findByRole('row', { name: /grace/ });
    expect(within(row).getByText('失败')).toBeInTheDocument();
    expect(within(row).getByText('密码错误')).toBeInTheDocument();
    expect(within(row).getByText('203.0.113.7')).toBeInTheDocument();
    expect(within(row).getByText('Chrome 131 · macOS')).toBeInTheDocument();
    expect(within(row).getByText(local('2026-12-11T08:30:00Z'))).toBeInTheDocument();
  });

  it('asks with the filters the address has, and goes back to the first page when they change', async () => {
    const user = userEvent.setup();
    renderLogs('/system/logs?username=grace&result=failure&page=2');
    await screen.findByRole('row', { name: /grace/ });

    expect(screen.getByRole('textbox', { name: '用户名' })).toHaveValue('grace');
    expect(fetchLoginLogsMock).toHaveBeenCalledWith({
      page: 2,
      pageSize: 20,
      username: 'grace',
      result: 'failure',
    });

    await user.click(screen.getByRole('combobox', { name: '结果' }));
    await user.click(await screen.findByRole('option', { name: '成功' }));
    await user.click(screen.getByRole('button', { name: '查询' }));

    await waitFor(() =>
      expect(fetchLoginLogsMock).toHaveBeenLastCalledWith({
        page: 1,
        pageSize: 20,
        username: 'grace',
        result: 'success',
      }),
    );
  });

  it('sends the time range as moments that carry their time zone', async () => {
    const user = userEvent.setup();
    renderLogs();
    await screen.findByRole('row', { name: /grace/ });

    await typeMoment(user, '开始时间', '2026-12-01 00:00:00');
    await typeMoment(user, '结束时间', '2026-12-11 23:59:59');
    await user.click(screen.getByRole('button', { name: '查询' }));

    await waitFor(() => expect(fetchLoginLogsMock).toHaveBeenCalledTimes(2));
    const [sent] = fetchLoginLogsMock.mock.calls[1] ?? [];
    // Not "2026-12-01" as a bare date, which would be read as another day somewhere else.
    expect(sent?.from).toMatch(RFC_3339);
    expect(sent?.to).toMatch(RFC_3339);
    expect(dayjs(sent?.from).format('YYYY-MM-DD HH:mm:ss')).toBe('2026-12-01 00:00:00');
    expect(dayjs(sent?.to).format('YYYY-MM-DD HH:mm:ss')).toBe('2026-12-11 23:59:59');
  });

  it('keeps the time range in the address, as the moments that were asked for', async () => {
    const user = userEvent.setup();
    renderLogs();
    await screen.findByRole('row', { name: /grace/ });

    await typeMoment(user, '开始时间', '2026-12-01 00:00:00');
    await user.click(screen.getByRole('button', { name: '查询' }));

    await waitFor(() =>
      expect(window.location.search).toMatch(/from=\d{4}-\d{2}-\d{2}T00%3A00%3A00/),
    );
    const asked = new URLSearchParams(window.location.search).get('from') ?? '';
    expect(dayjs(asked).format('YYYY-MM-DD HH:mm:ss')).toBe('2026-12-01 00:00:00');
  });

  it('refuses a range that ends before it starts, before asking', async () => {
    const user = userEvent.setup();
    renderLogs();
    await screen.findByRole('row', { name: /grace/ });

    await typeMoment(user, '开始时间', '2026-12-11 00:00:00');
    await typeMoment(user, '结束时间', '2026-12-01 00:00:00');
    await user.click(screen.getByRole('button', { name: '查询' }));

    expect(await screen.findByText('结束时间不能早于开始时间')).toBeInTheDocument();
    expect(fetchLoginLogsMock).toHaveBeenCalledTimes(1);
  });

  it('says when it cannot be loaded, quotes the request, and offers to try again', async () => {
    const user = userEvent.setup();
    fetchLoginLogsMock.mockRejectedValueOnce(
      new ApiError({
        code: 'INTERNAL_ERROR',
        message: '服务内部出错了，请稍后再试',
        status: 500,
        requestId: 'req-81',
      }),
    );
    renderLogs();

    expect(await screen.findByText('服务内部出错了，请稍后再试')).toBeInTheDocument();
    expect(screen.getByText('请求编号：req-81')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: '重试' }));

    expect(await screen.findByRole('row', { name: /grace/ })).toBeInTheDocument();
  });
});

describe('the writes', () => {
  it('lists them: who did what to which, whether it worked, and how long it took', async () => {
    renderLogs('/system/logs?tab=operation');

    const row = await screen.findByRole('row', { name: /ada/ });
    expect(within(row).getByText('角色')).toBeInTheDocument();
    expect(within(row).getByText('分配权限')).toBeInTheDocument();
    expect(within(row).getByText('learner')).toBeInTheDocument();
    expect(within(row).getByText('成功')).toBeInTheDocument();
    expect(within(row).getByText('12 ms')).toBeInTheDocument();
    expect(fetchOperationLogsMock).toHaveBeenCalledWith({ page: 1, pageSize: 20 });
  });

  it('shows the details of one: what was sent, the request to quote, and what went wrong', async () => {
    const user = userEvent.setup();
    fetchOperationLogsMock.mockResolvedValue(
      pageOf([
        operationLogView({
          success: false,
          error_message: '有不存在或已停用的权限',
          request_id: 'req-44',
        }),
      ]),
    );
    renderLogs('/system/logs?tab=operation');
    await screen.findByRole('row', { name: /ada/ });

    await user.click(
      within(screen.getByRole('row', { name: /ada/ })).getByRole('button', { name: '详情' }),
    );

    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText('req-44')).toBeInTheDocument();
    expect(within(dialog).getByText('有不存在或已停用的权限')).toBeInTheDocument();
    expect(within(dialog).getByText(/"permission_codes"/)).toBeInTheDocument();
    expect(within(dialog).getByText('12 ms')).toBeInTheDocument();
  });

  it('says of a write that sent nothing that nothing was sent', async () => {
    const user = userEvent.setup();
    fetchOperationLogsMock.mockResolvedValue(
      pageOf([
        operationLogView({
          module: 'online',
          action: 'force_logout',
          target: 'session:01a2630a',
          params: null,
        }),
      ]),
    );
    renderLogs('/system/logs?tab=operation');
    await screen.findByRole('row', { name: /ada/ });

    await user.click(screen.getByRole('button', { name: '详情' }));

    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText('在线会话 · 强制下线')).toBeInTheDocument();
    expect(within(dialog).getByText('—')).toBeInTheDocument();
    expect(within(dialog).queryByText('null')).not.toBeInTheDocument();
  });

  it('asks for the writes of one module only', async () => {
    const user = userEvent.setup();
    renderLogs('/system/logs?tab=operation');
    await screen.findByRole('row', { name: /ada/ });

    await user.type(screen.getByRole('textbox', { name: '模块' }), 'role');
    await user.click(screen.getByRole('button', { name: '查询' }));

    await waitFor(() =>
      expect(fetchOperationLogsMock).toHaveBeenLastCalledWith(
        expect.objectContaining({ page: 1, module: 'role' }),
      ),
    );
  });
});

describe('the two lists', () => {
  it('are switched between in the address, and the filters go along', async () => {
    const user = userEvent.setup();
    renderLogs('/system/logs?username=grace');
    await screen.findByRole('row', { name: /grace/ });

    await user.click(screen.getByRole('tab', { name: '操作日志' }));

    expect(await screen.findByRole('tab', { name: '操作日志' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    await waitFor(() => expect(window.location.search).toBe('?username=grace&tab=operation'));
    expect(fetchOperationLogsMock).toHaveBeenCalledWith({
      page: 1,
      pageSize: 20,
      username: 'grace',
    });
    expect(screen.getByRole('textbox', { name: '用户名' })).toHaveValue('grace');

    await user.click(screen.getByRole('tab', { name: '登录日志' }));

    expect(await screen.findByRole('tab', { name: '登录日志' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    await waitFor(() => expect(window.location.search).toBe('?username=grace'));
  });

  it('asks for the other list alone: nothing is asked for until it is looked at', async () => {
    renderLogs('/system/logs');
    await screen.findByRole('row', { name: /grace/ });

    expect(fetchLoginLogsMock).toHaveBeenCalledTimes(1);
    expect(fetchOperationLogsMock).not.toHaveBeenCalled();
  });
});

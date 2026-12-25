import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { fetchRoles } from '@/shared/api/roles';
import { ApiError } from '@/shared/api/envelope';
import {
  createUser,
  deleteUser,
  fetchUsers,
  resetUserPassword,
  setUserRoles,
  setUserStatus,
  updateUser,
} from '@/shared/api/users';
import { administrator, pageOf, roleView, userView } from '@/test/fixtures';
import { renderApp } from '@/test/render';

vi.mock('@/shared/api/users');
vi.mock('@/shared/api/roles');

const fetchUsersMock = vi.mocked(fetchUsers);
const fetchRolesMock = vi.mocked(fetchRoles);
const createUserMock = vi.mocked(createUser);
const updateUserMock = vi.mocked(updateUser);
const setUserRolesMock = vi.mocked(setUserRoles);
const resetUserPasswordMock = vi.mocked(resetUserPassword);
const setUserStatusMock = vi.mocked(setUserStatus);
const deleteUserMock = vi.mocked(deleteUser);

/** An ordinary learner, switched on. */
const grace = (overrides: Partial<ReturnType<typeof userView>> = {}) => userView(overrides);
/** A user switched off, with no role. */
const hopper = () =>
  userView({
    id: 10,
    username: 'hopper',
    display_name: 'Hopper',
    email: null,
    roles: [],
    status: 'disabled',
  });
/** The built-in administrator, as the seed data makes it. */
const builtIn = () =>
  userView({
    id: 1,
    username: 'admin',
    display_name: '系统管理员',
    email: null,
    is_builtin_admin: true,
    roles: ['super_admin'],
  });

const LEARNER = roleView();
const SUPER_ADMINISTRATOR = roleView({
  id: 1,
  name: '超级管理员',
  code: 'super_admin',
  data_scope: 'ALL',
});
const CONTENT_ADMINISTRATOR = roleView({
  id: 2,
  name: '内容管理员',
  code: 'content_admin',
  description: '管理学习内容',
  data_scope: 'ALL',
});

const PASSWORD = 'correct horse battery staple';
const FRESH_PASSWORD = 'a fresh passphrase 2026';

const address = () => `${window.location.pathname}${window.location.search}`;

const rowOf = (username: string): HTMLElement => {
  const row = screen
    .getAllByRole('row')
    .find((candidate) => candidate.textContent?.includes(username));
  if (!row) throw new Error(`there is no row with ${username} in it`);
  return row;
};

/** Whoever holds `permissions`. Only the wildcard makes somebody a super administrator, who then holds everything. */
function renderUsers(url = '/system/users', permissions: string[] = ['*']) {
  const everything = permissions.includes('*');
  return renderApp(url, {
    user: administrator({
      is_superuser: everything,
      permissions,
      roles: everything ? ['super_admin'] : ['viewer'],
    }),
  });
}

async function choose(user: ReturnType<typeof userEvent.setup>, option: string): Promise<void> {
  await user.click(await screen.findByRole('option', { name: option }));
}

async function actOn(user: ReturnType<typeof userEvent.setup>, username: string, action: string) {
  await user.click(within(rowOf(username)).getByRole('button', { name: action }));
}

beforeEach(() => {
  for (const mock of [
    fetchUsersMock,
    fetchRolesMock,
    createUserMock,
    updateUserMock,
    setUserRolesMock,
    resetUserPasswordMock,
    setUserStatusMock,
    deleteUserMock,
  ]) {
    mock.mockReset();
  }
  fetchUsersMock.mockResolvedValue(pageOf([grace(), hopper(), builtIn()]));
  fetchRolesMock.mockResolvedValue([LEARNER, SUPER_ADMINISTRATOR, CONTENT_ADMINISTRATOR]);
  createUserMock.mockResolvedValue(grace({ id: 11, username: 'newcomer' }));
  updateUserMock.mockResolvedValue(grace());
  setUserRolesMock.mockResolvedValue(grace());
  resetUserPasswordMock.mockResolvedValue(null);
  setUserStatusMock.mockResolvedValue(grace({ status: 'disabled' }));
  deleteUserMock.mockResolvedValue(null);
});

describe('the list of users', () => {
  it('is asked for with the filters and the page in the address', async () => {
    renderUsers('/system/users?username=gr&page=2&page_size=50');

    expect(await screen.findByRole('row', { name: /grace/ })).toBeInTheDocument();
    expect(fetchUsersMock).toHaveBeenCalledTimes(1);
    expect(fetchUsersMock).toHaveBeenCalledWith({ page: 2, pageSize: 50, username: 'gr' });
    expect(screen.getByRole('textbox', { name: '用户名' })).toHaveValue('gr');
  });

  it('asks for the next page through the address', async () => {
    const user = userEvent.setup();
    fetchUsersMock.mockResolvedValue(pageOf([grace()], { total: 60 }));
    renderUsers();
    await screen.findByRole('row', { name: /grace/ });

    // The number is a button of its own inside the item of the list, and the
    // locale names it for whoever hears the page rather than sees it.
    await user.click(screen.getByRole('button', { name: '页 2' }));

    await waitFor(() => expect(address()).toBe('/system/users?page=2'));
    expect(fetchUsersMock).toHaveBeenLastCalledWith({ page: 2, pageSize: 20 });
  });

  it('opens again on the page and with the filters the address says', async () => {
    renderUsers('/system/users?status=disabled&page=3');

    expect(await screen.findByRole('row', { name: /hopper/ })).toBeInTheDocument();
    expect(fetchUsersMock).toHaveBeenCalledWith({ page: 3, pageSize: 20, status: 'disabled' });
    expect(screen.getByTitle('停用')).toBeInTheDocument();
  });

  it('goes back to the first page when a filter is asked for', async () => {
    const user = userEvent.setup();
    renderUsers('/system/users?page=3');
    await screen.findByRole('row', { name: /grace/ });

    await user.type(screen.getByRole('textbox', { name: '用户名' }), 'ada');
    await user.click(screen.getByRole('button', { name: '查询' }));

    await waitFor(() => expect(address()).toBe('/system/users?username=ada'));
    expect(fetchUsersMock).toHaveBeenLastCalledWith({ page: 1, pageSize: 20, username: 'ada' });
  });

  it('clears the filters when asked', async () => {
    const user = userEvent.setup();
    renderUsers('/system/users?username=gr&page=2');
    await screen.findByRole('row', { name: /grace/ });

    await user.click(screen.getByRole('button', { name: '重置' }));

    await waitFor(() => expect(address()).toBe('/system/users'));
    expect(screen.getByRole('textbox', { name: '用户名' })).toHaveValue('');
  });

  it('names a role by its name, marks the built-in administrator and whoever is signed in', async () => {
    renderUsers('/system/users', ['*']);
    // Whoever is signed in is on the list too.
    await screen.findByRole('row', { name: /grace/ });

    const graceRow = rowOf('grace');
    expect(within(graceRow).getByText('学习者')).toBeInTheDocument();
    expect(within(graceRow).queryByText('learner')).not.toBeInTheDocument();
    expect(within(rowOf('admin')).getByText('内置管理员')).toBeInTheDocument();
  });

  it('marks the row of whoever is signed in', async () => {
    fetchUsersMock.mockResolvedValue(
      pageOf([userView({ id: 7, username: 'ada', display_name: 'Ada' })]),
    );
    renderUsers();

    expect(
      within(await screen.findByRole('row', { name: /ada/ })).getByText('我'),
    ).toBeInTheDocument();
  });

  it('says when it cannot be loaded, quotes the request, and offers to try again', async () => {
    const user = userEvent.setup();
    fetchUsersMock.mockRejectedValueOnce(
      new ApiError({
        code: 'INTERNAL_ERROR',
        message: '服务内部出错了，请稍后再试',
        status: 500,
        requestId: 'req-41',
      }),
    );
    renderUsers();

    expect(await screen.findByText('服务内部出错了，请稍后再试')).toBeInTheDocument();
    expect(screen.getByText('请求编号：req-41')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: '重试' }));

    expect(await screen.findByRole('row', { name: /grace/ })).toBeInTheDocument();
  });
});

describe('creating a user', () => {
  it('sends what was filled in, with the roles chosen', async () => {
    const user = userEvent.setup();
    renderUsers();
    await screen.findByRole('row', { name: /grace/ });

    await user.click(screen.getByRole('button', { name: '新建用户' }));
    const drawer = await screen.findByRole('dialog');
    await user.type(within(drawer).getByRole('textbox', { name: '用户名' }), 'newcomer');
    await user.type(within(drawer).getByLabelText('初始密码'), PASSWORD);
    await user.type(within(drawer).getByRole('textbox', { name: '显示名' }), '新手');
    await user.click(within(drawer).getByRole('combobox', { name: '角色' }));
    await choose(user, '学习者');
    await user.click(within(drawer).getByRole('button', { name: '保存' }));

    await waitFor(() =>
      expect(createUserMock).toHaveBeenCalledWith({
        username: 'newcomer',
        password: PASSWORD,
        display_name: '新手',
        email: null,
        role_ids: [LEARNER.id],
      }),
    );
    expect(
      await screen.findByText('已创建用户 newcomer。第一次登录时必须改掉初始密码。'),
    ).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
  });

  it('offers a password the backend will take, for whoever would rather not pick one', async () => {
    const user = userEvent.setup();
    renderUsers();
    await screen.findByRole('row', { name: /grace/ });

    await user.click(screen.getByRole('button', { name: '新建用户' }));
    const drawer = await screen.findByRole('dialog');
    await user.click(within(drawer).getByRole('button', { name: '随机生成' }));

    const generated = within(drawer).getByLabelText<HTMLInputElement>('初始密码').value;
    expect(generated).toMatch(/^[A-Za-z0-9]{16}$/);
    expect(generated).toMatch(/[A-Za-z]/);
    expect(generated).toMatch(/[0-9]/);
  });

  it('keeps the form, and puts the objection on the field it is about', async () => {
    const user = userEvent.setup();
    createUserMock.mockRejectedValue(
      new ApiError({
        code: 'VALIDATION_ERROR',
        message: '请求参数有误',
        status: 400,
        requestId: 'req-42',
        details: { field: 'username', message: '这个用户名已被使用' },
      }),
    );
    renderUsers();
    await screen.findByRole('row', { name: /grace/ });

    await user.click(screen.getByRole('button', { name: '新建用户' }));
    const drawer = await screen.findByRole('dialog');
    await user.type(within(drawer).getByRole('textbox', { name: '用户名' }), 'grace');
    await user.type(within(drawer).getByLabelText('初始密码'), PASSWORD);
    await user.click(within(drawer).getByRole('button', { name: '保存' }));

    expect(await within(drawer).findByText('这个用户名已被使用')).toBeInTheDocument();
    expect(within(drawer).getByRole('textbox', { name: '用户名' })).toHaveValue('grace');
  });
});

describe('changing a user', () => {
  it('changes the display name and the email', async () => {
    const user = userEvent.setup();
    renderUsers();
    await screen.findByRole('row', { name: /grace/ });

    await actOn(user, 'grace', '编辑');
    const drawer = await screen.findByRole('dialog');
    await user.clear(within(drawer).getByRole('textbox', { name: '显示名' }));
    await user.type(within(drawer).getByRole('textbox', { name: '显示名' }), 'Grace Hopper');
    await user.clear(within(drawer).getByRole('textbox', { name: '邮箱' }));
    await user.click(within(drawer).getByRole('button', { name: '保存' }));

    await waitFor(() =>
      expect(updateUserMock).toHaveBeenCalledWith(9, { display_name: 'Grace Hopper', email: null }),
    );
    expect(await screen.findByText('已保存 grace 的资料。')).toBeInTheDocument();
  });

  it('gives the user exactly the roles chosen', async () => {
    const user = userEvent.setup();
    renderUsers();
    await screen.findByRole('row', { name: /grace/ });

    await actOn(user, 'grace', '分配角色');
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('combobox', { name: '角色' }));
    await choose(user, '内容管理员');
    await user.click(within(dialog).getByRole('button', { name: '保存' }));

    await waitFor(() =>
      expect(setUserRolesMock).toHaveBeenCalledWith(9, [LEARNER.id, CONTENT_ADMINISTRATOR.id]),
    );
    expect(await screen.findByText('已更新 grace 的角色。')).toBeInTheDocument();
  });

  it('resets the password, and shows it once to be passed on', async () => {
    const user = userEvent.setup();
    renderUsers();
    await screen.findByRole('row', { name: /grace/ });

    await actOn(user, 'grace', '重置密码');
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText('新密码'), FRESH_PASSWORD);
    await user.click(within(dialog).getByRole('button', { name: '重置密码' }));

    await waitFor(() => expect(resetUserPasswordMock).toHaveBeenCalledWith(9, FRESH_PASSWORD));
    // Shown as text to copy, not left in the field it was typed into.
    expect(await within(dialog).findByText(FRESH_PASSWORD)).toBeInTheDocument();
    expect(within(dialog).getByRole('button', { name: '复制' })).toBeInTheDocument();
  });

  it('switches a user off once that is confirmed', async () => {
    const user = userEvent.setup();
    renderUsers();
    await screen.findByRole('row', { name: /grace/ });

    await actOn(user, 'grace', '停用');
    expect(await screen.findByText('停用 grace？')).toBeInTheDocument();
    expect(screen.getByText('对方会立刻下线，之后登不进来。')).toBeInTheDocument();
    expect(setUserStatusMock).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: '确定' }));

    await waitFor(() => expect(setUserStatusMock).toHaveBeenCalledWith(9, 'disabled'));
    expect(await screen.findByText('已停用 grace。')).toBeInTheDocument();
  });

  it('switches a user back on', async () => {
    const user = userEvent.setup();
    renderUsers();
    await screen.findByRole('row', { name: /hopper/ });

    await actOn(user, 'hopper', '启用');

    await waitFor(() => expect(setUserStatusMock).toHaveBeenCalledWith(10, 'active'));
    expect(await screen.findByText('已启用 hopper。')).toBeInTheDocument();
  });

  it('deletes a user once that is confirmed', async () => {
    const user = userEvent.setup();
    renderUsers();
    await screen.findByRole('row', { name: /grace/ });

    await actOn(user, 'grace', '删除');
    expect(await screen.findByText('删除 grace？')).toBeInTheDocument();
    expect(screen.getByText('删除后不能恢复，这个用户名之后可以给别人用。')).toBeInTheDocument();
    expect(deleteUserMock).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: '确定' }));

    await waitFor(() => expect(deleteUserMock).toHaveBeenCalledWith(9));
    expect(await screen.findByText('已删除 grace。')).toBeInTheDocument();
  });

  it('says why the backend refused, quotes the request, and keeps the user', async () => {
    const user = userEvent.setup();
    deleteUserMock.mockRejectedValue(
      new ApiError({ code: 'CONFLICT', message: '不能删除自己', status: 409, requestId: 'req-43' }),
    );
    renderUsers();
    await screen.findByRole('row', { name: /grace/ });

    await actOn(user, 'grace', '删除');
    await user.click(await screen.findByRole('button', { name: '确定' }));

    expect(await screen.findByText('不能删除自己')).toBeInTheDocument();
    expect(screen.getByText('请求编号：req-43')).toBeInTheDocument();
    expect(rowOf('grace')).toBeInTheDocument();
  });
});

describe('what there is to do', () => {
  it('is nothing that needs a permission the user does not hold', async () => {
    renderUsers('/system/users', ['system:user:view']);
    await screen.findByRole('row', { name: /grace/ });

    expect(screen.queryByRole('button', { name: '新建用户' })).not.toBeInTheDocument();
    for (const action of ['编辑', '分配角色', '重置密码', '停用', '删除']) {
      expect(screen.queryByRole('button', { name: action })).not.toBeInTheDocument();
    }
  });

  it('lets a user be deleted only by whoever may do that', async () => {
    renderUsers('/system/users', ['system:user:view', 'system:user:update']);
    await screen.findByRole('row', { name: /grace/ });

    expect(within(rowOf('grace')).getByRole('button', { name: '编辑' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '删除' })).not.toBeInTheDocument();
  });

  it('is nothing at all for a user who has been deleted', async () => {
    fetchUsersMock.mockResolvedValue(pageOf([userView({ status: 'deleted' })]));
    renderUsers();

    const row = await screen.findByRole('row', { name: /grace/ });
    expect(within(row).queryByRole('button')).not.toBeInTheDocument();
    expect(within(row).getByText('已删除')).toBeInTheDocument();
  });
});

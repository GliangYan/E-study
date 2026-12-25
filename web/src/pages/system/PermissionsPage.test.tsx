import type { PermissionNode } from '@/shared/api/types';

import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import {
  createPermission,
  deletePermission,
  fetchPermissionTree,
  updatePermission,
} from '@/shared/api/permissions';
import { ApiError } from '@/shared/api/envelope';
import { administrator, permissionNode, systemPermissions } from '@/test/fixtures';
import { renderApp } from '@/test/render';

vi.mock('@/shared/api/permissions');

const fetchTreeMock = vi.mocked(fetchPermissionTree);
const createPermissionMock = vi.mocked(createPermission);
const updatePermissionMock = vi.mocked(updatePermission);
const deletePermissionMock = vi.mocked(deletePermission);

/** An endpoint, switched off: the kind that has no route, and the state a page must keep showing. */
const SWITCHED_OFF_ENDPOINT = permissionNode({
  id: 60,
  name: '同步题库',
  code: 'practice:bank:sync',
  kind: 'api',
  sort_order: 60,
  enabled: false,
});

/** The seed tree with a switched-off endpoint in it. */
function catalogue(): PermissionNode[] {
  const [root] = systemPermissions();
  if (!root) throw new Error('the seed tree has no root');
  return [{ ...root, children: [...root.children, SWITCHED_OFF_ENDPOINT] }];
}

const rowOf = (name: string): HTMLElement => {
  const row = screen.getAllByRole('row').find((candidate) => candidate.textContent?.includes(name));
  if (!row) throw new Error(`there is no row with ${name} in it`);
  return row;
};

function renderPermissions(url = '/system/permissions', permissions: string[] = ['*']) {
  const everything = permissions.includes('*');
  return renderApp(url, {
    user: administrator({
      is_superuser: everything,
      permissions,
      roles: everything ? ['super_admin'] : ['viewer'],
    }),
  });
}

async function actOn(user: ReturnType<typeof userEvent.setup>, name: string, action: string) {
  await user.click(within(rowOf(name)).getByRole('button', { name: action }));
}

async function choose(user: ReturnType<typeof userEvent.setup>, option: string): Promise<void> {
  await user.click(await screen.findByRole('option', { name: option }));
}

/** Picks what a permission sits under, in the drawer that is already open: by its name, as a person reads it. */
async function putUnder(
  user: ReturnType<typeof userEvent.setup>,
  drawer: HTMLElement,
  name: string,
) {
  await user.click(within(drawer).getByRole('combobox', { name: '上级' }));
  const place = await screen.findByRole('treeitem', { name: new RegExp(`^${name}`) });
  await user.click(within(place).getByText(name));
}

beforeEach(() => {
  for (const mock of [
    fetchTreeMock,
    createPermissionMock,
    updatePermissionMock,
    deletePermissionMock,
  ]) {
    mock.mockReset();
  }
  fetchTreeMock.mockResolvedValue(catalogue());
  createPermissionMock.mockResolvedValue(SWITCHED_OFF_ENDPOINT);
  updatePermissionMock.mockResolvedValue(SWITCHED_OFF_ENDPOINT);
  deletePermissionMock.mockResolvedValue(null);
});

describe('the tree of permissions', () => {
  it('shows the whole of it: what each one is, its route, and the ones switched off', async () => {
    renderPermissions();

    const page = await screen.findByRole('row', { name: /用户管理/ });
    expect(within(page).getByText('system:user:view')).toBeInTheDocument();
    expect(within(page).getByText('页面')).toBeInTheDocument();
    expect(within(page).getByText('/system/users')).toBeInTheDocument();
    expect(within(page).getByText('10')).toBeInTheDocument();
    const action = rowOf('新建用户');
    expect(within(action).getByText('操作')).toBeInTheDocument();
    // A button has no route, and the place is kept rather than left blank.
    expect(within(action).getAllByText('—').length).toBeGreaterThan(0);
    const endpoint = rowOf('同步题库');
    expect(within(endpoint).getByText('接口')).toBeInTheDocument();
    expect(within(endpoint).getByText('停用')).toBeInTheDocument();
  });

  it('says when it cannot be loaded, quotes the request, and offers to try again', async () => {
    const user = userEvent.setup();
    fetchTreeMock.mockRejectedValueOnce(
      new ApiError({
        code: 'INTERNAL_ERROR',
        message: '服务内部出错了，请稍后再试',
        status: 500,
        requestId: 'req-61',
      }),
    );
    renderPermissions();

    expect(await screen.findByText('服务内部出错了，请稍后再试')).toBeInTheDocument();
    expect(screen.getByText('请求编号：req-61')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: '重试' }));

    expect(await screen.findByRole('row', { name: /用户管理/ })).toBeInTheDocument();
  });
});

describe('making a permission', () => {
  it('makes a page with its route, under the one chosen', async () => {
    const user = userEvent.setup();
    renderPermissions();
    await screen.findByRole('row', { name: /用户管理/ });

    await user.click(screen.getByRole('button', { name: '新建权限' }));
    const drawer = await screen.findByRole('dialog');
    await putUnder(user, drawer, '系统管理');
    await user.type(within(drawer).getByRole('textbox', { name: '名称' }), '题库管理');
    await user.type(within(drawer).getByRole('textbox', { name: '权限码' }), 'practice:bank:view');
    await user.click(within(drawer).getByRole('combobox', { name: '类型' }));
    await choose(user, '页面');
    await user.type(await within(drawer).findByRole('textbox', { name: '路由' }), '/practice/bank');
    await user.click(within(drawer).getByRole('combobox', { name: '图标' }));
    await choose(user, 'appstore');
    await user.type(within(drawer).getByRole('spinbutton', { name: '排序' }), '10');
    await user.click(within(drawer).getByRole('button', { name: '保存' }));

    await waitFor(() => expect(createPermissionMock).toHaveBeenCalledTimes(1));
    expect(createPermissionMock.mock.calls[0]?.[0]).toEqual({
      parent_id: 1,
      name: '题库管理',
      code: 'practice:bank:view',
      kind: 'menu',
      path: '/practice/bank',
      icon: 'appstore',
      sort_order: 10,
    });
    expect(await screen.findByText('已创建权限 practice:bank:view。')).toBeInTheDocument();
  });

  it('asks nothing of a route for a button, and sends none', async () => {
    const user = userEvent.setup();
    renderPermissions();
    await screen.findByRole('row', { name: /用户管理/ });

    await user.click(screen.getByRole('button', { name: '新建权限' }));
    const drawer = await screen.findByRole('dialog');
    await user.type(within(drawer).getByRole('textbox', { name: '名称' }), '新建题库');
    await user.type(
      within(drawer).getByRole('textbox', { name: '权限码' }),
      'practice:bank:create',
    );
    await user.click(within(drawer).getByRole('combobox', { name: '类型' }));
    await choose(user, '操作');
    expect(within(drawer).queryByRole('textbox', { name: '路由' })).not.toBeInTheDocument();
    await user.click(within(drawer).getByRole('button', { name: '保存' }));

    await waitFor(() => expect(createPermissionMock).toHaveBeenCalledTimes(1));
    expect(createPermissionMock.mock.calls[0]?.[0]).toEqual({
      parent_id: null,
      name: '新建题库',
      code: 'practice:bank:create',
      kind: 'button',
      sort_order: 0,
    });
  });

  it('refuses a page without a route before asking the backend', async () => {
    const user = userEvent.setup();
    renderPermissions();
    await screen.findByRole('row', { name: /用户管理/ });

    await user.click(screen.getByRole('button', { name: '新建权限' }));
    const drawer = await screen.findByRole('dialog');
    await user.type(within(drawer).getByRole('textbox', { name: '名称' }), '题库管理');
    await user.type(within(drawer).getByRole('textbox', { name: '权限码' }), 'practice:bank:view');
    await user.click(within(drawer).getByRole('combobox', { name: '类型' }));
    await choose(user, '页面');
    await user.click(within(drawer).getByRole('button', { name: '保存' }));

    expect(await within(drawer).findByText('请输入路由')).toBeInTheDocument();
    expect(createPermissionMock).not.toHaveBeenCalled();

    await user.type(within(drawer).getByRole('textbox', { name: '路由' }), 'practice/bank');
    await user.click(within(drawer).getByRole('button', { name: '保存' }));

    expect(await within(drawer).findByText('菜单的路由须以 / 开头')).toBeInTheDocument();
    expect(createPermissionMock).not.toHaveBeenCalled();
  });

  it('starts one under the row it was asked of', async () => {
    const user = userEvent.setup();
    renderPermissions();
    await screen.findByRole('row', { name: /用户管理/ });

    await actOn(user, '用户管理', '添加下级');
    const drawer = await screen.findByRole('dialog');
    await user.type(within(drawer).getByRole('textbox', { name: '名称' }), '导入用户');
    await user.type(within(drawer).getByRole('textbox', { name: '权限码' }), 'system:user:import');
    await user.click(within(drawer).getByRole('button', { name: '保存' }));

    await waitFor(() => expect(createPermissionMock).toHaveBeenCalledTimes(1));
    expect(createPermissionMock.mock.calls[0]?.[0]).toMatchObject({
      parent_id: 10,
      kind: 'button',
    });
  });

  it("keeps the form, and puts the backend's objection on the field it is about", async () => {
    const user = userEvent.setup();
    createPermissionMock.mockRejectedValue(
      new ApiError({
        code: 'VALIDATION_ERROR',
        message: '请求参数有误',
        status: 400,
        requestId: 'req-62',
        details: { field: 'code', message: '这个权限码已被使用' },
      }),
    );
    renderPermissions();
    await screen.findByRole('row', { name: /用户管理/ });

    await user.click(screen.getByRole('button', { name: '新建权限' }));
    const drawer = await screen.findByRole('dialog');
    await user.type(within(drawer).getByRole('textbox', { name: '名称' }), '题库管理');
    await user.type(within(drawer).getByRole('textbox', { name: '权限码' }), 'practice:bank:view');
    await user.click(within(drawer).getByRole('button', { name: '保存' }));

    expect(await within(drawer).findByText('这个权限码已被使用')).toBeInTheDocument();
    expect(within(drawer).getByRole('textbox', { name: '名称' })).toHaveValue('题库管理');
  });
});

describe('changing a permission', () => {
  it('changes what it is called and whether it is on; never its code, nor what it stands for', async () => {
    const user = userEvent.setup();
    renderPermissions();
    await screen.findByRole('row', { name: /用户管理/ });

    await actOn(user, '用户管理', '编辑');
    const drawer = await screen.findByRole('dialog');
    expect(within(drawer).getByRole('textbox', { name: '权限码' })).toBeDisabled();
    expect(within(drawer).getByRole('combobox', { name: '类型' })).toBeDisabled();
    const name = within(drawer).getByRole('textbox', { name: '名称' });
    await user.clear(name);
    await user.type(name, '账号管理');
    await user.click(within(drawer).getByRole('switch', { name: '启用' }));
    await user.click(within(drawer).getByRole('button', { name: '保存' }));

    await waitFor(() => expect(updatePermissionMock).toHaveBeenCalledTimes(1));
    expect(updatePermissionMock).toHaveBeenCalledWith(10, {
      parent_id: 1,
      name: '账号管理',
      path: '/system/users',
      icon: 'user',
      sort_order: 10,
      enabled: false,
    });
    expect(await screen.findByText('已保存 账号管理。')).toBeInTheDocument();
  });

  it('says of a switched-off one that it is off, and keeps it off when only the name changes', async () => {
    const user = userEvent.setup();
    renderPermissions();
    await screen.findByRole('row', { name: /同步题库/ });

    await actOn(user, '同步题库', '编辑');
    const drawer = await screen.findByRole('dialog');
    expect(within(drawer).getByRole('switch', { name: '启用' })).toHaveAttribute(
      'aria-checked',
      'false',
    );
    const name = within(drawer).getByRole('textbox', { name: '名称' });
    await user.clear(name);
    await user.type(name, '同步课程');
    await user.click(within(drawer).getByRole('button', { name: '保存' }));

    // Sent on purpose: the backend reads a request without it as "switch it on".
    await waitFor(() =>
      expect(updatePermissionMock).toHaveBeenCalledWith(60, {
        parent_id: null,
        name: '同步课程',
        path: '',
        icon: null,
        sort_order: 60,
        enabled: false,
      }),
    );
  });

  it('moves it under the one chosen, when asked', async () => {
    const user = userEvent.setup();
    renderPermissions();
    await screen.findByRole('row', { name: /日志查询/ });

    await actOn(user, '日志查询', '编辑');
    const drawer = await screen.findByRole('dialog');
    await putUnder(user, drawer, '角色管理');
    await user.click(within(drawer).getByRole('button', { name: '保存' }));

    await waitFor(() =>
      expect(updatePermissionMock).toHaveBeenCalledWith(50, {
        parent_id: 20,
        name: '日志查询',
        path: '/system/logs',
        icon: 'file_text',
        sort_order: 50,
        enabled: true,
      }),
    );
  });

  it('offers no place under itself, nor under its own children', async () => {
    const user = userEvent.setup();
    renderPermissions();
    await screen.findByRole('row', { name: /用户管理/ });

    await actOn(user, '用户管理', '编辑');
    const drawer = await screen.findByRole('dialog');
    await user.click(within(drawer).getByRole('combobox', { name: '上级' }));
    const places = await screen.findByRole('tree');

    expect(within(places).getByRole('treeitem', { name: /^系统管理/ })).not.toHaveAttribute(
      'aria-disabled',
      'true',
    );
    expect(within(places).getByRole('treeitem', { name: /^用户管理/ })).toHaveAttribute(
      'aria-disabled',
      'true',
    );
    expect(within(places).getByRole('treeitem', { name: /^新建用户/ })).toHaveAttribute(
      'aria-disabled',
      'true',
    );
  });

  it('deletes one once that is confirmed', async () => {
    const user = userEvent.setup();
    renderPermissions();
    await screen.findByRole('row', { name: /日志查询/ });

    await actOn(user, '日志查询', '删除');
    expect(await screen.findByText('删除 日志查询？')).toBeInTheDocument();
    expect(screen.getByText('还有下级权限、或有角色在用时删不掉。')).toBeInTheDocument();
    expect(deletePermissionMock).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: '确定' }));

    await waitFor(() => expect(deletePermissionMock).toHaveBeenCalledWith(50));
    expect(await screen.findByText('已删除 日志查询。')).toBeInTheDocument();
  });

  it('says why the backend refused, quotes the request, and keeps the permission', async () => {
    const user = userEvent.setup();
    deletePermissionMock.mockRejectedValue(
      new ApiError({
        code: 'CONFLICT',
        message: '有 2 个角色在使用这个权限，先取消授予',
        status: 409,
        requestId: 'req-63',
      }),
    );
    renderPermissions();
    await screen.findByRole('row', { name: /日志查询/ });

    await actOn(user, '日志查询', '删除');
    await user.click(await screen.findByRole('button', { name: '确定' }));

    expect(await screen.findByText('有 2 个角色在使用这个权限，先取消授予')).toBeInTheDocument();
    expect(screen.getByText('请求编号：req-63')).toBeInTheDocument();
    expect(rowOf('日志查询')).toBeInTheDocument();
  });
});

describe('what there is to do', () => {
  it('is nothing that needs a permission the user does not hold', async () => {
    renderPermissions('/system/permissions', ['system:permission:view']);
    await screen.findByRole('row', { name: /用户管理/ });

    expect(screen.queryByRole('button', { name: '新建权限' })).not.toBeInTheDocument();
    for (const action of ['添加下级', '编辑', '删除']) {
      expect(screen.queryByRole('button', { name: action })).not.toBeInTheDocument();
    }
  });

  it('is only what the user may do', async () => {
    renderPermissions('/system/permissions', [
      'system:permission:view',
      'system:permission:update',
    ]);
    await screen.findByRole('row', { name: /用户管理/ });

    expect(within(rowOf('用户管理')).getByRole('button', { name: '编辑' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '删除' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '新建权限' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '添加下级' })).not.toBeInTheDocument();
  });
});

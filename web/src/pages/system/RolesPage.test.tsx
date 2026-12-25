import { screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { fetchPermissionTree } from '@/shared/api/permissions';
import {
  createRole,
  deleteRole,
  fetchRoles,
  setRolePermissions,
  updateRole,
} from '@/shared/api/roles';
import { ApiError } from '@/shared/api/envelope';
import { administrator, permissionNode, roleView, systemPermissions } from '@/test/fixtures';
import { renderApp } from '@/test/render';

vi.mock('@/shared/api/roles');
vi.mock('@/shared/api/permissions');

const fetchRolesMock = vi.mocked(fetchRoles);
const fetchPermissionTreeMock = vi.mocked(fetchPermissionTree);
const createRoleMock = vi.mocked(createRole);
const updateRoleMock = vi.mocked(updateRole);
const setRolePermissionsMock = vi.mocked(setRolePermissions);
const deleteRoleMock = vi.mocked(deleteRole);

/** The one role that holds everything, and whose permissions are nobody's to give. */
const SUPER_ADMINISTRATOR = roleView({
  id: 1,
  name: '超级管理员',
  code: 'super_admin',
  description: '拥有全部权限',
  data_scope: 'ALL',
  permissions: ['*'],
});
const CONTENT_ADMINISTRATOR = roleView({
  id: 2,
  name: '内容管理员',
  code: 'content_admin',
  description: '管理学习内容',
  data_scope: 'ALL',
  permissions: [],
});
/** A role somebody made, switched on, that may see the roles. */
const EDITOR = roleView({
  id: 7,
  name: '内容运营',
  code: 'content_ops',
  description: '写课程',
  is_builtin: false,
  data_scope: 'SELF',
  permissions: ['system:role:view'],
});

const rowOf = (name: string): HTMLElement => {
  const row = screen.getAllByRole('row').find((candidate) => candidate.textContent?.includes(name));
  if (!row) throw new Error(`there is no row with ${name} in it`);
  return row;
};

function renderRoles(url = '/system/roles', permissions: string[] = ['*']) {
  const everything = permissions.includes('*');
  return renderApp(url, {
    user: administrator({
      is_superuser: everything,
      permissions,
      roles: everything ? ['super_admin'] : ['viewer'],
    }),
  });
}

async function actOn(user: ReturnType<typeof userEvent.setup>, roleName: string, action: string) {
  await user.click(within(rowOf(roleName)).getByRole('button', { name: action }));
}

async function choose(user: ReturnType<typeof userEvent.setup>, option: string): Promise<void> {
  await user.click(await screen.findByRole('option', { name: option }));
}

/** Ticks the box of the permission called `name`, in the tree of a dialog that is already open. */
async function give(user: ReturnType<typeof userEvent.setup>, dialog: HTMLElement, name: string) {
  const node = within(dialog).getByRole('treeitem', { name: new RegExp(`^${name}`) });
  const box = node.querySelector('.ant-tree-checkbox');
  if (!box) throw new Error(`the permission ${name} has no box to tick`);
  await user.click(box);
}

beforeEach(() => {
  for (const mock of [
    fetchRolesMock,
    fetchPermissionTreeMock,
    createRoleMock,
    updateRoleMock,
    setRolePermissionsMock,
    deleteRoleMock,
  ]) {
    mock.mockReset();
  }
  fetchRolesMock.mockResolvedValue([SUPER_ADMINISTRATOR, CONTENT_ADMINISTRATOR, EDITOR]);
  fetchPermissionTreeMock.mockResolvedValue(systemPermissions());
  createRoleMock.mockResolvedValue(EDITOR);
  updateRoleMock.mockResolvedValue(EDITOR);
  setRolePermissionsMock.mockResolvedValue(EDITOR);
  deleteRoleMock.mockResolvedValue(null);
});

describe('the list of roles', () => {
  it('says of each role what matters: its code, whose data it reaches, how much it may do', async () => {
    renderRoles();

    const editor = await screen.findByRole('row', { name: /内容运营/ });
    expect(within(editor).getByText('content_ops')).toBeInTheDocument();
    expect(within(editor).getByText('仅自己的数据')).toBeInTheDocument();
    expect(within(editor).getByText('1 条')).toBeInTheDocument();
    const administratorRow = rowOf('超级管理员');
    expect(within(administratorRow).getByText('内置')).toBeInTheDocument();
    expect(within(administratorRow).getByText('全部权限')).toBeInTheDocument();
    expect(within(rowOf('内容管理员')).getByText('全部数据')).toBeInTheDocument();
  });

  it('says when it cannot be loaded, quotes the request, and offers to try again', async () => {
    const user = userEvent.setup();
    fetchRolesMock.mockRejectedValueOnce(
      new ApiError({
        code: 'INTERNAL_ERROR',
        message: '服务内部出错了，请稍后再试',
        status: 500,
        requestId: 'req-51',
      }),
    );
    renderRoles();

    expect(await screen.findByText('服务内部出错了，请稍后再试')).toBeInTheDocument();
    expect(screen.getByText('请求编号：req-51')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: '重试' }));

    expect(await screen.findByRole('row', { name: /内容运营/ })).toBeInTheDocument();
  });
});

describe('making a role', () => {
  it('sends the role with the permissions ticked, and with the scope chosen', async () => {
    const user = userEvent.setup();
    renderRoles();
    await screen.findByRole('row', { name: /内容运营/ });

    await user.click(screen.getByRole('button', { name: '新建角色' }));
    const drawer = await screen.findByRole('dialog');
    await user.type(within(drawer).getByRole('textbox', { name: '名称' }), '校对');
    await user.type(within(drawer).getByRole('textbox', { name: '角色码' }), 'proofreader');
    await user.type(within(drawer).getByRole('textbox', { name: '说明' }), '改别人写好的');
    await user.click(within(drawer).getByRole('combobox', { name: '数据范围' }));
    await choose(user, '全部数据');
    await give(user, drawer, '角色管理');
    await give(user, drawer, '新建角色');
    await user.click(within(drawer).getByRole('button', { name: '保存' }));

    await waitFor(() => expect(createRoleMock).toHaveBeenCalledTimes(1));
    const [sent] = createRoleMock.mock.calls[0] ?? [];
    expect(sent).toMatchObject({
      name: '校对',
      code: 'proofreader',
      description: '改别人写好的',
      data_scope: 'ALL',
    });
    expect([...(sent?.permission_codes ?? [])].sort()).toEqual([
      'system:role:create',
      'system:role:view',
    ]);
    expect(await screen.findByText('已创建角色 proofreader。')).toBeInTheDocument();
  });

  it('keeps the form, and puts the objection on the field it is about', async () => {
    const user = userEvent.setup();
    createRoleMock.mockRejectedValue(
      new ApiError({
        code: 'VALIDATION_ERROR',
        message: '请求参数有误',
        status: 400,
        requestId: 'req-52',
        details: { field: 'code', message: '这个角色码已被使用' },
      }),
    );
    renderRoles();
    await screen.findByRole('row', { name: /内容运营/ });

    await user.click(screen.getByRole('button', { name: '新建角色' }));
    const drawer = await screen.findByRole('dialog');
    await user.type(within(drawer).getByRole('textbox', { name: '名称' }), '校对');
    await user.type(within(drawer).getByRole('textbox', { name: '角色码' }), 'proofreader');
    await user.click(within(drawer).getByRole('button', { name: '保存' }));

    expect(await within(drawer).findByText('这个角色码已被使用')).toBeInTheDocument();
    expect(within(drawer).getByRole('textbox', { name: '名称' })).toHaveValue('校对');
  });
});

describe('changing a role', () => {
  it('changes what it is called and how far it reaches, and not its code', async () => {
    const user = userEvent.setup();
    renderRoles();
    await screen.findByRole('row', { name: /内容运营/ });

    await actOn(user, '内容运营', '编辑');
    const drawer = await screen.findByRole('dialog');
    expect(within(drawer).getByRole('textbox', { name: '角色码' })).toBeDisabled();
    await user.clear(within(drawer).getByRole('textbox', { name: '名称' }));
    await user.type(within(drawer).getByRole('textbox', { name: '名称' }), '内容主编');
    await user.click(within(drawer).getByRole('switch', { name: '启用' }));
    await user.click(within(drawer).getByRole('button', { name: '保存' }));

    await waitFor(() =>
      expect(updateRoleMock).toHaveBeenCalledWith(7, {
        name: '内容主编',
        description: '写课程',
        data_scope: 'SELF',
        enabled: false,
      }),
    );
    expect(await screen.findByText('已保存 内容主编。')).toBeInTheDocument();
  });

  it('gives the role exactly the permissions ticked', async () => {
    const user = userEvent.setup();
    renderRoles();
    await screen.findByRole('row', { name: /内容运营/ });

    await actOn(user, '内容运营', '分配权限');
    const dialog = await screen.findByRole('dialog');
    // What the role has is ticked already.
    expect(within(dialog).getByRole('treeitem', { name: /^角色管理/ })).toHaveAttribute(
      'aria-checked',
      'true',
    );
    await give(user, dialog, '编辑角色');
    await user.click(within(dialog).getByRole('button', { name: '保存' }));

    await waitFor(() => expect(setRolePermissionsMock).toHaveBeenCalledTimes(1));
    const [id, codes] = setRolePermissionsMock.mock.calls[0] ?? [];
    expect(id).toBe(7);
    expect([...(codes ?? [])].sort()).toEqual(['system:role:update', 'system:role:view']);
    expect(await screen.findByText('已更新 内容运营 的权限。')).toBeInTheDocument();
  });

  it('does not send a permission the role held that has been switched off since', async () => {
    const user = userEvent.setup();
    fetchRolesMock.mockResolvedValue([
      { ...EDITOR, permissions: ['system:role:view', 'system:role:delete'] },
    ]);
    fetchPermissionTreeMock.mockResolvedValue([
      permissionNode({ id: 20, name: '角色管理', code: 'system:role:view' }, [
        permissionNode({
          id: 23,
          name: '删除角色',
          code: 'system:role:delete',
          kind: 'button',
          enabled: false,
        }),
      ]),
    ]);
    renderRoles();
    await screen.findByRole('row', { name: /内容运营/ });

    await actOn(user, '内容运营', '分配权限');
    const dialog = await screen.findByRole('dialog');
    // It is not shown as ticked, so it is not something anybody could untick.
    const switchedOff = within(dialog).getByRole('treeitem', { name: /^删除角色/ });
    expect(within(switchedOff).getByRole('checkbox')).toHaveAttribute('aria-checked', 'false');
    await give(user, dialog, '角色管理');
    await user.click(within(dialog).getByRole('button', { name: '保存' }));

    // Only what the tree can give: with that one in the list the backend would refuse the lot.
    await waitFor(() => expect(setRolePermissionsMock).toHaveBeenCalledWith(7, []));
  });

  it('has no way to give the super administrator permissions: it has them all', async () => {
    renderRoles();
    await screen.findByRole('row', { name: /超级管理员/ });

    expect(
      within(rowOf('超级管理员')).queryByRole('button', { name: '分配权限' }),
    ).not.toBeInTheDocument();
    expect(within(rowOf('超级管理员')).getByText('全部权限')).toBeInTheDocument();
  });

  it('does not let a permission that is switched off be given', async () => {
    const user = userEvent.setup();
    fetchPermissionTreeMock.mockResolvedValue([
      permissionNode(
        { id: 30, name: '权限管理', code: 'system:permission:view', path: '/system/permissions' },
        [
          permissionNode({
            id: 31,
            name: '新建权限',
            code: 'system:permission:create',
            kind: 'button',
            enabled: false,
          }),
          permissionNode({
            id: 32,
            name: '编辑权限',
            code: 'system:permission:update',
            kind: 'button',
          }),
        ],
      ),
    ]);
    renderRoles();
    await screen.findByRole('row', { name: /内容管理员/ });

    await actOn(user, '内容管理员', '分配权限');
    const dialog = await screen.findByRole('dialog');
    const switchedOff = within(dialog).getByRole('treeitem', { name: /^新建权限/ });

    expect(switchedOff).toHaveAttribute('aria-disabled', 'true');
    expect(within(dialog).getByText('已停用')).toBeInTheDocument();
  });

  it('deletes a role once that is confirmed', async () => {
    const user = userEvent.setup();
    renderRoles();
    await screen.findByRole('row', { name: /内容运营/ });

    await actOn(user, '内容运营', '删除');
    expect(await screen.findByText('删除 内容运营？')).toBeInTheDocument();
    expect(screen.getByText('还有用户持有这个角色时删不掉，要先取消分配。')).toBeInTheDocument();
    expect(deleteRoleMock).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: '确定' }));

    await waitFor(() => expect(deleteRoleMock).toHaveBeenCalledWith(7));
    expect(await screen.findByText('已删除 内容运营。')).toBeInTheDocument();
  });

  it('says why the backend refused, quotes the request, and keeps the role', async () => {
    const user = userEvent.setup();
    deleteRoleMock.mockRejectedValue(
      new ApiError({
        code: 'CONFLICT',
        message: '有 2 个用户持有这个角色，先取消分配',
        status: 409,
        requestId: 'req-53',
      }),
    );
    renderRoles();
    await screen.findByRole('row', { name: /内容运营/ });

    await actOn(user, '内容运营', '删除');
    await user.click(await screen.findByRole('button', { name: '确定' }));

    expect(await screen.findByText('有 2 个用户持有这个角色，先取消分配')).toBeInTheDocument();
    expect(screen.getByText('请求编号：req-53')).toBeInTheDocument();
    expect(rowOf('内容运营')).toBeInTheDocument();
  });

  it('offers no way to delete a built-in role: whoever asks, the backend refuses', async () => {
    renderRoles();
    await screen.findByRole('row', { name: /内容运营/ });

    expect(
      within(rowOf('超级管理员')).queryByRole('button', { name: '删除' }),
    ).not.toBeInTheDocument();
    expect(
      within(rowOf('内容管理员')).queryByRole('button', { name: '删除' }),
    ).not.toBeInTheDocument();
    expect(within(rowOf('内容运营')).getByRole('button', { name: '删除' })).toBeInTheDocument();
  });
});

describe('what there is to do', () => {
  it('is nothing that needs a permission the user does not hold', async () => {
    renderRoles('/system/roles', ['system:role:view']);
    await screen.findByRole('row', { name: /内容运营/ });

    expect(screen.queryByRole('button', { name: '新建角色' })).not.toBeInTheDocument();
    for (const action of ['编辑', '分配权限', '删除']) {
      expect(screen.queryByRole('button', { name: action })).not.toBeInTheDocument();
    }
  });

  it('is only what the user may do', async () => {
    renderRoles('/system/roles', ['system:role:view', 'system:role:update']);
    await screen.findByRole('row', { name: /内容运营/ });

    expect(within(rowOf('内容运营')).getByRole('button', { name: '编辑' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '删除' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '新建角色' })).not.toBeInTheDocument();
  });
});

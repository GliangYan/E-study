import type { DataScope, RoleView } from '@/shared/api/types';
import type { TableProps } from 'antd';

import { PlusOutlined } from '@ant-design/icons';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { App, Button, Popconfirm, Table, Tag, Typography } from 'antd';
import { type ReactNode, useState } from 'react';

import { Can } from '@/auth/Can';
import { ROLES_KEY } from '@/shared/api/keys';
import { SUPER_ADMINISTRATOR_ROLE, deleteRole, fetchRoles } from '@/shared/api/roles';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { LoadFailure } from '@/shared/ui/LoadFailure';

import { RoleFormDrawer } from './roles/RoleFormDrawer';
import { RolePermissionsModal } from './roles/RolePermissionsModal';

/** The codes this page's buttons need. Giving a role its permissions is part of changing it. */
const CREATE = 'system:role:create';
const CHANGE = 'system:role:update';
const REMOVE = 'system:role:delete';

const SCOPE_NAMES: Record<DataScope, string> = {
  SELF: '仅自己的数据',
  ALL: '全部数据',
};

/**
 * Every role there is, and everything an administrator does to one.
 *
 * What can never be done has no button — giving the super administrator
 * permissions, deleting a built-in role. What depends on the moment — whether
 * users still hold a role, who is asking — is the backend's to decide. It
 * says so in its answer, and that is what is shown.
 */
export function RolesPage() {
  const { message } = App.useApp();
  const queryClient = useQueryClient();
  const roles = useQuery({ queryKey: ROLES_KEY, queryFn: () => fetchRoles() });

  const [failure, setFailure] = useState<{ error: unknown } | null>(null);
  const [formOpenFor, setFormOpenFor] = useState<{ role: RoleView | null } | null>(null);
  const [permissionsOpenFor, setPermissionsOpenFor] = useState<RoleView | null>(null);

  const hearOf = (error: unknown): void => setFailure({ error });
  // The list is asked for again after every change, so it shows what is true now.
  const refresh = (): void => void queryClient.invalidateQueries({ queryKey: ROLES_KEY });
  // What is said once something was done to a role: said of that role, and not
  // of whatever the backend happened to answer with.
  const done = (said: (role: RoleView) => string) => ({
    onSuccess: (_result: unknown, role: RoleView) => {
      message.success(said(role));
      refresh();
    },
    onError: hearOf,
  });

  const remove = useMutation({
    mutationFn: (role: RoleView) => deleteRole(role.id),
    ...done((role) => `已删除 ${role.name}。`),
  });

  const actionsFor = (role: RoleView): ReactNode => (
    <div className="table-actions">
      <Can code={CHANGE}>
        <Button type="link" size="small" onClick={() => setFormOpenFor({ role })}>
          编辑
        </Button>
        {/* The super administrator holds every permission, and always will: there is nothing to give it. */}
        {role.code === SUPER_ADMINISTRATOR_ROLE ? null : (
          <Button type="link" size="small" onClick={() => setPermissionsOpenFor(role)}>
            分配权限
          </Button>
        )}
      </Can>
      <Can code={REMOVE}>
        {/* A built-in role is nobody's to delete, whoever asks: there is no button that can only end in a refusal. */}
        {role.is_builtin ? null : (
          <Popconfirm
            title={`删除 ${role.name}？`}
            description="还有用户持有这个角色时删不掉，要先取消分配。"
            okText="确定"
            cancelText="取消"
            okButtonProps={{ danger: true }}
            onConfirm={() => remove.mutate(role)}
          >
            <Button type="link" size="small" danger>
              删除
            </Button>
          </Popconfirm>
        )}
      </Can>
    </div>
  );

  const columns: NonNullable<TableProps<RoleView>['columns']> = [
    {
      title: '名称',
      dataIndex: 'name',
      render: (name: string, role) => (
        <span className="cell-with-tags">
          {name}
          {role.is_builtin ? <Tag>内置</Tag> : null}
        </span>
      ),
    },
    { title: '角色码', dataIndex: 'code', render: (code: string) => <code>{code}</code> },
    {
      title: '数据范围',
      dataIndex: 'data_scope',
      render: (scope: DataScope) => SCOPE_NAMES[scope],
    },
    {
      title: '权限',
      dataIndex: 'permissions',
      // The super administrator is linked to none, and has them all.
      render: (codes: string[], role) =>
        role.code === SUPER_ADMINISTRATOR_ROLE ? '全部权限' : `${codes.length} 条`,
    },
    {
      title: '状态',
      dataIndex: 'enabled',
      render: (enabled: boolean) => (enabled ? <Tag color="success">启用</Tag> : <Tag>停用</Tag>),
    },
    {
      title: '说明',
      dataIndex: 'description',
      render: (description: string) => description || '—',
    },
    { title: '操作', key: 'actions', render: (_value, role) => actionsFor(role) },
  ];

  return (
    <main className="page page--wide">
      <div className="page-heading">
        <Typography.Title level={1}>角色管理</Typography.Title>
        <Can code={CREATE}>
          <Button
            type="primary"
            icon={<PlusOutlined aria-hidden="true" />}
            onClick={() => setFormOpenFor({ role: null })}
          >
            新建角色
          </Button>
        </Can>
      </div>
      {failure ? (
        <div className="page-notice">
          <ErrorAlert error={failure.error} onClose={() => setFailure(null)} />
        </div>
      ) : null}
      <LoadFailure of={roles} />
      {/* Few enough to be one list: there is no paging to it. */}
      <Table<RoleView>
        rowKey="id"
        columns={columns}
        dataSource={roles.data ?? []}
        // The first load is waited for; a later one is not, so the rows stay to be read.
        loading={roles.isPending}
        pagination={false}
        size="middle"
        locale={{ emptyText: '还没有角色' }}
      />

      {formOpenFor ? (
        <RoleFormDrawer
          role={formOpenFor.role}
          onClose={() => setFormOpenFor(null)}
          onSaved={(sent, created) => {
            message.success(created ? `已创建角色 ${sent.code}。` : `已保存 ${sent.name}。`);
            setFormOpenFor(null);
            refresh();
          }}
        />
      ) : null}
      {permissionsOpenFor ? (
        <RolePermissionsModal
          role={permissionsOpenFor}
          onClose={() => setPermissionsOpenFor(null)}
          // Said of the role the dialog was opened for, which is what was changed.
          onSaved={() => {
            message.success(`已更新 ${permissionsOpenFor.name} 的权限。`);
            setPermissionsOpenFor(null);
            refresh();
          }}
        />
      ) : null}
    </main>
  );
}

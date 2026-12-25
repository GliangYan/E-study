import type { PermissionKind, PermissionNode } from '@/shared/api/types';
import type { TableProps } from 'antd';

import { PlusOutlined } from '@ant-design/icons';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { App, Button, Popconfirm, Table, Tag, Typography } from 'antd';
import { type ReactNode, useState } from 'react';

import { Can } from '@/auth/Can';
import { PERMISSIONS_KEY } from '@/shared/api/keys';
import { deletePermission } from '@/shared/api/permissions';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { LoadFailure } from '@/shared/ui/LoadFailure';
import { iconNamed } from '@/layouts/menuIcons';

import { KIND_NAMES } from './permissionKinds';
import { PermissionFormDrawer } from './permissions/PermissionFormDrawer';
import { usePermissionTree } from './usePermissionTree';

/** The codes this page's buttons need. */
const CREATE = 'system:permission:create';
const CHANGE = 'system:permission:update';
const REMOVE = 'system:permission:delete';

/**
 * The catalogue of permissions — everything a user may be allowed, in one
 * tree — and what an administrator does to it.
 *
 * What cannot be is the backend's to refuse, in its own words: a permission
 * that guards the administration itself is never deleted nor switched off,
 * and one that has children, or that roles use, is not deleted from under
 * them.
 */
export function PermissionsPage() {
  const { message } = App.useApp();
  const queryClient = useQueryClient();
  const tree = usePermissionTree();

  const [failure, setFailure] = useState<{ error: unknown } | null>(null);
  const [formOpenFor, setFormOpenFor] = useState<{
    permission: PermissionNode | null;
    parent: PermissionNode | null;
  } | null>(null);

  const hearOf = (error: unknown): void => setFailure({ error });
  // The tree is asked for again after every change, here and wherever else it
  // is shown, so that all of them say what there is now.
  const refresh = (): void => void queryClient.invalidateQueries({ queryKey: PERMISSIONS_KEY });

  const remove = useMutation({
    mutationFn: (permission: PermissionNode) => deletePermission(permission.id),
    onSuccess: (_result, permission) => {
      message.success(`已删除 ${permission.name}。`);
      refresh();
    },
    onError: hearOf,
  });

  const actionsFor = (permission: PermissionNode): ReactNode => (
    <div className="table-actions">
      <Can code={CREATE}>
        <Button
          type="link"
          size="small"
          onClick={() => setFormOpenFor({ permission: null, parent: permission })}
        >
          添加下级
        </Button>
      </Can>
      <Can code={CHANGE}>
        <Button
          type="link"
          size="small"
          onClick={() => setFormOpenFor({ permission, parent: null })}
        >
          编辑
        </Button>
      </Can>
      <Can code={REMOVE}>
        <Popconfirm
          title={`删除 ${permission.name}？`}
          description="还有下级权限、或有角色在用时删不掉。"
          okText="确定"
          cancelText="取消"
          okButtonProps={{ danger: true }}
          onConfirm={() => remove.mutate(permission)}
        >
          <Button type="link" size="small" danger>
            删除
          </Button>
        </Popconfirm>
      </Can>
    </div>
  );

  const columns: NonNullable<TableProps<PermissionNode>['columns']> = [
    {
      title: '名称',
      dataIndex: 'name',
      render: (name: string, permission) => (
        // Switched off: there to be switched back on, and shown as the one it is.
        <span className={permission.enabled ? undefined : 'permission-switched-off'}>
          {permission.kind === 'menu' && permission.icon ? (
            <span className="permission-icon">{iconNamed(permission.icon)}</span>
          ) : null}
          {name}
        </span>
      ),
    },
    { title: '权限码', dataIndex: 'code', render: (code: string) => <code>{code}</code> },
    { title: '类型', dataIndex: 'kind', render: (kind: PermissionKind) => KIND_NAMES[kind] },
    { title: '路由', dataIndex: 'path', render: (path: string) => path || '—' },
    { title: '图标', dataIndex: 'icon', render: (icon: string) => icon || '—' },
    { title: '排序', dataIndex: 'sort_order', align: 'end' },
    {
      title: '状态',
      dataIndex: 'enabled',
      render: (enabled: boolean) => (enabled ? <Tag color="success">启用</Tag> : <Tag>停用</Tag>),
    },
    { title: '操作', key: 'actions', render: (_value, permission) => actionsFor(permission) },
  ];

  return (
    <main className="page page--wide">
      <div className="page-heading">
        <Typography.Title level={1}>权限管理</Typography.Title>
        <Can code={CREATE}>
          <Button
            type="primary"
            icon={<PlusOutlined aria-hidden="true" />}
            onClick={() => setFormOpenFor({ permission: null, parent: null })}
          >
            新建权限
          </Button>
        </Can>
      </div>
      <Typography.Paragraph type="secondary">
        权限决定一个人能做什么。页面在侧栏里有一项、要有路由；操作是页面里的一个动作；接口不出现在界面上。
        守卫着管理接口本身的权限不能停用，也不能删除。
      </Typography.Paragraph>
      {failure ? (
        <div className="page-notice">
          <ErrorAlert error={failure.error} onClose={() => setFailure(null)} />
        </div>
      ) : null}
      <LoadFailure of={tree} />
      {tree.data ? (
        // Given the tree once it is here, so that every level of it opens. A
        // later load does not make the rows blink: they stay to be read.
        <Table<PermissionNode>
          key="tree"
          rowKey="id"
          columns={columns}
          dataSource={tree.data}
          pagination={false}
          size="middle"
          expandable={{ defaultExpandAllRows: true }}
          locale={{ emptyText: '还没有权限' }}
        />
      ) : tree.isPending ? (
        // On its way: an empty table that says so, so that the page does not
        // jump. It is another table, not this one grown: which rows start
        // open is settled when a table is made, and this one has no rows yet.
        <Table<PermissionNode>
          key="waiting"
          rowKey="id"
          loading
          columns={columns}
          dataSource={[]}
          pagination={false}
          size="middle"
        />
      ) : null}

      {formOpenFor && tree.data ? (
        <PermissionFormDrawer
          permission={formOpenFor.permission}
          parent={formOpenFor.parent}
          tree={tree.data}
          onClose={() => setFormOpenFor(null)}
          onSaved={(sent, created) => {
            message.success(created ? `已创建权限 ${sent.code}。` : `已保存 ${sent.name}。`);
            setFormOpenFor(null);
            refresh();
          }}
        />
      ) : null}
    </main>
  );
}

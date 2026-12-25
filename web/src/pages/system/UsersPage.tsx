import type { TableProps } from 'antd';

import { PlusOutlined } from '@ant-design/icons';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { App, Button, Input, Popconfirm, Select, Tag, Typography } from 'antd';
import dayjs from 'dayjs';
import { type ReactNode, useMemo, useState } from 'react';
import { useLocation, useNavigate } from 'react-router';

import type { UserStatus, UserView } from '@/shared/api/types';

import { Can } from '@/auth/Can';
import { useAuthStore } from '@/auth/store';
import { ROLES_KEY, USERS_KEY } from '@/shared/api/keys';
import { fetchRoles } from '@/shared/api/roles';
import { deleteUser, fetchUsers, setUserStatus } from '@/shared/api/users';
import { USERNAME_MAX_LENGTH } from '@/shared/limits';
import { type AddressChanges, addressWith, pagingOf } from '@/shared/ui/listAddress';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { PagedTable } from '@/shared/ui/PagedTable';

import { ResetPasswordModal } from './users/ResetPasswordModal';
import { UserFormDrawer } from './users/UserFormDrawer';
import { UserRolesModal } from './users/UserRolesModal';

/** The codes this page's buttons need. Everything about one user but deleting it is one permission on the backend. */
const CREATE = 'system:user:create';
const CHANGE = 'system:user:update';
const REMOVE = 'system:user:delete';

interface UserFilters {
  username: string;
  status?: UserStatus;
}

/** What the "no filter" choice of the status menu is, which is not a status. */
const ANY_STATUS = 'all';

const STATUS_NAMES: Record<UserStatus, string> = {
  active: '启用',
  disabled: '停用',
  deleted: '已删除',
};

const STATUS_OPTIONS = [
  { value: ANY_STATUS, label: '全部（不含已删除）' },
  ...Object.entries(STATUS_NAMES).map(([value, label]) => ({ value, label })),
];

function statusNamed(value: string | null): UserStatus | undefined {
  return value === 'active' || value === 'disabled' || value === 'deleted' ? value : undefined;
}

/** The filters as the address has them. */
function filtersOf(search: string): UserFilters {
  const params = new URLSearchParams(search);
  return { username: params.get('username') ?? '', status: statusNamed(params.get('status')) };
}

/**
 * Everybody who has an account, and everything an administrator does to one.
 * The list is paged and filtered by the backend, from what the address says.
 *
 * Whether something may be done to a particular user — the built-in
 * administrator, the last super administrator, whoever is signed in — is the
 * backend's to decide. It says so in its answer, and that is what is shown.
 */
export function UsersPage() {
  const { message } = App.useApp();
  const queryClient = useQueryClient();
  const { pathname, search } = useLocation();
  const navigate = useNavigate();
  const myId = useAuthStore((state) => state.user?.id);

  const paging = pagingOf(search);
  const filters = filtersOf(search);
  const users = useQuery({
    queryKey: [...USERS_KEY, paging.page, paging.pageSize, filters],
    queryFn: () =>
      fetchUsers({
        page: paging.page,
        pageSize: paging.pageSize,
        username: filters.username || undefined,
        status: filters.status,
      }),
  });
  const roles = useQuery({ queryKey: ROLES_KEY, queryFn: () => fetchRoles() });
  const roleList = roles.data ?? [];
  // Users are answered with the codes of their roles; people read names.
  const roleNameByCode = useMemo(
    () => new Map((roles.data ?? []).map((role) => [role.code, role.name])),
    [roles.data],
  );

  // What the filters say while they are being changed. The address follows
  // once "查询" is pressed, and the address is what the list is asked with.
  const [draft, setDraft] = useState<UserFilters>(filters);
  const [draftedFor, setDraftedFor] = useState(search);
  if (draftedFor !== search) {
    setDraftedFor(search);
    setDraft(filtersOf(search));
  }

  const [failure, setFailure] = useState<{ error: unknown } | null>(null);
  const [formOpenFor, setFormOpenFor] = useState<{ user: UserView | null } | null>(null);
  const [rolesOpenFor, setRolesOpenFor] = useState<UserView | null>(null);
  const [resetOpenFor, setResetOpenFor] = useState<UserView | null>(null);

  const goTo = (changes: AddressChanges): void => {
    void navigate(`${pathname}${addressWith(search, changes)}`);
  };

  const hearOf = (error: unknown): void => setFailure({ error });
  // The list is asked for again after every change, so it shows what is true now.
  const refresh = (): void => void queryClient.invalidateQueries({ queryKey: USERS_KEY });
  // What is said once something was done to a user: said of that user, and not
  // of whatever the backend happened to answer with.
  const done = (said: (user: UserView) => string) => ({
    onSuccess: (_result: unknown, user: UserView) => {
      message.success(said(user));
      refresh();
    },
    onError: hearOf,
  });

  const switchOff = useMutation({
    mutationFn: (user: UserView) => setUserStatus(user.id, 'disabled'),
    ...done((user) => `已停用 ${user.username}。`),
  });
  const switchOn = useMutation({
    mutationFn: (user: UserView) => setUserStatus(user.id, 'active'),
    ...done((user) => `已启用 ${user.username}。`),
  });
  const remove = useMutation({
    mutationFn: (user: UserView) => deleteUser(user.id),
    ...done((user) => `已删除 ${user.username}。`),
  });

  // What a dialog says and does once the backend has taken what it sent. Only
  // the form of making an account has to say whether it made one; the rest
  // changed a user who was already there.
  const saved =
    (say: (user: UserView, created: boolean) => string) =>
    (user: UserView, created = false): void => {
      message.success(say(user, created));
      setFormOpenFor(null);
      setRolesOpenFor(null);
      refresh();
    };

  const actionsFor = (user: UserView): ReactNode => {
    // Somebody who has been deleted is a row for the logs, not somebody to do something to.
    if (user.status === 'deleted') return null;
    return (
      <div className="table-actions">
        <Can code={CHANGE}>
          <Button type="link" size="small" onClick={() => setFormOpenFor({ user })}>
            编辑
          </Button>
          <Button type="link" size="small" onClick={() => setRolesOpenFor(user)}>
            分配角色
          </Button>
          <Button type="link" size="small" onClick={() => setResetOpenFor(user)}>
            重置密码
          </Button>
          {user.status === 'active' ? (
            <Popconfirm
              title={`停用 ${user.username}？`}
              description="对方会立刻下线，之后登不进来。"
              okText="确定"
              cancelText="取消"
              okButtonProps={{ danger: true }}
              onConfirm={() => switchOff.mutate(user)}
            >
              <Button type="link" size="small">
                停用
              </Button>
            </Popconfirm>
          ) : (
            <Button type="link" size="small" onClick={() => switchOn.mutate(user)}>
              启用
            </Button>
          )}
        </Can>
        <Can code={REMOVE}>
          <Popconfirm
            title={`删除 ${user.username}？`}
            description="删除后不能恢复，这个用户名之后可以给别人用。"
            okText="确定"
            cancelText="取消"
            okButtonProps={{ danger: true }}
            onConfirm={() => remove.mutate(user)}
          >
            <Button type="link" size="small" danger>
              删除
            </Button>
          </Popconfirm>
        </Can>
      </div>
    );
  };

  const columns: NonNullable<TableProps<UserView>['columns']> = [
    {
      title: '用户名',
      dataIndex: 'username',
      render: (username: string, user) => (
        <span className="cell-with-tags">
          {username}
          {user.id === myId ? <Tag>我</Tag> : null}
          {user.is_builtin_admin ? <Tag>内置管理员</Tag> : null}
        </span>
      ),
    },
    { title: '显示名', dataIndex: 'display_name' },
    { title: '邮箱', dataIndex: 'email', render: (email: string | null) => email || '—' },
    {
      title: '角色',
      dataIndex: 'roles',
      render: (codes: string[]) =>
        codes.length === 0 ? (
          '—'
        ) : (
          <span className="cell-with-tags">
            {codes.map((code) => (
              <Tag key={code}>{roleNameByCode.get(code) ?? code}</Tag>
            ))}
          </span>
        ),
    },
    {
      title: '状态',
      dataIndex: 'status',
      render: (status: UserStatus) => (
        <Tag color={status === 'active' ? 'success' : 'default'}>{STATUS_NAMES[status]}</Tag>
      ),
    },
    {
      title: '创建时间',
      dataIndex: 'created_at',
      render: (createdAt: string) => dayjs(createdAt).format('YYYY-MM-DD HH:mm'),
    },
    { title: '操作', key: 'actions', render: (_value, user) => actionsFor(user) },
  ];

  return (
    <main className="page page--wide">
      <div className="page-heading">
        <Typography.Title level={1}>用户管理</Typography.Title>
        <Can code={CREATE}>
          <Button
            type="primary"
            icon={<PlusOutlined aria-hidden="true" />}
            onClick={() => setFormOpenFor({ user: null })}
          >
            新建用户
          </Button>
        </Can>
      </div>
      {failure ? (
        <div className="page-notice">
          <ErrorAlert error={failure.error} onClose={() => setFailure(null)} />
        </div>
      ) : null}
      <form
        className="table-filters"
        onSubmit={(event) => {
          event.preventDefault();
          goTo({ username: draft.username.trim() || null, status: draft.status ?? null });
        }}
      >
        <label htmlFor="users-filter-username">用户名</label>
        <Input
          id="users-filter-username"
          className="filter-control filter-control--text"
          value={draft.username}
          onChange={(event) => setDraft({ ...draft, username: event.target.value })}
          placeholder="用户名的一部分"
          allowClear
          maxLength={USERNAME_MAX_LENGTH}
        />
        <label htmlFor="users-filter-status">状态</label>
        {/* Four choices: every option is in the page, where it can be found. */}
        <Select
          id="users-filter-status"
          className="filter-control filter-control--choice"
          virtual={false}
          value={draft.status ?? ANY_STATUS}
          onChange={(value: string) => setDraft({ ...draft, status: statusNamed(value) })}
          options={STATUS_OPTIONS}
        />
        <Button type="primary" htmlType="submit">
          查询
        </Button>
        <Button
          onClick={() => {
            setDraft({ username: '' });
            goTo({ username: null, status: null });
          }}
        >
          重置
        </Button>
      </form>
      <PagedTable result={users} columns={columns} rowKey="id" empty="没有这样的用户" />

      {formOpenFor ? (
        <UserFormDrawer
          user={formOpenFor.user}
          roles={roleList}
          onClose={() => setFormOpenFor(null)}
          onSaved={saved((user, created) =>
            created
              ? `已创建用户 ${user.username}。第一次登录时必须改掉初始密码。`
              : `已保存 ${user.username} 的资料。`,
          )}
        />
      ) : null}
      {rolesOpenFor ? (
        <UserRolesModal
          user={rolesOpenFor}
          roles={roleList}
          onClose={() => setRolesOpenFor(null)}
          onSaved={saved((user) => `已更新 ${user.username} 的角色。`)}
        />
      ) : null}
      {resetOpenFor ? (
        <ResetPasswordModal
          user={resetOpenFor}
          onClose={() => setResetOpenFor(null)}
          onSaved={() => {
            message.success(`已重置 ${resetOpenFor.username} 的密码。`);
            refresh();
          }}
        />
      ) : null}
    </main>
  );
}

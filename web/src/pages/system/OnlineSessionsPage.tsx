import type { TableProps } from 'antd';

import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { App, Button, Input, Popconfirm, Tag, Typography } from 'antd';
import dayjs from 'dayjs';
import { type ReactNode, useState } from 'react';
import { useLocation, useNavigate } from 'react-router';

import type { SessionView } from '@/shared/api/types';

import { Can } from '@/auth/Can';
import { SESSIONS_KEY } from '@/shared/api/keys';
import { endSession, fetchSessions } from '@/shared/api/sessions';
import { USERNAME_MAX_LENGTH } from '@/shared/limits';
import { type AddressChanges, addressWith, pagingOf } from '@/shared/ui/listAddress';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';
import { PagedTable } from '@/shared/ui/PagedTable';

import { describeAgent } from './describeAgent';

/** Ending a session is not seeing the sessions: it is the one thing more. */
const LOGOUT = 'system:online:logout';

/** The name of the only filter, as the backend takes it. */
const USERNAME_PARAM = 'username';

/** How a moment is read in the list: to the second, in the reader's own time. */
const TIME_FORMAT = 'YYYY-MM-DD HH:mm:ss';

/** The username the address asks for. */
function usernameOf(search: string): string {
  return new URLSearchParams(search).get(USERNAME_PARAM) ?? '';
}

/**
 * Every session that is live — whose it is, since when, last seen when, from
 * where and on what — and the one thing to do to one: end it.
 *
 * Who may end whose session is the backend's to say: only a super
 * administrator ends a super administrator's. The session the user is signed
 * in with is marked, and ending it is said to be what it is.
 */
export function OnlineSessionsPage() {
  const { message } = App.useApp();
  const queryClient = useQueryClient();
  const { pathname, search } = useLocation();
  const navigate = useNavigate();

  const paging = pagingOf(search);
  const askedFor = usernameOf(search);
  const sessions = useQuery({
    queryKey: [...SESSIONS_KEY, paging.page, paging.pageSize, askedFor],
    queryFn: () =>
      fetchSessions({
        page: paging.page,
        pageSize: paging.pageSize,
        username: askedFor || undefined,
      }),
  });

  // What the filter says while it is being changed. The address follows once
  // "查询" is pressed, and the address is what the list is asked with.
  const [draft, setDraft] = useState(askedFor);
  const [draftedFor, setDraftedFor] = useState(search);
  if (draftedFor !== search) {
    setDraftedFor(search);
    setDraft(usernameOf(search));
  }

  const [failure, setFailure] = useState<{ error: unknown } | null>(null);

  const goTo = (changes: AddressChanges): void => {
    void navigate(`${pathname}${addressWith(search, changes)}`);
  };

  const putOffline = useMutation({
    mutationFn: (session: SessionView) => endSession(session.id),
    onSuccess: (_ended, session) => {
      message.success(`已让 ${session.username} 下线。`);
      // Asked for again, to show who is online now.
      void queryClient.invalidateQueries({ queryKey: SESSIONS_KEY });
    },
    onError: (error: unknown) => setFailure({ error }),
  });

  const actionsFor = (session: SessionView): ReactNode => (
    <Can code={LOGOUT}>
      <Popconfirm
        title={`让 ${session.username} 下线？`}
        description={
          session.current
            ? '这是你自己现在用的会话，下线后要重新登录。'
            : '那个浏览器里的登录立刻失效，下一次操作就回到登录页。'
        }
        okText="确定"
        cancelText="取消"
        okButtonProps={{ danger: true }}
        onConfirm={() => putOffline.mutate(session)}
      >
        <Button type="link" size="small">
          下线
        </Button>
      </Popconfirm>
    </Can>
  );

  const columns: NonNullable<TableProps<SessionView>['columns']> = [
    {
      title: '用户名',
      dataIndex: 'username',
      render: (username: string, session) => (
        <span className="cell-with-tags">
          {username}
          {session.current ? <Tag className="current-session">当前会话</Tag> : null}
        </span>
      ),
    },
    {
      title: '登录时间',
      dataIndex: 'created_at',
      render: (createdAt: string) => dayjs(createdAt).format(TIME_FORMAT),
    },
    {
      title: '最近活动',
      dataIndex: 'last_seen_at',
      render: (lastSeenAt: string) => dayjs(lastSeenAt).format(TIME_FORMAT),
    },
    { title: '地址', dataIndex: 'ip', render: (ip: string | null) => ip || '—' },
    {
      title: '浏览器',
      dataIndex: 'user_agent',
      // The few words in the column; the whole line for whoever hovers over it.
      render: (userAgent: string) => <span title={userAgent}>{describeAgent(userAgent)}</span>,
    },
    { title: '操作', key: 'actions', render: (_value, session) => actionsFor(session) },
  ];

  return (
    <main className="page page--wide">
      <div className="page-heading">
        <Typography.Title level={1}>在线用户</Typography.Title>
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
          goTo({ [USERNAME_PARAM]: draft.trim() || null });
        }}
      >
        <label htmlFor="sessions-filter-username">用户名</label>
        <Input
          id="sessions-filter-username"
          className="filter-control filter-control--text"
          value={draft}
          onChange={(event) => setDraft(event.target.value)}
          placeholder="登录名的一部分"
          allowClear
          maxLength={USERNAME_MAX_LENGTH}
        />
        <Button type="primary" htmlType="submit">
          查询
        </Button>
        <Button
          onClick={() => {
            setDraft('');
            goTo({ [USERNAME_PARAM]: null });
          }}
        >
          重置
        </Button>
      </form>
      {/* With a username asked for, the emptiness is the filter's and not the hour's. */}
      <PagedTable
        result={sessions}
        columns={columns}
        rowKey="id"
        empty={askedFor ? '没有这样的在线用户' : '现在没有在线的用户'}
      />
    </main>
  );
}

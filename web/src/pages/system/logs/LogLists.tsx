import type { LoginLogView, OperationLogView } from '@/shared/api/types';
import type { TableProps } from 'antd';

import { useQuery } from '@tanstack/react-query';
import { Button, Tag } from 'antd';
import dayjs from 'dayjs';
import { useState } from 'react';

import { LOGIN_LOGS_KEY, OPERATION_LOGS_KEY } from '@/shared/api/keys';
import { fetchLoginLogs, fetchOperationLogs } from '@/shared/api/logs';
import { pagingOf } from '@/shared/ui/listAddress';
import { PagedTable } from '@/shared/ui/PagedTable';

import { describeAgent } from '../describeAgent';
import { actionNamed, moduleNamed, reasonNamed } from '../logNames';
import { filtersOf, queryOf } from './logAddress';
import { LogFilters } from './LogFilters';
import { OperationDetailsModal } from './OperationDetailsModal';
import { useLogAddress } from './useLogAddress';

/** How a moment is read in the lists: to the second, in the reader's own time. */
const TIME_FORMAT = 'YYYY-MM-DD HH:mm:ss';

/** Whether it worked, as the tag says it. */
const outcomeOf = (success: boolean) =>
  success ? <Tag color="success">成功</Tag> : <Tag color="error">失败</Tag>;

/** From where; nowhere the backend could tell is said so. */
const fromWhere = (ip: string | null) => ip || '—';

/** The few words about the browser; the whole line for whoever hovers over it. */
const onWhat = (userAgent: string) => <span title={userAgent}>{describeAgent(userAgent)}</span>;

const when = (at: string) => dayjs(at).format(TIME_FORMAT);

const LOGIN_COLUMNS: NonNullable<TableProps<LoginLogView>['columns']> = [
  { title: '用户名', dataIndex: 'username' },
  { title: '结果', dataIndex: 'success', render: outcomeOf },
  { title: '原因', dataIndex: 'reason', render: reasonNamed },
  { title: '地址', dataIndex: 'ip', render: fromWhere },
  { title: '浏览器', dataIndex: 'user_agent', render: onWhat },
  { title: '时间', dataIndex: 'created_at', render: when },
];

/**
 * The login attempts: whose, whether each worked and why not, from where and
 * on what, when. Paged and filtered by the backend, from what the address says.
 */
export function LoginLogList() {
  const address = useLogAddress();
  // The address is the state of the list: it is what the list is asked with,
  // and what its answer is kept under.
  const logs = useQuery({
    queryKey: [...LOGIN_LOGS_KEY, address.search],
    queryFn: () =>
      fetchLoginLogs(queryOf('login', pagingOf(address.search), filtersOf(address.search))),
  });

  return (
    <>
      <LogFilters
        idPrefix="logs-login"
        filters={address.draft}
        onChange={address.choose}
        onSearch={address.searchWith}
        problem={address.problem}
        withModule={false}
      />
      <PagedTable result={logs} columns={LOGIN_COLUMNS} rowKey="id" empty="没有这样的登录记录" />
    </>
  );
}

/**
 * The writes: who did what to which, whether it worked and how long it took,
 * with the whole of one a click away.
 */
export function OperationLogList() {
  const address = useLogAddress();
  const [detailsOf, setDetailsOf] = useState<OperationLogView | null>(null);
  const logs = useQuery({
    queryKey: [...OPERATION_LOGS_KEY, address.search],
    queryFn: () =>
      fetchOperationLogs(queryOf('operation', pagingOf(address.search), filtersOf(address.search))),
  });

  const columns: NonNullable<TableProps<OperationLogView>['columns']> = [
    { title: '操作人', dataIndex: 'username' },
    { title: '模块', dataIndex: 'module', render: moduleNamed },
    { title: '动作', dataIndex: 'action', render: actionNamed },
    { title: '对象', dataIndex: 'target', render: (target: string) => target || '—' },
    { title: '结果', dataIndex: 'success', render: outcomeOf },
    { title: '耗时', dataIndex: 'duration_ms', render: (ms: number) => `${ms} ms` },
    { title: '地址', dataIndex: 'ip', render: fromWhere },
    { title: '时间', dataIndex: 'created_at', render: when },
    {
      title: '操作',
      key: 'details',
      render: (_value, log) => (
        <Button type="link" size="small" onClick={() => setDetailsOf(log)}>
          详情
        </Button>
      ),
    },
  ];

  return (
    <>
      <LogFilters
        idPrefix="logs-operation"
        filters={address.draft}
        onChange={address.choose}
        onSearch={address.searchWith}
        problem={address.problem}
        withModule
      />
      <PagedTable result={logs} columns={columns} rowKey="id" empty="没有这样的操作记录" />
      {detailsOf ? (
        <OperationDetailsModal log={detailsOf} onClose={() => setDetailsOf(null)} />
      ) : null}
    </>
  );
}

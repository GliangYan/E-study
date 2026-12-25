import { Tabs, Typography } from 'antd';
import { useLocation, useNavigate } from 'react-router';

import { addressWith } from '@/shared/ui/listAddress';

import { LoginLogList, OperationLogList } from './logs/LogLists';
import { OPERATION_TAB, TAB_PARAM, tabOf } from './logs/logAddress';

/**
 * The two logs — the login attempts and the writes — on two tabs. Which one
 * is shown is in the address, so that a tab can be reloaded and sent to
 * somebody like any page; the filters go along from one to the other.
 *
 * A list is asked for when it is first looked at, not before.
 */
export function LogsPage() {
  const { pathname, search } = useLocation();
  const navigate = useNavigate();

  return (
    <main className="page page--wide">
      <div className="page-heading">
        <Typography.Title level={1}>日志查询</Typography.Title>
      </div>
      <Tabs
        activeKey={tabOf(search)}
        onChange={(key) =>
          void navigate(
            `${pathname}${addressWith(search, { [TAB_PARAM]: key === OPERATION_TAB ? OPERATION_TAB : null })}`,
          )
        }
        items={[
          { key: 'login', label: '登录日志', children: <LoginLogList /> },
          { key: 'operation', label: '操作日志', children: <OperationLogList /> },
        ]}
      />
    </main>
  );
}

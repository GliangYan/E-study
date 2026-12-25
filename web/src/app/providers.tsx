import { useMemo, type ReactNode } from 'react';

import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { App as AntdApp, ConfigProvider } from 'antd';
import zhCN from 'antd/locale/zh_CN';
import dayjs from 'dayjs';
import 'dayjs/locale/zh-cn';

import { themeConfig } from './theme';
import { QUERY_DEFAULTS } from './queryDefaults';

// Ant Design reads dates through dayjs, so both have to agree on the locale.
dayjs.locale('zh-cn');

interface AppProvidersProps {
  children: ReactNode;
  /** Tests pass their own client so that they can switch retries off. */
  queryClient?: QueryClient;
}

/** Everything the page tree needs from the outside: server-state cache, theme, locale. */
export function AppProviders({ children, queryClient }: AppProvidersProps) {
  const client = useMemo(
    () => queryClient ?? new QueryClient({ defaultOptions: QUERY_DEFAULTS }),
    [queryClient],
  );

  return (
    <QueryClientProvider client={client}>
      {/* Without this, a label of exactly two Chinese characters renders with a space in
          between ("重 试"), so what assistive technology reads is not what the code says. */}
      <ConfigProvider locale={zhCN} theme={themeConfig} button={{ autoInsertSpace: false }}>
        <AntdApp className="app-surface">{children}</AntdApp>
      </ConfigProvider>
    </QueryClientProvider>
  );
}

import { isRouteErrorResponse, useRouteError } from 'react-router';
import { Button, Typography } from 'antd';

import { GENERIC_ERROR_MESSAGE, getErrorMessage } from '@/shared/api/envelope';

/**
 * Shown by the router when a page throws while rendering or loading. It replaces the
 * whole frame, so it must not depend on anything a broken page might have broken.
 */
export function RouteErrorPage() {
  const error = useRouteError();
  // A route's own error response (a thrown `Response`) carries no error object;
  // anything else keeps its text so that it can be reported.
  const detail = isRouteErrorResponse(error)
    ? error.statusText || GENERIC_ERROR_MESSAGE
    : getErrorMessage(error);

  return (
    <main className="page page--centered">
      <Typography.Title level={1}>页面出错了</Typography.Title>
      <Typography.Paragraph>
        这个页面没能显示出来。可以重新加载；如果问题还在，请把下面的信息告诉我们。
      </Typography.Paragraph>
      <Typography.Paragraph code>{detail}</Typography.Paragraph>
      <Button type="primary" onClick={() => window.location.reload()}>
        重新加载
      </Button>
    </main>
  );
}

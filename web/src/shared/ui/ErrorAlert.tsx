import type { ReactNode } from 'react';

import { Alert } from 'antd';

import { formatRequestId, getErrorMessage, isApiError } from '@/shared/api/envelope';

/**
 * A failure put into words for the person who ran into it: what went wrong,
 * in the backend's own safe message, and — when there is one — the request to
 * quote if it keeps happening.
 *
 * With `onClose` it can be dismissed; without it, it stays until what caused
 * it is dealt with.
 */
export function ErrorAlert({
  error,
  children,
  onClose,
}: {
  error: unknown;
  /** What the person can do about it, or what it means. */
  children?: ReactNode;
  onClose?: () => void;
}) {
  const requestId = isApiError(error) ? error.requestId : '';
  const quoted = formatRequestId(requestId);

  return (
    <Alert
      type="error"
      showIcon
      closable={onClose !== undefined}
      onClose={onClose}
      title={getErrorMessage(error)}
      description={
        quoted || children ? (
          <>
            {quoted ? <span>{quoted}</span> : null}
            {children}
          </>
        ) : undefined
      }
    />
  );
}

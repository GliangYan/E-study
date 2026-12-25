import { Button } from 'antd';

import { ErrorAlert } from './ErrorAlert';

/** What a query is as far as saying it failed goes. */
interface Failed {
  isError: boolean;
  error: unknown;
  isFetching: boolean;
  refetch: () => Promise<unknown>;
}

/**
 * That a list could not be loaded, in the backend's own words with the request
 * to quote, and a way to try again. Nothing when it could.
 */
export function LoadFailure({ of }: { of: Failed }) {
  if (!of.isError) return null;

  return (
    <ErrorAlert error={of.error}>
      <Button onClick={() => void of.refetch()} loading={of.isFetching}>
        重试
      </Button>
    </ErrorAlert>
  );
}

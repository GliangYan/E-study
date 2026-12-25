import { AxiosError } from 'axios';
import { describe, expect, it } from 'vitest';

import { API_CODES, isApiError } from './envelope';
import { fetchBackendHealth, type BackendHealth } from './health';
import { createHttp } from './http';
import { type Answer, adapterFailingWith, adapterPlaying } from '@/test/axios';

/** A client whose transport answers every request with the given status and body. */
function clientAnswering(status: number, data: unknown): ReturnType<typeof createHttp> {
  const answer: Answer = (config) => ({ config, status, statusText: '', headers: {}, data });
  return createHttp({ adapter: adapterPlaying([answer]) });
}

const HEALTHY: BackendHealth = { status: 'ok', checks: { mysql: 'ok', redis: 'ok' } };

describe('fetchBackendHealth', () => {
  it('asks the readiness probe, which sits outside the API prefix', async () => {
    let requested: { url?: string; baseURL?: string } = {};
    const http = createHttp({
      adapter: adapterPlaying([
        (config) => {
          requested = { url: config.url, baseURL: config.baseURL };
          return { config, status: 200, statusText: 'OK', headers: {}, data: HEALTHY };
        },
      ]),
    });

    await expect(fetchBackendHealth(http)).resolves.toEqual(HEALTHY);
    expect(requested).toEqual({ url: '/readyz', baseURL: '/' });
  });

  it('treats a degraded backend as an answer, not as a failed call', async () => {
    const degraded: BackendHealth = { status: 'degraded', checks: { mysql: 'ok', redis: 'fail' } };

    // Without `validateStatus` axios would reject a 503 before the body could be read.
    await expect(fetchBackendHealth(clientAnswering(503, degraded))).resolves.toEqual(degraded);
  });

  it('rejects when the answer is not a readiness report', async () => {
    const call = fetchBackendHealth(clientAnswering(502, '<html>gateway error</html>'));

    await expect(call).rejects.toMatchObject({ code: API_CODES.UPSTREAM_UNAVAILABLE, status: 502 });
  });

  it('rejects when the backend cannot be reached', async () => {
    const http = createHttp({
      adapter: adapterFailingWith(
        (config) => new AxiosError('Network Error', AxiosError.ERR_NETWORK, config),
      ),
    });

    const error = await fetchBackendHealth(http).catch((reason: unknown) => reason);
    expect(isApiError(error)).toBe(true);
    expect(error).toMatchObject({ code: API_CODES.NETWORK_ERROR, status: 0 });
  });
});

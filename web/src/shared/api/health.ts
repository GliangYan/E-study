import { errorFromResponse } from './envelope';
import { http, type HttpClient } from './http';

/** Whether the backend can serve traffic right now. Mirrors `GET /readyz`. */
export interface BackendHealth {
  status: 'ok' | 'degraded';
  /** Dependency name to its state. Names only: the backend keeps the reasons in its log. */
  checks: Record<string, 'ok' | 'fail'>;
}

/**
 * Asks the backend whether it is usable. A 503 is the answer and not a failure of
 * the call, so every status is accepted; only a backend that cannot be reached at
 * all, or that answers with something unexpected, rejects.
 */
export async function fetchBackendHealth(client: HttpClient = http): Promise<BackendHealth> {
  // `baseURL: '/'` because the readiness probe sits outside the API prefix,
  // and `skipAuth` because it is public: the token is not the probe's business.
  const response = await client.raw.get<unknown>('/readyz', {
    baseURL: '/',
    skipAuth: true,
    validateStatus: () => true,
  });

  if (isBackendHealth(response.data)) return response.data;
  throw errorFromResponse(response);
}

function isBackendHealth(value: unknown): value is BackendHealth {
  if (typeof value !== 'object' || value === null) return false;
  const candidate = value as Partial<Record<keyof BackendHealth, unknown>>;
  if (candidate.status !== 'ok' && candidate.status !== 'degraded') return false;
  if (typeof candidate.checks !== 'object' || candidate.checks === null) return false;
  return Object.values(candidate.checks).every((state) => state === 'ok' || state === 'fail');
}

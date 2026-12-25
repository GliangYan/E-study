import type { LoginLogView, OperationLogView, PageResponse } from './types';

import { http } from './http';

// The two logs, as they are read. Shapes come from `types.ts`, which names
// what the interface document says; nothing is described here.

/** Whether a list is asked for what worked, or for what did not (`audit/domain.rs` on that side). */
export type Outcome = 'success' | 'failure';

/** What both lists are narrowed by. */
export interface LogQuery {
  /** From 1. */
  page: number;
  pageSize: number;
  /** A username. Left out: anybody's. */
  username?: string;
  /** Left out: either. */
  result?: Outcome;
  /** From this moment on, RFC 3339; the moment itself counts. */
  from?: string;
  /** Up to this moment, RFC 3339; the moment itself counts. */
  to?: string;
}

/** The writes are narrowed by a module too, as the backend names it (`user`, `role`). */
export interface OperationLogQuery extends LogQuery {
  module?: string;
}

/**
 * The query string as the backend reads it. The names are the backend's own;
 * what was left out is left out of it too, where the backend reads it as "no
 * filter".
 */
function paramsOf(query: LogQuery) {
  return {
    page: query.page,
    page_size: query.pageSize,
    username: query.username || undefined,
    result: query.result,
    from: query.from || undefined,
    to: query.to || undefined,
  };
}

/** One page of login attempts, latest first: those that worked and those that did not. */
export function fetchLoginLogs(query: LogQuery): Promise<PageResponse<LoginLogView>> {
  return http.get<PageResponse<LoginLogView>>('/system/logs/login', { params: paramsOf(query) });
}

/** One page of writes, latest first: every change an administrator made, and every attempt at one. */
export function fetchOperationLogs(
  query: OperationLogQuery,
): Promise<PageResponse<OperationLogView>> {
  return http.get<PageResponse<OperationLogView>>('/system/logs/operation', {
    params: { ...paramsOf(query), module: query.module || undefined },
  });
}

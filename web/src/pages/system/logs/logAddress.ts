import type { LogQuery, OperationLogQuery, Outcome } from '@/shared/api/logs';
import type { Dayjs } from 'dayjs';

import { type AddressChanges, type Paging } from '@/shared/ui/listAddress';

import { momentInAddress, textInAddress } from './logTime';

/**
 * What the page of logs keeps in its address: which of the two lists is
 * shown, and what it is narrowed by. As everywhere else, in the address and
 * not in the memory of the page: it can be reloaded, bookmarked and sent to
 * somebody, and the browser's back and forward go from list to list.
 */

/** The name of the parameter that says which list is shown. */
export const TAB_PARAM = 'tab';
/** The value for the writes; the login attempts are what the page is without it. */
export const OPERATION_TAB = 'operation';

export type LogTab = 'login' | 'operation';

/** What the two lists are narrowed by, as a person chooses it. */
export interface LogFilters {
  username: string;
  result?: Outcome;
  /** The moment the list starts at. */
  from?: Dayjs;
  /** The moment the list ends at. */
  to?: Dayjs;
  /** Only the writes: the module, as the backend names it. */
  module: string;
}

/** Nothing chosen: the list is narrowed by nothing. */
export const NO_FILTERS: LogFilters = { username: '', module: '' };

/** What the menu of results says for "either", which is not a result. */
export const ANY_RESULT = 'all';

export const RESULT_OPTIONS: { value: string; label: string }[] = [
  { value: ANY_RESULT, label: '全部' },
  { value: 'success', label: '成功' },
  { value: 'failure', label: '失败' },
];

/** The most a module is named by (`audit/domain.rs` on that side keeps it short). */
export const MODULE_MAX_LENGTH = 32;

/** The result asked for, when the text names one. */
export function resultNamed(value: string | null): Outcome | undefined {
  return value === 'success' || value === 'failure' ? value : undefined;
}

/** Which list the address asks for. */
export function tabOf(search: string): LogTab {
  return new URLSearchParams(search).get(TAB_PARAM) === OPERATION_TAB ? 'operation' : 'login';
}

/** The filters as the address has them. What it says that makes no sense is as good as left out. */
export function filtersOf(search: string): LogFilters {
  const params = new URLSearchParams(search);
  return {
    username: params.get('username') ?? '',
    result: resultNamed(params.get('result')),
    from: momentInAddress(params.get('from')) ?? undefined,
    to: momentInAddress(params.get('to')) ?? undefined,
    module: params.get('module') ?? '',
  };
}

/** What the address is to say for these filters: a filter left blank goes. */
export function changesOf(filters: LogFilters): AddressChanges {
  return {
    username: filters.username.trim() || null,
    result: filters.result ?? null,
    from: filters.from ? textInAddress(filters.from) : null,
    to: filters.to ? textInAddress(filters.to) : null,
    module: filters.module.trim() || null,
  };
}

/**
 * What is asked of the backend for one page of one list, narrowed as the
 * address says. The login attempts are never asked for a module: there is none.
 */
export function queryOf(tab: 'login', paging: Paging, filters: LogFilters): LogQuery;
export function queryOf(tab: 'operation', paging: Paging, filters: LogFilters): OperationLogQuery;
export function queryOf(
  tab: LogTab,
  paging: Paging,
  filters: LogFilters,
): LogQuery | OperationLogQuery {
  const query: LogQuery = {
    page: paging.page,
    pageSize: paging.pageSize,
    username: filters.username.trim() || undefined,
    result: filters.result,
    from: filters.from ? textInAddress(filters.from) : undefined,
    to: filters.to ? textInAddress(filters.to) : undefined,
  };
  return tab === 'operation' ? { ...query, module: filters.module.trim() || undefined } : query;
}

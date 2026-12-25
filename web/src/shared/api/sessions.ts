import type { Ended, PageResponse, SessionView } from './types';

import { http } from './http';

// Who is signed in right now. Shapes come from `types.ts`, which names what
// the interface document says; nothing is described here.

/** One page of live sessions as it is asked for. */
export interface SessionQuery {
  /** From 1. */
  page: number;
  pageSize: number;
  /** A username, in any case. Left out: everybody the asker may see. */
  username?: string;
}

/**
 * The sessions that are live, newest first. Whoever has a data scope of
 * `SELF` is answered only with their own.
 */
export function fetchSessions(query: SessionQuery): Promise<PageResponse<SessionView>> {
  return http.get<PageResponse<SessionView>>('/system/online/sessions', {
    // The names are the backend's own; what was left out is left out of the
    // query too, where the backend reads it as "no filter".
    params: {
      page: query.page,
      page_size: query.pageSize,
      username: query.username || undefined,
    },
  });
}

/**
 * Ends a session. The access token that browser holds stops working at once,
 * and its refresh cookie renews nothing; its next request takes it to the
 * sign-in page. The session that is ended may be the asker's own.
 */
export function endSession(id: string): Promise<Ended> {
  return http.delete<Ended>(`/system/online/sessions/${encodeURIComponent(id)}`);
}

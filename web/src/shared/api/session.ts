import { ApiError } from './envelope';
import { http } from './http';
import type { TokenPair } from './types';

/**
 * The signed-in session as the wire sees it: the access token, and how to get
 * a new one.
 *
 * The access token lives in a variable of this module and nowhere else — not
 * in local storage, not in a cookie, not in a React store, where a developer
 * tool would show it. A page that is reloaded starts without one, and asks for
 * another with [`session.refresh`].
 *
 * The refresh token never comes here. It is in an httpOnly cookie that the
 * browser attaches to the renewal request by itself; what comes back is a new
 * access token.
 *
 * Importing this module installs the session on the request layer: requests
 * carry the token, and a request that is refused for lacking a valid one is
 * renewed and sent once more (see `http.ts`).
 */

/**
 * The lock the tabs of one browser take turns on while renewing.
 *
 * The refresh cookie belongs to the whole browser, and the backend's rotation
 * is strict: a refresh token used twice ends the session. So two tabs must
 * never have a renewal in flight at the same time — the second would carry the
 * token the first has just used. The Web Locks API makes them take turns.
 */
const RENEWAL_LOCK = 'estudy:refresh';

let token: string | null = null;
/** The renewal in flight, shared by everybody waiting for one. */
let renewal: Promise<TokenPair> | null = null;
/** Told when the session ends without anybody asking for that. */
const listeners = new Set<() => void>();

http.useCredentials({
  token: () => token,
  renew: async () => {
    await refresh();
  },
});

/** Keeps the access token of a login or a renewal. */
function adopt(pair: TokenPair): TokenPair {
  token = pair.access_token;
  return pair;
}

/** Forgets the access token. */
function drop(): void {
  token = null;
}

/** Ends the session: forgets the token, and tells those who need to know. */
function end(): void {
  drop();
  for (const listener of listeners) listener();
}

/** Asks the backend for a new access token, in this tab's turn. */
async function ask(): Promise<TokenPair> {
  const send = () => http.post<TokenPair>('/auth/refresh', {}, { skipAuth: true });
  // Browsers that have no Web Locks get no turn-taking between tabs; within
  // this tab there is still only ever one renewal in flight.
  const locks = navigator.locks;
  return locks ? locks.request(RENEWAL_LOCK, send) : send();
}

/**
 * Renews the session. Every caller that arrives while one is in flight waits
 * for the same one.
 *
 * Rejects with the backend's answer when the session cannot be continued; that
 * is also when the session ends and [`session.onEnded`] listeners are told. A
 * renewal that fails for any other reason — the network is down, the backend
 * asks to slow down — says nothing about the session, which may well still be
 * good.
 */
function refresh(): Promise<TokenPair> {
  renewal ??= ask()
    .then(adopt, (failure: unknown) => {
      // A 401 is the backend declining the refresh cookie: it is gone, too
      // old, or used before. Nothing is left to renew with.
      if (failure instanceof ApiError && failure.status === 401) end();
      throw failure;
    })
    .finally(() => {
      renewal = null;
    });
  return renewal;
}

function onEnded(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export const session = {
  /** The access token, when the session is open. */
  current: (): string | null => token,
  adopt,
  /** Ends the session without telling the `onEnded` listeners: for signing out, which knows. */
  drop,
  end,
  refresh,
  onEnded,
};

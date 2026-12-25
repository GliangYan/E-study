import { create } from 'zustand';

import { session } from '@/shared/api/session';
import type { Profile, TokenPair } from '@/shared/api/types';

/** Whether anybody is signed in: not yet known, yes, or no. */
export type AuthStatus = 'restoring' | 'authenticated' | 'anonymous';

export interface AuthState {
  /** Who is signed in, with what they may do as of their last sign-in or renewal. */
  user: Profile | null;
  status: AuthStatus;
  /**
   * Finds out whether the browser's cookie still opens a session, and opens
   * it if it does. Run when the application starts; asks once, however many
   * times it is called before the answer is in.
   */
  restore(): Promise<void>;
  /** Keeps the token and the user of a sign-in or a renewal. */
  signIn(pair: TokenPair): void;
  /** Replaces what is known about the user, as the backend now tells it. */
  setUser(user: Profile): void;
  /**
   * Forgets the user, and with them the token. This is only the forgetting:
   * a page signs somebody out through `useSignOut`, which first has the
   * backend end the session, and empties what was fetched for the user.
   */
  signOut(): void;
}

/** The restore in flight, so that a second call waits for it instead of asking again. */
let restoring: Promise<void> | null = null;

const signedOut = { user: null, status: 'anonymous' } as const;

export const useAuthStore = create<AuthState>()((set, get) => ({
  user: null,
  status: 'restoring',
  restore: async () => {
    // Known already: there is nothing to ask.
    if (get().status !== 'restoring') return;
    restoring ??= session
      .refresh()
      .then(
        (pair) => set({ user: pair.user, status: 'authenticated' }),
        // Whatever the reason — no session, or no backend to ask — nobody is
        // signed in as far as this page can tell.
        () => set(signedOut),
      )
      .finally(() => {
        restoring = null;
      });
    await restoring;
  },
  signIn: (pair) => {
    session.adopt(pair);
    set({ user: pair.user, status: 'authenticated' });
  },
  setUser: (user) => set({ user }),
  signOut: () => {
    session.drop();
    set(signedOut);
  },
}));

// The backend can end a session on its own: a forced sign-out, a password
// changed somewhere else, a refresh token that turned up twice. Whoever is on
// the page is a visitor again from that moment.
session.onEnded(() => useAuthStore.setState(signedOut));

import type { ReactElement } from 'react';

import { QueryClient } from '@tanstack/react-query';
import { render } from '@testing-library/react';
import { RouterProvider } from 'react-router/dom';

import { AppProviders } from '@/app/providers';
import { createAppRouter } from '@/app/router';
import { type AuthState, useAuthStore } from '@/auth/store';
import { profile } from '@/test/fixtures';

/**
 * A client that does not retry, so a failed query shows its error right away.
 * An answer is stale at once — every mount asks again — unless `freshForMs`
 * says how long the application would keep it: for the tests that are about
 * an answer being kept, or made stale on purpose.
 */
export function createTestQueryClient(freshForMs = 0): QueryClient {
  return new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: freshForMs } },
  });
}

/** What a test says about who is signed in; whatever it leaves out is the signed-in ordinary user. */
export type Who = Partial<Omit<AuthState, 'restore' | 'signIn' | 'setUser' | 'signOut'>>;

/**
 * Mounts the whole application as if the browser had opened `url`, signed in
 * as an ordinary user.
 *
 * `auth` replaces that. A user of the test's choosing is signed in unless the
 * test says otherwise; a visitor is `{ user: null, status: 'anonymous' }`; and
 * `{ user: null, status: 'restoring' }` leaves it to the application to find
 * out who is signed in.
 *
 * `queryClient` replaces the one every test otherwise gets.
 */
export function renderApp(
  url = '/',
  auth: Who = {},
  queryClient: QueryClient = createTestQueryClient(),
) {
  window.history.replaceState(null, '', url);
  useAuthStore.setState({ user: profile(), status: 'authenticated', ...auth });
  const router = createAppRouter();
  const view = render(
    <AppProviders queryClient={queryClient}>
      <RouterProvider router={router} />
    </AppProviders>,
  );
  return { ...view, queryClient, router };
}

/** Mounts one page together with the providers real pages get. */
export function renderWithProviders(ui: ReactElement) {
  return render(<AppProviders queryClient={createTestQueryClient()}>{ui}</AppProviders>);
}

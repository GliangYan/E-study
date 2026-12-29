import type { ComponentType } from 'react';
import type { RouteObject } from 'react-router';

import { createBrowserRouter, Navigate, Outlet } from 'react-router';

import { AuthGate } from '@/auth/AuthGate';
import { RequireAuth } from '@/auth/RequireAuth';
import { RequirePermission } from '@/auth/RequirePermission';
import { Entry, Loading } from '@/app/EntryPoint';
import { NotFoundPage } from '@/pages/error/NotFoundPage';
import { RouteErrorPage } from '@/pages/error/RouteErrorPage';

interface PageOfModule {
  path: string;
  permission: string;
  /** Brings the page's code, when the page is asked for. */
  load: () => Promise<{ Component: ComponentType }>;
}

/** The pages of the system module: where each lives, and what it takes to see. */
const SYSTEM_PAGES: readonly PageOfModule[] = [
  {
    path: 'system/users',
    permission: 'system:user:view',
    load: () => import('@/pages/system/UsersPage').then((page) => ({ Component: page.UsersPage })),
  },
  {
    path: 'system/roles',
    permission: 'system:role:view',
    load: () => import('@/pages/system/RolesPage').then((page) => ({ Component: page.RolesPage })),
  },
  {
    path: 'system/permissions',
    permission: 'system:permission:view',
    load: () =>
      import('@/pages/system/PermissionsPage').then((page) => ({
        Component: page.PermissionsPage,
      })),
  },
  {
    path: 'system/online',
    permission: 'system:online:view',
    load: () =>
      import('@/pages/system/OnlineSessionsPage').then((page) => ({
        Component: page.OnlineSessionsPage,
      })),
  },
  {
    path: 'system/logs',
    permission: 'system:log:view',
    load: () => import('@/pages/system/LogsPage').then((page) => ({ Component: page.LogsPage })),
  },
];

/**
 * The pages of the vocabulary study that are in the menu. The study page
 * itself is in no menu, for the home page leads to it, and is declared on
 * its own.
 */
const VOCAB_PAGES: readonly PageOfModule[] = [
  {
    path: 'compiler',
    permission: 'vocab:study:view',
    load: () =>
      import('@/pages/compiler/CompilerPage').then((page) => ({ Component: page.CompilerPage })),
  },
  {
    path: 'vocab/dictionaries',
    permission: 'vocab:dictionary:view',
    load: () =>
      import('@/pages/vocab/DictionariesPage').then((page) => ({
        Component: page.DictionariesPage,
      })),
  },
  {
    path: 'vocab/review',
    permission: 'vocab:study:view',
    load: () =>
      import('@/pages/vocab/review/ReviewPage').then((page) => ({ Component: page.ReviewPage })),
  },
];

/** Each page behind its own guard. */
const guardedPages = (pages: readonly PageOfModule[]): RouteObject[] =>
  pages.map(({ path, permission, load }) => ({
    path,
    element: (
      <RequirePermission code={permission}>
        <Outlet />
      </RequirePermission>
    ),
    // The guard is there at once; the page behind it loads when it is asked
    // for. It is an index route — the page at this very address — because a
    // route with no path of its own is a layout there, and is never the leaf.
    children: [{ index: true, lazy: load }],
  }));

/**
 * One router per application load. Created outside the React tree, as React
 * Router requires, and created anew in every test so that tests do not share
 * navigation state.
 *
 * Every page is declared here with what it takes to be seen. The menu is
 * built from what the backend says the user holds; which code runs for which
 * address is this file's to say, and nothing the server sends changes it.
 */
export function createAppRouter() {
  return createBrowserRouter([
    {
      path: '/',
      Component: AuthGate,
      // Sits on the root route so that a failure anywhere shows a readable
      // page instead of a blank screen.
      ErrorBoundary: RouteErrorPage,
      // Pages load their code when first asked for; this is what shows meanwhile.
      HydrateFallback: Loading,
      children: [
        { index: true, Component: Entry },
        {
          path: 'login',
          lazy: () =>
            import('@/pages/auth/LoginPage').then((page) => ({ Component: page.LoginPage })),
        },
        {
          path: 'register',
          lazy: () =>
            import('@/pages/auth/RegisterPage').then((page) => ({ Component: page.RegisterPage })),
        },
        {
          // Everything behind the sign-in.
          Component: RequireAuth,
          children: [
            {
              // …and inside the layout, which loads with the first page asked for.
              lazy: () =>
                import('@/layouts/AppLayout').then((layout) => ({ Component: layout.AppLayout })),
              children: [
                {
                  path: 'home',
                  lazy: () =>
                    import('@/pages/home/HomePage').then((page) => ({ Component: page.HomePage })),
                },
                {
                  path: 'account/password',
                  lazy: () =>
                    import('@/pages/account/ChangePasswordPage').then((page) => ({
                      Component: page.ChangePasswordPage,
                    })),
                },
                {
                  path: 'account/profile',
                  lazy: () =>
                    import('@/pages/account/ProfilePage').then((page) => ({
                      Component: page.ProfilePage,
                    })),
                },
                ...guardedPages(SYSTEM_PAGES),
                ...guardedPages(VOCAB_PAGES),
                {
                  path: 'vocab/stats',
                  element: (
                    <RequirePermission code="vocab:stats:view">
                      <Navigate to="/home#stats" replace />
                    </RequirePermission>
                  ),
                },
                {
                  // Not in the menu: the home page leads to it.
                  path: 'vocab/study',
                  element: (
                    <RequirePermission code="vocab:study:view">
                      <Outlet />
                    </RequirePermission>
                  ),
                  children: [
                    {
                      index: true,
                      lazy: () =>
                        import('@/pages/vocab/StudyPage').then((page) => ({
                          Component: page.StudyPage,
                        })),
                    },
                  ],
                },
                {
                  path: 'listening/:id?',
                  element: (
                    <RequirePermission code="practice:listening:view">
                      <Outlet />
                    </RequirePermission>
                  ),
                  children: [
                    { index: true, lazy: () => import('@/pages/listening/ListeningPage') },
                  ],
                },
                {
                  path: 'practice/:id?',
                  element: (
                    <RequirePermission code="practice:dialogue:view">
                      <Outlet />
                    </RequirePermission>
                  ),
                  children: [
                    {
                      index: true,
                      lazy: () =>
                        import('@/pages/practice/PracticePage').then((page) => ({
                          Component: page.PracticePage,
                        })),
                    },
                  ],
                },
              ],
            },
          ],
        },
        {
          path: '*',
          // The only "no such page" route, and outside the sign-in: a visitor
          // who mistypes an address is told so, not asked to sign in first.
          // It cannot also exist inside the layout — which route matches does
          // not depend on who is signed in, so this one would stop catching
          // visitors.
          element: <NotFoundPage />,
        },
      ],
    },
  ]);
}

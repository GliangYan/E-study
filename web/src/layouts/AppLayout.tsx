import { Backdrop } from '@/shared/space/Backdrop';
import { MenuFoldOutlined, MenuUnfoldOutlined } from '@ant-design/icons';
import { Button } from 'antd';
import { Brand } from './Brand';
import { PageNavigation } from './PrimaryNavigation';
import { useEffect, useMemo, useState } from 'react';
import { Link, Outlet, useLocation } from 'react-router';

import { HOME_PATH } from '@/auth/destination';
import { usePermission } from '@/auth/usePermission';
import { useSignOut } from '@/auth/useSignOut';
import { useAuthStore } from '@/auth/store';
import { ErrorAlert } from '@/shared/ui/ErrorAlert';

import { SidebarMenu } from './SidebarMenu';
import { sidebarOf } from './sidebar';
import { UserMenu } from './UserMenu';

/** Where how the sidebar was left is kept between loads: "collapsed" or "expanded". */
const SIDEBAR_MEMORY = 'estudy.sidebar';

/** Narrower than this, a page has no room beside an open sidebar. */
export const NARROW_WINDOW = '(max-width: 800px)';

const sidebarWasLeftCollapsed = (): boolean => {
  const left = window.localStorage.getItem(SIDEBAR_MEMORY);
  if (left !== null) return left === 'collapsed';
  // Nothing remembered and little room: the menu starts folded. It opens
  // when asked, and that is what is remembered from then on.
  return window.matchMedia?.(NARROW_WINDOW).matches ?? false;
};

/** Share the permission-filtered navigation, keeping a collapsible tree for system tables. */
export function AppLayout() {
  const user = useAuthStore((state) => state.user);
  const permission = usePermission();
  const signOut = useSignOut();
  const [collapsed, setCollapsed] = useState(sidebarWasLeftCollapsed);
  const { pathname } = useLocation();
  const [previousPage, setPreviousPage] = useState(pathname);

  // On a phone the open menu covers the page. Put it away after navigation
  // or a change to a narrow viewport without overwriting the desktop preference.
  if (pathname !== previousPage) {
    setPreviousPage(pathname);
    if (window.matchMedia?.(NARROW_WINDOW).matches) setCollapsed(true);
  }
  useEffect(() => {
    const media = window.matchMedia?.(NARROW_WINDOW);
    const resize = (event: MediaQueryListEvent): void => {
      if (event.matches) setCollapsed(true);
    };
    media?.addEventListener('change', resize);
    return () => media?.removeEventListener('change', resize);
  }, []);

  // The refusal of a sign-out the backend did not take, while it is still to be read.
  const [notSignedOut, setNotSignedOut] = useState<{ error: unknown } | null>(null);

  const entries = useMemo(() => {
    const items = sidebarOf(user?.menus ?? [], (code) => permission.has(code));
    if (permission.has('vocab:study:view') && !items.some((item) => item.path === '/compiler')) {
      const after = items.findIndex((item) => item.code === 'vocab:study:view');
      items.splice(after < 0 ? items.length : after + 1, 0, {
        key: '/compiler',
        path: '/compiler',
        name: '英语编译器',
        code: 'compiler',
        icon: '',
        children: [],
      });
    }
    return items;
  }, [user, permission]);
  const home = pathname.replace(/\/$/, '') === HOME_PATH;
  const admin = pathname.startsWith('/system/');
  const hasSidebar = admin && entries.length > 0;

  const toggleSidebar = (): void => {
    const next = !collapsed;
    window.localStorage.setItem(SIDEBAR_MEMORY, next ? 'collapsed' : 'expanded');
    setCollapsed(next);
  };

  // A sign-out the backend did not take is said here, and stays said: the
  // person must know they are still signed in.
  const leave = async (): Promise<void> => {
    setNotSignedOut(null);
    try {
      await signOut();
    } catch (error) {
      setNotSignedOut({ error });
    }
  };

  return (
    <div
      className={
        home
          ? 'app-shell space-shell'
          : admin
            ? 'app-shell admin-shell'
            : 'app-shell learning-shell'
      }
    >
      {!home && <Backdrop kind="orbit" />}
      <a className="skip-link" href="#content">
        跳到主要内容
      </a>
      <header className="app-header">
        {hasSidebar ? (
          <Button
            type="text"
            className="app-sidebar-toggle"
            onClick={toggleSidebar}
            aria-label={collapsed ? '展开菜单' : '收起菜单'}
            aria-expanded={!collapsed}
            aria-controls="app-navigation"
            icon={collapsed ? <MenuUnfoldOutlined /> : <MenuFoldOutlined />}
          />
        ) : null}
        <Link to={HOME_PATH} className="app-brand">
          <Brand />
        </Link>
        {!home && !admin && <PageNavigation key={pathname} entries={entries} />}
        <UserMenu name={user?.display_name ?? ''} onSignOut={leave} />
      </header>
      <div className="app-body">
        {hasSidebar ? (
          <aside className="app-sider" data-collapsed={collapsed}>
            <nav id="app-navigation" aria-label="主导航">
              <SidebarMenu entries={entries} collapsed={collapsed} />
            </nav>
          </aside>
        ) : null}
        <div id="content" className="app-content" tabIndex={-1}>
          {notSignedOut ? (
            <div className="app-notice">
              <ErrorAlert error={notSignedOut.error} onClose={() => setNotSignedOut(null)}>
                还没有退出登录，请重试。
              </ErrorAlert>
            </div>
          ) : null}
          <Outlet context={entries} />
        </div>
      </div>
    </div>
  );
}

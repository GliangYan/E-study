import type { MenuProps } from 'antd';

import { Menu } from 'antd';
import { useMemo, useState } from 'react';
import { Link, useLocation } from 'react-router';

import { iconNamed } from './menuIcons';
import { isFolder, trailTo, type SidebarEntry } from './sidebar';

/** What the menu is given: a folder opens, and a page is a link to itself. */
function itemsOf(
  entries: SidebarEntry[],
  current: string | undefined,
): NonNullable<MenuProps['items']> {
  return entries.map((entry) => {
    const icon = iconNamed(entry.icon);
    if (isFolder(entry)) {
      return {
        key: entry.key,
        icon,
        label: entry.name,
        children: itemsOf(entry.children, current),
      };
    }
    return {
      key: entry.key,
      icon,
      label: (
        <Link to={entry.path ?? '/'} aria-current={entry.key === current ? 'page' : undefined}>
          {entry.name}
        </Link>
      ),
    };
  });
}

/**
 * The sidebar's menu: every page the user may go to, with the one they are
 * on marked, inside folders that are open when there is something in them
 * to see.
 */
export function SidebarMenu({
  entries,
  collapsed,
}: {
  entries: SidebarEntry[];
  collapsed: boolean;
}) {
  const { pathname } = useLocation();
  const trail = useMemo(() => trailTo(entries, pathname), [entries, pathname]);
  const [openKeys, setOpenKeys] = useState<string[]>(() => trail.slice(0, -1));
  const [placedAt, setPlacedAt] = useState(pathname);

  if (placedAt !== pathname) {
    // Arrived at a page without clicking the menu — from the address bar, or
    // from a link in a page — so the folders above it open, and it can be
    // seen where it is.
    setPlacedAt(pathname);
    const missing = trail.slice(0, -1).filter((key) => !openKeys.includes(key));
    if (missing.length > 0) setOpenKeys([...openKeys, ...missing]);
  }

  const at = trail.at(-1);

  return (
    <Menu
      mode="inline"
      inlineCollapsed={collapsed}
      items={itemsOf(entries, at)}
      selectedKeys={at ? [at] : []}
      // Collapsed, the folders are popups, which the menu keeps open and shut by itself.
      openKeys={collapsed ? undefined : openKeys}
      onOpenChange={(keys) => setOpenKeys(keys.map(String))}
    />
  );
}

import type { MenuNode } from '@/shared/api/types';

import { isInsideTheSite } from '@/auth/destination';

export interface SidebarEntry {
  /** What the menu knows an entry by: a folder by its number, a page by its address. */
  key: string;
  code: string;
  name: string;
  /** The name of an icon, as the backend keeps it; empty for none. */
  icon: string;
  /** Where a page leads. A folder leads nowhere: it only opens. */
  path: string | null;
  children: SidebarEntry[];
}

export function isFolder(entry: SidebarEntry): boolean {
  return entry.children.length > 0;
}

/**
 * The sidebar of one user, from what the backend sent and from what the user
 * holds.
 *
 * The backend already leaves out what the user does not hold, and the same
 * rule is applied here again: what a person may see is not left to one side
 * of the network alone. A page whose address is not of this site is left out
 * for the same reason — the menu is a list of links, and nobody but this
 * application decides where they go.
 */
export function sidebarOf(menus: MenuNode[], has: (code: string) => boolean): SidebarEntry[] {
  const entries: SidebarEntry[] = [];
  for (const node of menus) {
    // The report lives on the home screen. Keep its permission and legacy route.
    if (node.code === 'vocab:stats:view' || node.path === '/vocab/stats') continue;
    const children = sidebarOf(node.children, has);
    if (
      node.code === 'vocab:study:view' &&
      has(node.code) &&
      !children.some((c) => c.path === '/vocab/review')
    ) {
      children.splice(1, 0, {
        key: '/vocab/review',
        code: node.code,
        path: '/vocab/review',
        name: '单词复习',
        icon: 'review',
        children: [],
      });
    }
    if (children.length > 0) {
      // A folder is kept for what is below it; its own code guards nothing.
      entries.push({
        key: `folder:${node.id}`,
        code: node.code,
        name: node.name,
        icon: node.icon,
        path: null,
        children,
      });
    } else if (has(node.code) && isInsideTheSite(node.path)) {
      const path = node.path;
      entries.push({
        code: node.code,
        key: path,
        name: node.name,
        icon: node.icon,
        path,
        children,
      });
    }
  }
  return entries;
}

/** Whether the page at `path` is the one at `pathname`: the same address, or a level below it. */
function leadsTo(path: string, pathname: string): boolean {
  return pathname === path || pathname.startsWith(`${path}/`);
}

/**
 * The trail down the sidebar to the page at `pathname`: its folders from the
 * top, then the page. Empty where no page of the sidebar is — at a folder,
 * which is not a page, or at an address the sidebar knows nothing of.
 *
 * A page more than one trail could reach is the one with the longer address:
 * the page about a user is nearer than the page listing them.
 */
export function trailTo(entries: SidebarEntry[], pathname: string): string[] {
  let trail: string[] = [];
  let reach = 0;

  const visit = (list: SidebarEntry[], above: string[]): void => {
    for (const entry of list) {
      if (isFolder(entry)) {
        visit(entry.children, [...above, entry.key]);
        continue;
      }
      const path = entry.path ?? '';
      if (path.length > reach && leadsTo(path, pathname)) {
        reach = path.length;
        trail = [...above, entry.key];
      }
    }
  };

  visit(entries, []);
  return trail;
}

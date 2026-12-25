import type { ReactNode } from 'react';

import type { PermissionNode } from '@/shared/api/types';

/** One place a permission can be put, as the menu of places is given it. */
export interface Place {
  value: number;
  title: ReactNode;
  /** What typing in the menu of places is matched against. */
  searchText: string;
  /** Not a place: the permission would end up under itself. */
  disabled: boolean;
  children?: Place[];
}

/** A permission and everything under it. */
export function withDescendants(permission: PermissionNode, into = new Set<number>()): Set<number> {
  into.add(permission.id);
  for (const child of permission.children) withDescendants(child, into);
  return into;
}

/**
 * The tree as a list of places to put a permission under. Those in
 * `excluded` are shown and cannot be chosen: a permission put under itself,
 * or under one of its own children, would have no way back to the top.
 */
export function placesOf(
  permissions: PermissionNode[],
  excluded: ReadonlySet<number> = new Set(),
): Place[] {
  return permissions.map((permission) => {
    const place: Place = {
      value: permission.id,
      disabled: excluded.has(permission.id),
      title: (
        <span className="permission-entry">
          <span>{permission.name}</span>
          <code>{permission.code}</code>
        </span>
      ),
      searchText: `${permission.name} ${permission.code}`,
    };
    if (permission.children.length > 0) place.children = placesOf(permission.children, excluded);
    return place;
  });
}

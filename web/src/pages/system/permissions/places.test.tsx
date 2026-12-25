import type { Place } from './places';

import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';

import { permissionNode, systemPermissions } from '@/test/fixtures';

import { placesOf, withDescendants } from './places';

const tree = () => {
  const [root] = systemPermissions();
  if (!root) throw new Error('the seed tree has no root');
  return [root];
};

function findPlace(code: string, places: Place[]): Place | undefined {
  for (const place of places) {
    if (place.searchText.includes(code)) return place;
    const below = findPlace(code, place.children ?? []);
    if (below) return below;
  }
  return undefined;
}

/** The place standing for the permission with this code, wherever it is in the tree. */
function placeOf(code: string, places: Place[]): Place {
  const found = findPlace(code, places);
  if (!found) throw new Error(`there is no place with ${code} in it`);
  return found;
}

describe('the places a permission can be put under', () => {
  it('keeps the tree as it is, each place saying its name and its code', () => {
    const places = placesOf(tree());

    expect(places).toHaveLength(1);
    expect(placeOf('system:manage:view', places).disabled).toBe(false);
    expect(placeOf('system:manage:view', places).children).toHaveLength(5);
    expect(placeOf('system:user:view', places).searchText).toBe('用户管理 system:user:view');
    expect(renderToStaticMarkup(placeOf('system:user:view', places).title)).toContain(
      'system:user:view',
    );
  });

  it('takes the permission itself and everything under it out of reach, and nothing else', () => {
    const [root] = tree();
    if (!root) throw new Error('the seed tree has no root');
    const users = root.children.find((child) => child.code === 'system:user:view');
    if (!users) throw new Error('the seed tree has no page of users');
    const places = placesOf(tree(), withDescendants(users));

    expect(placeOf('system:manage:view', places).disabled).toBe(false);
    expect(placeOf('system:role:view', places).disabled).toBe(false);
    expect(placeOf('system:user:view', places).disabled).toBe(true);
    expect(placeOf('system:user:create', places).disabled).toBe(true);
  });

  it('takes nothing out of reach when there is nothing to leave out', () => {
    const flat = placesOf([
      permissionNode({ id: 9, name: '题库管理', code: 'practice:bank:view' }, [
        permissionNode({ id: 10, name: '同步题库', code: 'practice:bank:sync' }),
      ]),
    ]);

    expect(flat[0]?.disabled).toBe(false);
    expect(flat[0]?.children?.[0]?.disabled).toBe(false);
  });
});

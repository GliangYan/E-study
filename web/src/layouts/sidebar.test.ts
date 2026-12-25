import type { MenuNode } from '@/shared/api/types';

import { describe, expect, it } from 'vitest';

import { systemMenus } from '@/test/fixtures';

import { isFolder, sidebarOf, trailTo } from './sidebar';

const holdsNothing = (): boolean => false;
const holdsEverything = (): boolean => true;
const holds =
  (...codes: string[]) =>
  (code: string): boolean =>
    codes.includes(code);

const page = (overrides: Partial<MenuNode>): MenuNode => ({
  id: 99,
  name: '一页',
  code: 'some:page:view',
  path: '/some/page',
  icon: '',
  sort_order: 0,
  children: [],
  ...overrides,
});

const folder = (children: MenuNode[], overrides: Partial<MenuNode> = {}): MenuNode => ({
  id: 98,
  name: '一个目录',
  code: 'some:folder:view',
  path: '/some',
  icon: '',
  sort_order: 0,
  children,
  ...overrides,
});

const namesOf = (entries: ReturnType<typeof sidebarOf>): unknown[] =>
  entries.map((entry) => [entry.name, entry.path, namesOf(entry.children)]);

describe('the sidebar', () => {
  it('keeps the pages the user holds, and the folders that lead to them', () => {
    const entries = sidebarOf(systemMenus(), holds('system:user:view', 'system:log:view'));

    expect(namesOf(entries)).toEqual([
      [
        '系统管理',
        null,
        [
          ['用户管理', '/system/users', []],
          ['日志查询', '/system/logs', []],
        ],
      ],
    ]);
  });

  it('tells a folder from a page', () => {
    const [entry] = sidebarOf(systemMenus(), holdsEverything);

    expect(entry && isFolder(entry)).toBe(true);
    expect(entry?.children.every((child) => !isFolder(child))).toBe(true);
  });

  it('leaves out a page the user does not hold, even when the backend sent it', () => {
    const entries = sidebarOf(systemMenus(), holds('system:role:view'));

    expect(namesOf(entries)).toEqual([['系统管理', null, [['角色管理', '/system/roles', []]]]]);
  });

  it('leaves out a folder that leads nowhere the user can go', () => {
    const menus = [
      folder([page({ id: 1 })]),
      folder([page({ id: 2 }), page({ id: 3 })], { id: 4, path: '/other' }),
    ];

    expect(sidebarOf(menus, holdsNothing)).toEqual([]);
  });

  it('leaves out a page whose address is not of this site', () => {
    const menus = folder([
      page({ id: 1, path: '//somewhere-else.example/users' }),
      page({ id: 2, path: 'https://somewhere-else.example/users' }),
      page({ id: 3, path: '' }),
    ]);

    expect(sidebarOf([menus], holds('some:page:view'))).toEqual([]);
  });

  it('takes a menu with nothing below it for a page, as the backend does', () => {
    const menus = folder([], { path: '/some/page', name: '自成一线的页' });

    expect(namesOf(sidebarOf([menus], holdsEverything))).toEqual([
      ['自成一线的页', '/some/page', []],
    ]);
    // …but only for whoever holds it.
    expect(sidebarOf([menus], holdsNothing)).toEqual([]);
  });

  it('works through folders more than one deep', () => {
    const menus = folder([
      folder([page({ id: 3, path: '/some/deep/page', name: '深处的页' })], {
        id: 2,
        path: '/some/deep',
        name: '深处的目录',
      }),
    ]);

    expect(namesOf(sidebarOf([menus], holdsEverything))).toEqual([
      ['一个目录', null, [['深处的目录', null, [['深处的页', '/some/deep/page', []]]]]],
    ]);
    expect(trailTo(sidebarOf([menus], holdsEverything), '/some/deep/page')).toEqual([
      'folder:98',
      'folder:2',
      '/some/deep/page',
    ]);
  });
});

describe('where the sidebar says the user is', () => {
  const entries = sidebarOf(systemMenus(), holdsEverything);

  it('is the page at the address, with the folders above it', () => {
    expect(trailTo(entries, '/system/roles')).toEqual(['folder:1', '/system/roles']);
  });

  it('is still that page one level below it', () => {
    expect(trailTo(entries, '/system/roles/7/edit')).toEqual(['folder:1', '/system/roles']);
  });

  it('is nothing at a folder, which is not a page', () => {
    expect(trailTo(entries, '/system')).toEqual([]);
  });

  it('is nothing where no page of the sidebar is', () => {
    expect(trailTo(entries, '/home')).toEqual([]);
    expect(trailTo(entries, '/system/users-and-more')).toEqual([]);
  });
});

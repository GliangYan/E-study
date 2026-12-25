import type {
  LoginLogView,
  MenuNode,
  OperationLogView,
  PageResponse,
  PermissionNode,
  Profile,
  RoleView,
  SessionView,
  TokenPair,
  UserView,
} from '@/shared/api/types';

function menuNode(overrides: Partial<MenuNode>, children: MenuNode[] = []): MenuNode {
  return { id: 0, name: '', code: '', path: '', icon: '', sort_order: 0, children, ...overrides };
}

/**
 * The sidebar of the seed data, as `/auth/me` answers it to whoever holds every
 * system permission: one folder, five pages.
 */
export function systemMenus(): MenuNode[] {
  return [
    menuNode(
      {
        id: 1,
        name: '系统管理',
        code: 'system:manage:view',
        path: '/system',
        icon: 'setting',
        sort_order: 900,
      },
      [
        menuNode({
          id: 10,
          name: '用户管理',
          code: 'system:user:view',
          path: '/system/users',
          icon: 'user',
          sort_order: 10,
        }),
        menuNode({
          id: 20,
          name: '角色管理',
          code: 'system:role:view',
          path: '/system/roles',
          icon: 'role',
          sort_order: 20,
        }),
        menuNode({
          id: 30,
          name: '权限管理',
          code: 'system:permission:view',
          path: '/system/permissions',
          icon: 'key',
          sort_order: 30,
        }),
        menuNode({
          id: 40,
          name: '在线用户',
          code: 'system:online:view',
          path: '/system/online',
          icon: 'online',
          sort_order: 40,
        }),
        menuNode({
          id: 50,
          name: '日志查询',
          code: 'system:log:view',
          path: '/system/logs',
          icon: 'file_text',
          sort_order: 50,
        }),
      ],
    ),
  ];
}

/**
 * The sidebar of the seed data as a learner is answered it: the dialogue
 * practice, and the folder of the vocabulary study with its two pages. The
 * study page itself is in no menu: the home page leads to it.
 */
export function vocabMenus(): MenuNode[] {
  return [
    menuNode({
      id: 2,
      name: '情景对话',
      code: 'practice:dialogue:view',
      path: '/practice',
      icon: 'comment',
      sort_order: 100,
    }),
    menuNode(
      {
        id: 3,
        name: '单词学习',
        code: 'vocab:study:view',
        path: '/vocab',
        icon: 'book',
        sort_order: 200,
      },
      [
        menuNode({
          id: 31,
          name: '词典库',
          code: 'vocab:dictionary:view',
          path: '/vocab/dictionaries',
          icon: 'list',
          sort_order: 10,
        }),
        menuNode({
          id: 32,
          name: '学习统计',
          code: 'vocab:stats:view',
          path: '/vocab/stats',
          icon: 'chart',
          sort_order: 20,
        }),
      ],
    ),
  ];
}

/** A signed-in user who holds one permission and sees no menu, as `/auth/me` answers. */
export function profile(overrides: Partial<Profile> = {}): Profile {
  return {
    id: 7,
    username: 'ada',
    display_name: 'Ada',
    email: null,
    must_change_password: false,
    is_superuser: false,
    roles: ['learner'],
    permissions: ['practice:play'],
    data_scope: 'SELF',
    menus: [],
    ...overrides,
  };
}

/** What a login or a renewal answers: a token, and who it was given to. */
export function tokenPair(overrides: Partial<TokenPair> = {}): TokenPair {
  return {
    access_token: 'token-1',
    expires_in: 900,
    token_type: 'Bearer',
    user: profile(),
    ...overrides,
  };
}

/** Whoever holds every permission, with the sidebar that goes with it. */
export function administrator(overrides: Partial<Profile> = {}): Profile {
  return profile({ is_superuser: true, permissions: ['*'], menus: systemMenus(), ...overrides });
}

/** A user as an administrator sees them: an ordinary learner, switched on. */
export function userView(overrides: Partial<UserView> = {}): UserView {
  return {
    id: 9,
    username: 'grace',
    display_name: 'Grace',
    email: 'grace@example.com',
    is_builtin_admin: false,
    must_change_password: false,
    roles: ['learner'],
    status: 'active',
    created_at: '2026-12-01T08:30:00Z',
    ...overrides,
  };
}

/** The role every person who registers is given, as `/system/roles` answers it. */
export function roleView(overrides: Partial<RoleView> = {}): RoleView {
  return {
    id: 3,
    name: '学习者',
    code: 'learner',
    description: '注册用户的默认角色',
    data_scope: 'SELF',
    is_builtin: true,
    enabled: true,
    permissions: [],
    ...overrides,
  };
}

/** What a few browsers say of themselves, as the backend writes it down. */
export const CHROME_ON_MAC =
  'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36';
export const SAFARI_ON_IPAD =
  'Mozilla/5.0 (iPad; CPU OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1';

/** A live session of somebody else, as `/system/online/sessions` answers it. */
export function sessionView(overrides: Partial<SessionView> = {}): SessionView {
  return {
    id: 'sid-grace',
    user_id: 9,
    username: 'grace',
    created_at: '2026-12-11T08:30:00Z',
    last_seen_at: '2026-12-11T08:58:00Z',
    ip: '203.0.113.7',
    user_agent: SAFARI_ON_IPAD,
    current: false,
    ...overrides,
  };
}

/** A login attempt that did not work, as `/system/logs/login` answers it. */
export function loginLogView(overrides: Partial<LoginLogView> = {}): LoginLogView {
  return {
    id: 5,
    user_id: 9,
    username: 'grace',
    success: false,
    reason: 'wrong_password',
    ip: '203.0.113.7',
    user_agent: CHROME_ON_MAC,
    created_at: '2026-12-11T08:30:00Z',
    ...overrides,
  };
}

/** A write that worked, as `/system/logs/operation` answers it. */
export function operationLogView(overrides: Partial<OperationLogView> = {}): OperationLogView {
  return {
    id: 11,
    user_id: 7,
    username: 'ada',
    module: 'role',
    action: 'set_permissions',
    target: 'learner',
    params: { permission_codes: ['system:role:view'] },
    success: true,
    error_message: '',
    duration_ms: 12,
    ip: '203.0.113.7',
    request_id: 'req-11',
    created_at: '2026-12-11T08:30:00Z',
    ...overrides,
  };
}

/** One page of a list: these rows, and nothing beyond them. */
export function pageOf<Item>(
  items: Item[],
  overrides: Partial<PageResponse<Item>> = {},
): PageResponse<Item> {
  return { items, page: 1, page_size: 20, total: items.length, ...overrides };
}

/** One entry of the tree of permissions. */
export function permissionNode(
  overrides: Partial<PermissionNode>,
  children: PermissionNode[] = [],
): PermissionNode {
  return {
    id: 0,
    parent_id: null,
    name: '',
    code: '',
    kind: 'menu',
    path: '',
    icon: '',
    sort_order: 0,
    enabled: true,
    children,
    ...overrides,
  };
}

/** The same tree, every entry saying which one it is under — as the backend answers it. */
function withParents(node: PermissionNode, parentId: number | null): PermissionNode {
  return {
    ...node,
    parent_id: parentId,
    children: node.children.map((child) => withParents(child, node.id)),
  };
}

const buttonOf = (id: number, name: string, code: string, sort_order: number): PermissionNode =>
  permissionNode({ id, name, code, kind: 'button', sort_order });

const pageOfPermissions = (
  id: number,
  name: string,
  code: string,
  path: string,
  icon: string,
  sort_order: number,
  buttons: PermissionNode[],
): PermissionNode => permissionNode({ id, name, code, path, icon, sort_order }, buttons);

/**
 * The tree of the seed data, as `/system/permissions` answers it: a folder,
 * the pages in it, and what can be done on each.
 */
export function systemPermissions(): PermissionNode[] {
  const root = permissionNode(
    {
      id: 1,
      name: '系统管理',
      code: 'system:manage:view',
      path: '/system',
      icon: 'setting',
      sort_order: 900,
    },
    [
      pageOfPermissions(10, '用户管理', 'system:user:view', '/system/users', 'user', 10, [
        buttonOf(11, '新建用户', 'system:user:create', 11),
        buttonOf(12, '编辑用户', 'system:user:update', 12),
        buttonOf(13, '删除用户', 'system:user:delete', 13),
      ]),
      pageOfPermissions(20, '角色管理', 'system:role:view', '/system/roles', 'role', 20, [
        buttonOf(21, '新建角色', 'system:role:create', 21),
        buttonOf(22, '编辑角色', 'system:role:update', 22),
        buttonOf(23, '删除角色', 'system:role:delete', 23),
      ]),
      pageOfPermissions(
        30,
        '权限管理',
        'system:permission:view',
        '/system/permissions',
        'key',
        30,
        [
          buttonOf(31, '新建权限', 'system:permission:create', 31),
          buttonOf(32, '编辑权限', 'system:permission:update', 32),
          buttonOf(33, '删除权限', 'system:permission:delete', 33),
        ],
      ),
      pageOfPermissions(40, '在线用户', 'system:online:view', '/system/online', 'online', 40, [
        buttonOf(41, '强制下线', 'system:online:logout', 41),
      ]),
      pageOfPermissions(50, '日志查询', 'system:log:view', '/system/logs', 'file_text', 50, []),
    ],
  );
  return [withParents(root, null)];
}

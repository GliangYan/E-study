-- seed roles and permissions
--
-- 内置的三个角色，以及"系统管理"模块的权限。
--
-- - 放在迁移里而不是启动时插入：它和表结构一起有版本、有校验和，所有环境得到的是同一份数据。
-- - 编号是写死的（表在这个迁移执行时一定是空的），为的是下面的父子关系能写得清楚。
--   程序只按角色码和权限码查找，从不依赖这些编号。
-- - 超级管理员不逐条关联权限：程序把它当作拥有全部权限，以后新增权限不用回头给它补。
-- - 内容管理员现在没有任何权限：内容相关的权限等业务模块出现时，在后续迁移里授予。
-- - "系统管理"本身是一个目录，它不守卫任何接口；有下级菜单可见时它才显示。

INSERT INTO `sys_role` (`id`, `name`, `code`, `description`, `data_scope`, `is_builtin`, `enabled`) VALUES
    (1, '超级管理员', 'super_admin',   '拥有全部权限，可以管理用户、角色、权限、在线用户和日志', 'ALL',  1, 1),
    (2, '内容管理员', 'content_admin', '管理学习内容',                                      'ALL',  1, 1),
    (3, '学习者',     'learner',       '注册用户的默认角色',                                 'SELF', 1, 1);

INSERT INTO `sys_permission` (`id`, `parent_id`, `name`, `code`, `kind`, `path`, `icon`, `sort_order`, `enabled`) VALUES
    --  目录
    (1,   NULL, '系统管理',   'system:manage:view',       'menu',   '/system',             'setting',   900, 1),
    --  用户管理
    (10,  1,    '用户管理',   'system:user:view',         'menu',   '/system/users',       'user',       10, 1),
    (11,  10,   '新建用户',   'system:user:create',       'button', '',                    '',           11, 1),
    (12,  10,   '编辑用户',   'system:user:update',       'button', '',                    '',           12, 1),
    (13,  10,   '删除用户',   'system:user:delete',       'button', '',                    '',           13, 1),
    --  角色管理
    (20,  1,    '角色管理',   'system:role:view',         'menu',   '/system/roles',       'role',       20, 1),
    (21,  20,   '新建角色',   'system:role:create',       'button', '',                    '',           21, 1),
    (22,  20,   '编辑角色',   'system:role:update',       'button', '',                    '',           22, 1),
    (23,  20,   '删除角色',   'system:role:delete',       'button', '',                    '',           23, 1),
    --  权限管理
    (30,  1,    '权限管理',   'system:permission:view',   'menu',   '/system/permissions', 'key',       30, 1),
    (31,  30,   '新建权限',   'system:permission:create', 'button', '',                    '',           31, 1),
    (32,  30,   '编辑权限',   'system:permission:update', 'button', '',                    '',           32, 1),
    (33,  30,   '删除权限',   'system:permission:delete', 'button', '',                    '',           33, 1),
    --  在线用户
    (40,  1,    '在线用户',   'system:online:view',       'menu',   '/system/online',      'online',     40, 1),
    (41,  40,   '强制下线',   'system:online:logout',     'button', '',                    '',           41, 1),
    --  日志查询
    (50,  1,    '日志查询',   'system:log:view',          'menu',   '/system/logs',        'file_text',  50, 1);

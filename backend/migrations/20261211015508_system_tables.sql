-- system tables
--
-- 登录与权限要用的七张表：用户、角色、权限、两张关联表、登录日志、操作日志。
--
-- 几个约定的理由：
-- - 用户名唯一，排序规则不区分大小写，所以 Ada 与 ada 是同一个账号。账号删除是软删除：
--   状态改为 deleted，用户名改写成 deleted~<编号>~<原名>，原名因此可以再被注册。
-- - 权限码统一是 模块:资源:动作，同一棵树里同时放菜单、按钮和只给接口用的权限。
-- - 不用外键，关联关系由应用层保证并用测试覆盖（设计文档 5.5）。
-- - 时间一律由数据库按 UTC 写入（驱动把每个会话的时区设为 +00:00）。
-- - 关联表和日志表只追加或整行增删，从不上 UPDATE，所以没有 updated_at。
-- - 编号和计数都用有符号的整数：Rust 一侧统一用 i64，驱动不允许有符号与无符号混用。

CREATE TABLE `sys_user` (
    `id`                   BIGINT NOT NULL AUTO_INCREMENT,
    `username`             VARCHAR(64)     NOT NULL COMMENT '登录名，不区分大小写唯一；已删除的账号改名为 deleted~<编号>~<原名>',
    `password_hash`        VARCHAR(255)    NOT NULL COMMENT 'Argon2id 的 PHC 字符串',
    `display_name`         VARCHAR(64)     NOT NULL COMMENT '界面上显示的名字',
    `email`                VARCHAR(255)    NULL     COMMENT '可选',
    `status`               VARCHAR(16)     NOT NULL DEFAULT 'active' COMMENT 'active | disabled | deleted',
    `must_change_password` TINYINT(1)      NOT NULL DEFAULT 0 COMMENT '为 1 时，改掉密码之前只能访问白名单接口',
    `is_builtin_admin`     TINYINT(1)      NOT NULL DEFAULT 0 COMMENT '首次启动时自动创建的管理员；不能删除',
    `created_at`           DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    `updated_at`           DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3) ON UPDATE CURRENT_TIMESTAMP(3),
    PRIMARY KEY (`id`),
    UNIQUE KEY `uk_sys_user_username` (`username`),
    KEY `idx_sys_user_status_created` (`status`, `created_at`),
    CONSTRAINT `ck_sys_user_status` CHECK (`status` IN ('active', 'disabled', 'deleted'))
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_0900_ai_ci COMMENT = '用户';

CREATE TABLE `sys_role` (
    `id`          BIGINT NOT NULL AUTO_INCREMENT,
    `name`        VARCHAR(32)     NOT NULL COMMENT '显示名',
    `code`        VARCHAR(32)     NOT NULL COMMENT '角色码，程序按它查找',
    `description` VARCHAR(255)    NOT NULL DEFAULT '',
    `data_scope`  VARCHAR(8)      NOT NULL DEFAULT 'SELF' COMMENT 'ALL：能看所有用户的数据；SELF：只能看自己的',
    `is_builtin`  TINYINT(1)      NOT NULL DEFAULT 0 COMMENT '内置角色不能删除',
    `enabled`     TINYINT(1)      NOT NULL DEFAULT 1,
    `created_at`  DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    `updated_at`  DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3) ON UPDATE CURRENT_TIMESTAMP(3),
    PRIMARY KEY (`id`),
    UNIQUE KEY `uk_sys_role_code` (`code`),
    CONSTRAINT `ck_sys_role_data_scope` CHECK (`data_scope` IN ('ALL', 'SELF'))
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_0900_ai_ci COMMENT = '角色';

CREATE TABLE `sys_permission` (
    `id`         BIGINT NOT NULL AUTO_INCREMENT,
    `parent_id`  BIGINT NULL     COMMENT '上级权限；顶层为空',
    `name`       VARCHAR(32)     NOT NULL COMMENT '显示名',
    `code`       VARCHAR(64)     NOT NULL COMMENT '模块:资源:动作',
    `kind`       VARCHAR(8)      NOT NULL COMMENT 'menu：侧边栏的一页；button：页面里的一个操作；api：只给接口用',
    `path`       VARCHAR(128)    NOT NULL DEFAULT '' COMMENT '菜单对应的前端路由',
    `icon`       VARCHAR(32)     NOT NULL DEFAULT '' COMMENT '菜单图标的名字，由前端解释',
    `sort_order` INT             NOT NULL DEFAULT 0 COMMENT '同一层里的显示顺序，小的在前',
    `enabled`    TINYINT(1)      NOT NULL DEFAULT 1,
    `created_at` DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    `updated_at` DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3) ON UPDATE CURRENT_TIMESTAMP(3),
    PRIMARY KEY (`id`),
    UNIQUE KEY `uk_sys_permission_code` (`code`),
    KEY `idx_sys_permission_parent` (`parent_id`),
    CONSTRAINT `ck_sys_permission_kind` CHECK (`kind` IN ('menu', 'button', 'api'))
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_0900_ai_ci COMMENT = '权限（菜单、按钮、接口）';

CREATE TABLE `sys_user_role` (
    `user_id`    BIGINT NOT NULL,
    `role_id`    BIGINT NOT NULL,
    `created_at` DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    PRIMARY KEY (`user_id`, `role_id`),
    KEY `idx_sys_user_role_role` (`role_id`)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_0900_ai_ci COMMENT = '用户与角色';

CREATE TABLE `sys_role_permission` (
    `role_id`       BIGINT NOT NULL,
    `permission_id` BIGINT NOT NULL,
    `created_at`    DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    PRIMARY KEY (`role_id`, `permission_id`),
    KEY `idx_sys_role_permission_permission` (`permission_id`)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_0900_ai_ci COMMENT = '角色与权限';

CREATE TABLE `sys_login_log` (
    `id`         BIGINT NOT NULL AUTO_INCREMENT,
    `username`   VARCHAR(64)     NOT NULL COMMENT '登录时输入的用户名，截到 64 个字符',
    `user_id`    BIGINT NULL     COMMENT '用户不存在时为空',
    `success`    TINYINT(1)      NOT NULL,
    `reason`     VARCHAR(32)     NOT NULL COMMENT 'ok | wrong_password | unknown_user | locked | captcha | disabled | rate_limited',
    `ip`         VARCHAR(45)     NULL     COMMENT '取不到时为空',
    `user_agent` VARCHAR(255)    NOT NULL DEFAULT '',
    `created_at` DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    PRIMARY KEY (`id`),
    KEY `idx_sys_login_log_created` (`created_at`),
    KEY `idx_sys_login_log_username_created` (`username`, `created_at`)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_0900_ai_ci COMMENT = '登录日志';

CREATE TABLE `sys_operation_log` (
    `id`            BIGINT NOT NULL AUTO_INCREMENT,
    `user_id`       BIGINT NULL     COMMENT '操作人',
    `username`      VARCHAR(64)     NOT NULL,
    `module`        VARCHAR(32)     NOT NULL COMMENT '例如 user、role',
    `action`        VARCHAR(32)     NOT NULL COMMENT '例如 create、update',
    `target`        VARCHAR(128)    NOT NULL DEFAULT '' COMMENT '操作对象的编号，例如 user:42',
    `params`        JSON            NULL     COMMENT '请求参数，敏感字段已替换为 ***',
    `success`       TINYINT(1)      NOT NULL,
    `error_message` VARCHAR(255)    NOT NULL DEFAULT '',
    `duration_ms`   INT             NOT NULL DEFAULT 0,
    `ip`            VARCHAR(45)     NULL,
    `request_id`    VARCHAR(128)    NOT NULL DEFAULT '',
    `created_at`    DATETIME(3)     NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    PRIMARY KEY (`id`),
    KEY `idx_sys_operation_log_created` (`created_at`),
    KEY `idx_sys_operation_log_user_created` (`user_id`, `created_at`),
    KEY `idx_sys_operation_log_module_created` (`module`, `created_at`)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_0900_ai_ci COMMENT = '操作日志';

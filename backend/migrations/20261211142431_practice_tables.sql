-- practice tables
--
-- 情景对话的两张表：一局（biz_practice_session）和一局里的每一轮（biz_practice_turn），
-- 外加“情景对话”这个菜单的权限，授予学习者。
--
-- 几个约定的理由：
-- - 一局有两个编号：id 只在库内用（轮次靠它关联）；public_id 是随机的 UUID，地址里只出现它。
--   查询一律同时按编号和用户：不是自己的局，查到与查不到一个样。
-- - 对话是整局生成好的：每一轮的台词、四个选项、提示、表达在建局时就全部写下，
--   玩家作答只改自己这一轮的一行。依次选了第几个选项记在 attempts_json 里。
-- - 选项和表达是整段 JSON：只整体读、整体写，不按其中的字段查询。
-- - 语音不存表：一段朗读的名字由“谁读的 + 读的这句话”算出来，文件在就是有。
-- - 不用外键，关联关系由应用层保证并用测试覆盖（设计文档 5.5）。
-- - 时间一律由数据库按 UTC 写入。计数和得分用有符号的整数：Rust 一侧统一用 i64。

CREATE TABLE `biz_practice_session` (
    `id`              BIGINT NOT NULL AUTO_INCREMENT,
    `public_id`       CHAR(36)     NOT NULL COMMENT '对外的编号（UUID），地址里用的是它',
    `user_id`         BIGINT       NOT NULL COMMENT '谁的这一局',
    `source`          VARCHAR(8)   NOT NULL COMMENT 'given：玩家指定了主题；random：随机',
    `topic`           VARCHAR(120) NOT NULL DEFAULT '' COMMENT '玩家输入的主题；随机时为空',
    `category`        VARCHAR(20)  NOT NULL COMMENT '类别，如 餐饮',
    `difficulty`      VARCHAR(2)   NOT NULL COMMENT 'A2 | B1 | B2 | C1',
    `title_zh`        VARCHAR(40)  NOT NULL COMMENT '场景标题',
    `title_en`        VARCHAR(80)  NOT NULL,
    `setting_en`      VARCHAR(600) NOT NULL COMMENT '场景设定（英文）',
    `other_name`      VARCHAR(40)  NOT NULL COMMENT '对方的名字',
    `other_role`      VARCHAR(80)  NOT NULL COMMENT '对方的角色',
    `other_gender`    VARCHAR(6)   NOT NULL COMMENT 'female | male，决定对方的声音',
    `other_look_en`   VARCHAR(240) NOT NULL COMMENT '对方的外貌（英文），两张插画照它画',
    `player_role`     VARCHAR(80)  NOT NULL COMMENT '玩家在场景里是谁',
    `goal_en`         VARCHAR(200) NOT NULL COMMENT '玩家在这局里要做成什么（英文）',
    `status`          VARCHAR(12)  NOT NULL DEFAULT 'active' COMMENT 'active | completed | abandoned',
    `total_turns`     INT          NOT NULL COMMENT '总轮数',
    `current_turn`    INT          NOT NULL DEFAULT 1 COMMENT '正在玩的轮次，从 1 数起',
    `score`           INT          NOT NULL DEFAULT 0,
    `first_try_turns` INT          NOT NULL DEFAULT 0 COMMENT '一次就选对的轮数',
    `hints_used`      INT          NOT NULL DEFAULT 0,
    `scene_image`     CHAR(64)     NULL COMMENT '场景图的文件名（内容哈希）；没有画出来时为空',
    `portrait_image`  CHAR(64)     NULL COMMENT '对方立绘的文件名；没有画出来时为空',
    `model`           VARCHAR(64)  NOT NULL COMMENT '写这局对话的模型；演示内容记 scripted',
    `prompt_version`  INT          NOT NULL,
    `generation_ms`   INT          NOT NULL,
    `input_tokens`    INT          NOT NULL,
    `output_tokens`   INT          NOT NULL,
    `retries`         TINYINT      NOT NULL COMMENT '模型写坏了、被要求重写的次数',
    `is_demo`         TINYINT(1)   NOT NULL DEFAULT 0 COMMENT '演示内容（没有配置模型时），不计入每日局数',
    `started_at`      DATETIME(3)  NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    `finished_at`     DATETIME(3)  NULL,
    PRIMARY KEY (`id`),
    UNIQUE KEY `uk_biz_practice_session_public_id` (`public_id`),
    KEY `idx_biz_practice_session_user` (`user_id`, `id`),
    CONSTRAINT `ck_biz_practice_session_source` CHECK (`source` IN ('given', 'random')),
    CONSTRAINT `ck_biz_practice_session_difficulty` CHECK (`difficulty` IN ('A2', 'B1', 'B2', 'C1')),
    CONSTRAINT `ck_biz_practice_session_gender` CHECK (`other_gender` IN ('female', 'male')),
    CONSTRAINT `ck_biz_practice_session_status` CHECK (`status` IN ('active', 'completed', 'abandoned')),
    CONSTRAINT `ck_biz_practice_session_turns` CHECK (`total_turns` > 0 AND `current_turn` >= 1)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_0900_ai_ci COMMENT = '情景对话的一局';

CREATE TABLE `biz_practice_turn` (
    `session_id`       BIGINT       NOT NULL,
    `turn_no`          INT          NOT NULL COMMENT '第几轮，从 1 数起',
    `other_line`       VARCHAR(300) NOT NULL COMMENT '对方说的（英文）',
    `other_line_zh`    VARCHAR(300) NOT NULL COMMENT '它的中文翻译',
    `options_json`     JSON         NOT NULL COMMENT '四个选项，顺序已打乱：[{text, correct, why}]',
    `hint`             VARCHAR(300) NOT NULL COMMENT '中文提示',
    `expressions_json` JSON         NOT NULL COMMENT '值得学的表达：[{text, meaning}]',
    `status`           VARCHAR(12)  NOT NULL DEFAULT 'pending' COMMENT 'pending | answered | revealed',
    `attempts_json`    JSON         NOT NULL DEFAULT (JSON_ARRAY()) COMMENT '玩家依次选了第几个选项，从 0 数起：[2, 0]',
    `solved_on_try`    TINYINT      NULL COMMENT '第几次选对的；没选对为空',
    `hint_used`        TINYINT(1)   NOT NULL DEFAULT 0,
    `points`           INT          NOT NULL DEFAULT 0 COMMENT '这一轮的得分',
    `updated_at`       DATETIME(3)  NOT NULL DEFAULT CURRENT_TIMESTAMP(3) ON UPDATE CURRENT_TIMESTAMP(3),
    PRIMARY KEY (`session_id`, `turn_no`),
    CONSTRAINT `ck_biz_practice_turn_status` CHECK (`status` IN ('pending', 'answered', 'revealed'))
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_0900_ai_ci COMMENT = '情景对话一局里的一轮';

-- “情景对话”的菜单：顶层，和“系统管理”并列。编号不写死，让表自己分配，
-- 这样管理员在这之前加过的权限不会被覆盖；程序只按权限码查找。
INSERT INTO `sys_permission`
    (`parent_id`, `name`, `code`, `kind`, `path`, `icon`, `sort_order`, `enabled`)
SELECT NULL, '情景对话', 'practice:dialogue:view', 'menu', '/practice', 'comment', 100, 1
WHERE NOT EXISTS (SELECT 1 FROM `sys_permission` WHERE `code` = 'practice:dialogue:view');

-- 每个自助注册的用户都是学习者：登录后就看得到这个菜单。
-- 超级管理员不逐条关联权限（它拥有全部权限）；内容管理员先不给。
INSERT INTO `sys_role_permission` (`role_id`, `permission_id`)
SELECT r.`id`, p.`id`
FROM `sys_role` r
JOIN `sys_permission` p ON p.`code` = 'practice:dialogue:view'
WHERE r.`code` = 'learner'
  AND NOT EXISTS (
      SELECT 1 FROM `sys_role_permission` existing
      WHERE existing.`role_id` = r.`id` AND existing.`permission_id` = p.`id`
  );

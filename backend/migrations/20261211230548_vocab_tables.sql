-- vocab tables
--
-- 单词学习的七张表（都以 biz_vocab_ 开头），外加“单词学习”这个菜单的四条权限，授予学习者。
--
-- 几个约定的理由：
-- - 词库（biz_vocab_word）所有人共用：导入的词（source = ecdict）和用户的词表带进来、词库里原本没有的词
--   （source = custom）都在这一张表里。lookup 是小写且唯一：自建词典的词靠它找到现成的那一个。
-- - 词典分两种：内置的（built_in_key 是 ECDICT 的标签，人人可见，不能改）和自建的（owner_user_id 是主人，
--   只有主人看得见）。一本词典恰好是其中一种，由检查约束保证。
-- - 删掉一本自建词典只是做上记号（deleted_at），不删行：学过的记录还在，统计里还能写出它的名字。
-- - 一个词在一个人这里只有一张卡片（biz_vocab_card），不管它是从哪本词典学的；到期日上建了索引，
--   每次打开学习页都要按它找到期复习。
-- - 一份任务（biz_vocab_task）的词单在生成时就定了，存在 new_ids_json / review_ids_json 里，之后只整体读。
--   进度、错误数、用时记在任务自己身上：done 是通过的词数（去重），new_done、review_done 是其中新词和复习各几个，
--   因为首页要把“新词 7 / 20”和“复习 3 / 12”分开显示。
-- - 一次练习记一行（biz_vocab_study）。attempt_id 是前端生成的 UUID，唯一：同一个请求重发不会重复计数。
-- - 每天的统计按“人 × 日期 × 词典”各一行（biz_vocab_daily）。这里的词典是当时正在学的那一本（任务属于哪本，
--   就记在哪本名下），统计量的是学习过程；“学过 / 总数”那个进度才按词算。
-- - 不用外键，关联关系由应用层保证并用测试覆盖。时刻一律由数据库按 UTC 写入；计数用有符号的整数，
--   Rust 一侧统一用 i64。日期列（task_date、due_date、stat_date）是日历日，由程序按服务器本地的时区算好再写入。
-- - 不在库里限制“一个人只有一本当前词典”：它要由程序在一个事务里换过来，这里只留普通列。

CREATE TABLE `biz_vocab_word` (
    `id`                      BIGINT       NOT NULL AUTO_INCREMENT,
    `headword`                VARCHAR(64)  NOT NULL COMMENT '显示的写法',
    `lookup`                  VARCHAR(64)  NOT NULL COMMENT '小写；自建词典的词靠它找到词库里现成的',
    `phonetic`                VARCHAR(64)  NOT NULL DEFAULT '' COMMENT '音标；没有就是空串',
    `meaning_json`            JSON         NOT NULL COMMENT '[{pos, zh}]；等模型补释义的词是空数组',
    `definition`              TEXT         NULL COMMENT '英文释义，可以很长',
    `frequency_rank`          INT          NULL COMMENT '词频排名（ECDICT 的 frq），越小越常用',
    `bnc_rank`                INT          NULL COMMENT '另一套词频排名（ECDICT 的 bnc）',
    `forms_json`              JSON         NULL COMMENT '[{kind, word}] 词形变化',
    `exam_tags`               VARCHAR(64)  NOT NULL DEFAULT '' COMMENT '空格分开的考试标签；词库里没有的词是空串',
    `source`                  VARCHAR(8)   NOT NULL COMMENT 'ecdict：导入的；custom：用户的词表带进来的',
    `sentence_en`             VARCHAR(300) NULL COMMENT '例句；还没有就是空',
    `sentence_zh`             VARCHAR(300) NULL COMMENT '例句的中文',
    `sentence_model`          VARCHAR(64)  NOT NULL DEFAULT '' COMMENT '写例句的模型',
    `sentence_prompt_version` INT          NULL COMMENT '写例句用的提示词是第几版',
    `detail_attempts`         TINYINT      NOT NULL DEFAULT 0 COMMENT '为这个词请模型补过几次（有上限）',
    `detail_error`            VARCHAR(255) NOT NULL DEFAULT '' COMMENT '最后一次为什么没补上',
    `created_at`              DATETIME(3)  NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    `updated_at`              DATETIME(3)  NOT NULL DEFAULT CURRENT_TIMESTAMP(3) ON UPDATE CURRENT_TIMESTAMP(3),
    PRIMARY KEY (`id`),
    UNIQUE KEY `uk_biz_vocab_word_lookup` (`lookup`),
    CONSTRAINT `ck_biz_vocab_word_source` CHECK (`source` IN ('ecdict', 'custom'))
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_0900_ai_ci COMMENT = '词库：一个词一行，所有人共用';

CREATE TABLE `biz_vocab_dictionary` (
    `id`            BIGINT       NOT NULL AUTO_INCREMENT,
    `public_id`     CHAR(36)     NOT NULL COMMENT '对外的编号（UUID），地址里用的是它',
    `name`          VARCHAR(40)  NOT NULL,
    `description`   VARCHAR(200) NOT NULL DEFAULT '',
    `category`      VARCHAR(20)  NOT NULL DEFAULT '' COMMENT '词库里的分组，如 大学',
    `built_in_key`  VARCHAR(16)  NULL COMMENT '内置词典对应 ECDICT 的标签；自建的为空',
    `owner_user_id` BIGINT       NULL COMMENT '自建词典的主人；内置的为空',
    `word_count`    INT          NOT NULL DEFAULT 0,
    `deleted_at`    DATETIME(3)  NULL COMMENT '被主人删掉的时刻；内置的永远为空',
    `created_at`    DATETIME(3)  NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    `updated_at`    DATETIME(3)  NOT NULL DEFAULT CURRENT_TIMESTAMP(3) ON UPDATE CURRENT_TIMESTAMP(3),
    PRIMARY KEY (`id`),
    UNIQUE KEY `uk_biz_vocab_dictionary_public_id` (`public_id`),
    UNIQUE KEY `uk_biz_vocab_dictionary_built_in_key` (`built_in_key`),
    KEY `idx_biz_vocab_dictionary_owner` (`owner_user_id`),
    CONSTRAINT `ck_biz_vocab_dictionary_kind` CHECK ((`built_in_key` IS NULL) <> (`owner_user_id` IS NULL)),
    CONSTRAINT `ck_biz_vocab_dictionary_count` CHECK (`word_count` >= 0)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_0900_ai_ci COMMENT = '词典：内置的九本和用户自建的';

CREATE TABLE `biz_vocab_dictionary_word` (
    `dictionary_id` BIGINT NOT NULL,
    `word_id`       BIGINT NOT NULL,
    `position`      INT    NOT NULL COMMENT '学习顺序，从 1 数起',
    PRIMARY KEY (`dictionary_id`, `position`),
    UNIQUE KEY `uk_biz_vocab_dictionary_word_word` (`dictionary_id`, `word_id`),
    CONSTRAINT `ck_biz_vocab_dictionary_word_position` CHECK (`position` >= 1)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_0900_ai_ci COMMENT = '词典里的词和它的顺序';

CREATE TABLE `biz_vocab_my_dictionary` (
    `id`            BIGINT      NOT NULL AUTO_INCREMENT,
    `user_id`       BIGINT      NOT NULL,
    `dictionary_id` BIGINT      NOT NULL,
    `per_day`       INT         NOT NULL COMMENT '每份任务学几个新词（页面上叫每日目标），1 到 100',
    `next_position` INT         NOT NULL DEFAULT 1 COMMENT '下一个要学的新词在词典里的位置',
    `is_current`    TINYINT(1)  NOT NULL DEFAULT 0 COMMENT '是不是当前词典；一个人只有一行是 1',
    `added_at`      DATETIME(3) NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    PRIMARY KEY (`id`),
    UNIQUE KEY `uk_biz_vocab_my_dictionary_one` (`user_id`, `dictionary_id`),
    CONSTRAINT `ck_biz_vocab_my_dictionary_per_day` CHECK (`per_day` BETWEEN 1 AND 100),
    CONSTRAINT `ck_biz_vocab_my_dictionary_position` CHECK (`next_position` >= 1)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_0900_ai_ci COMMENT = '我的词典：加入了哪些、每天学几个、学到哪里';

CREATE TABLE `biz_vocab_card` (
    `id`              BIGINT       NOT NULL AUTO_INCREMENT,
    `user_id`         BIGINT       NOT NULL,
    `word_id`         BIGINT       NOT NULL,
    `repetitions`     INT          NOT NULL DEFAULT 0 COMMENT '连对的次数',
    `easiness`        DECIMAL(4,2) NOT NULL DEFAULT 2.50 COMMENT '难易度 EF（SM-2），不低于 1.30',
    `interval_days`   INT          NOT NULL DEFAULT 0 COMMENT '上次算出的间隔（天）',
    `due_date`        DATE         NOT NULL COMMENT '到期日：到了这一天就该复习',
    `last_quality`    TINYINT      NULL COMMENT '最近一次的质量分，0 到 5',
    `lapses`          INT          NOT NULL DEFAULT 0 COMMENT '没通过的次数',
    `total_wrong`     INT          NOT NULL DEFAULT 0 COMMENT '敲错的次数之和',
    `studied_count`   INT          NOT NULL DEFAULT 0 COMMENT '练过几次',
    `last_studied_at` DATETIME(3)  NULL,
    `created_at`      DATETIME(3)  NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    PRIMARY KEY (`id`),
    UNIQUE KEY `uk_biz_vocab_card_word` (`user_id`, `word_id`),
    KEY `idx_biz_vocab_card_due` (`user_id`, `due_date`),
    CONSTRAINT `ck_biz_vocab_card_easiness` CHECK (`easiness` >= 1.30),
    CONSTRAINT `ck_biz_vocab_card_quality` CHECK (`last_quality` BETWEEN 0 AND 5),
    CONSTRAINT `ck_biz_vocab_card_counts` CHECK (`repetitions` >= 0 AND `interval_days` >= 0)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_0900_ai_ci COMMENT = '卡片：一个人的一个单词的复习进度';

CREATE TABLE `biz_vocab_task` (
    `id`              BIGINT      NOT NULL AUTO_INCREMENT,
    `public_id`       CHAR(36)    NOT NULL COMMENT '对外的编号（UUID），地址里用的是它',
    `user_id`         BIGINT      NOT NULL,
    `dictionary_id`   BIGINT      NOT NULL COMMENT '生成它时的当前词典',
    `task_date`       DATE        NOT NULL COMMENT '哪一天的任务（服务器本地时区的日历日）',
    `seq`             INT         NOT NULL COMMENT '这本词典当天的第几份，从 1 数起',
    `new_ids_json`    JSON        NOT NULL COMMENT '新词的编号，按学的顺序',
    `review_ids_json` JSON        NOT NULL COMMENT '到期复习的词的编号，当前词典的在前',
    `new_total`       INT         NOT NULL,
    `review_total`    INT         NOT NULL,
    `done`            INT         NOT NULL DEFAULT 0 COMMENT '通过的词数（去重）',
    `new_done`        INT         NOT NULL DEFAULT 0 COMMENT '其中新词几个',
    `review_done`     INT         NOT NULL DEFAULT 0 COMMENT '其中复习几个',
    `wrong`           INT         NOT NULL DEFAULT 0 COMMENT '敲错的次数之和；“不认识”一次记 3',
    `study_ms`        BIGINT      NOT NULL DEFAULT 0 COMMENT '用时（毫秒）',
    `finished_at`     DATETIME(3) NULL COMMENT '每个词都有了一次结果的时刻',
    `created_at`      DATETIME(3) NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    `updated_at`      DATETIME(3) NOT NULL DEFAULT CURRENT_TIMESTAMP(3) ON UPDATE CURRENT_TIMESTAMP(3),
    PRIMARY KEY (`id`),
    UNIQUE KEY `uk_biz_vocab_task_public_id` (`public_id`),
    UNIQUE KEY `uk_biz_vocab_task_seq` (`user_id`, `dictionary_id`, `task_date`, `seq`),
    CONSTRAINT `ck_biz_vocab_task_seq` CHECK (`seq` >= 1),
    CONSTRAINT `ck_biz_vocab_task_totals` CHECK (`new_total` >= 0 AND `review_total` >= 0),
    CONSTRAINT `ck_biz_vocab_task_progress` CHECK (`done` >= 0 AND `new_done` >= 0 AND `review_done` >= 0
        AND `wrong` >= 0 AND `study_ms` >= 0)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_0900_ai_ci COMMENT = '一份单词任务（学习页上的一组）';

CREATE TABLE `biz_vocab_study` (
    `id`          BIGINT      NOT NULL AUTO_INCREMENT,
    `attempt_id`  CHAR(36)    NOT NULL COMMENT '前端生成的 UUID：同一个请求重发不会重复计数',
    `task_id`     BIGINT      NOT NULL,
    `user_id`     BIGINT      NOT NULL,
    `word_id`     BIGINT      NOT NULL,
    `kind`        VARCHAR(8)  NOT NULL COMMENT 'new：新词；review：复习；relearn：这一组里再练一遍',
    `wrong_count` SMALLINT    NOT NULL COMMENT '这一次敲错几次',
    `quality`     TINYINT     NOT NULL COMMENT '质量分，0 到 5（SM-2）',
    `passed`      TINYINT(1)  NOT NULL COMMENT '这一次算不算通过（质量分不低于 3）',
    `ms_spent`    INT         NOT NULL COMMENT '这个词从出现到有结果的时长（毫秒），服务器上封顶',
    `created_at`  DATETIME(3) NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    PRIMARY KEY (`id`),
    UNIQUE KEY `uk_biz_vocab_study_attempt` (`attempt_id`),
    KEY `idx_biz_vocab_study_task_word` (`task_id`, `word_id`),
    CONSTRAINT `ck_biz_vocab_study_kind` CHECK (`kind` IN ('new', 'review', 'relearn')),
    CONSTRAINT `ck_biz_vocab_study_quality` CHECK (`quality` BETWEEN 0 AND 5),
    CONSTRAINT `ck_biz_vocab_study_wrong` CHECK (`wrong_count` >= 0),
    CONSTRAINT `ck_biz_vocab_study_ms` CHECK (`ms_spent` >= 0)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_0900_ai_ci COMMENT = '一次练习的记录：一个词练一次记一行';

CREATE TABLE `biz_vocab_daily` (
    `user_id`          BIGINT      NOT NULL,
    `stat_date`        DATE        NOT NULL COMMENT '哪一天（服务器本地时区的日历日）',
    `dictionary_id`    BIGINT      NOT NULL COMMENT '当时正在学的词典：任务属于哪本，就记在哪本名下',
    `study_ms`         BIGINT      NOT NULL DEFAULT 0 COMMENT '用时（毫秒）',
    `words_done`       INT         NOT NULL DEFAULT 0 COMMENT '通过的词数',
    `new_count`        INT         NOT NULL DEFAULT 0 COMMENT '其中新学的',
    `review_count`     INT         NOT NULL DEFAULT 0 COMMENT '其中复习的',
    `wrong_count`      INT         NOT NULL DEFAULT 0 COMMENT '敲错的次数之和',
    `first_studied_at` DATETIME(3) NOT NULL COMMENT '这一天第一次学是在什么时候',
    `last_studied_at`  DATETIME(3) NOT NULL COMMENT '最近一次学是在什么时候',
    PRIMARY KEY (`user_id`, `stat_date`, `dictionary_id`),
    CONSTRAINT `ck_biz_vocab_daily_counts` CHECK (`study_ms` >= 0 AND `words_done` >= 0 AND `new_count` >= 0
        AND `review_count` >= 0 AND `wrong_count` >= 0)
) ENGINE = InnoDB DEFAULT CHARSET = utf8mb4 COLLATE = utf8mb4_0900_ai_ci COMMENT = '每天的统计：人 × 日期 × 词典各一行';

-- “单词学习”的菜单：顶层，和“情景对话”并列。编号不写死，让表自己分配，这样管理员在这之前加过的权限
-- 不会被覆盖；程序只按权限码查找。情景对话排在 100，这里 200，系统管理 900。
INSERT INTO `sys_permission`
    (`parent_id`, `name`, `code`, `kind`, `path`, `icon`, `sort_order`, `enabled`)
SELECT NULL, '单词学习', 'vocab:study:view', 'menu', '/vocab', 'book', 200, 1
WHERE NOT EXISTS (SELECT 1 FROM `sys_permission` WHERE `code` = 'vocab:study:view');

-- 它下面的两页和新建、删除自建词典的按钮。学习页 /vocab/study 不进菜单（从首页进），由 vocab:study:view 守卫。
INSERT INTO `sys_permission`
    (`parent_id`, `name`, `code`, `kind`, `path`, `icon`, `sort_order`, `enabled`)
SELECT p.`id`, '词典库', 'vocab:dictionary:view', 'menu', '/vocab/dictionaries', 'list', 10, 1
FROM `sys_permission` p
WHERE p.`code` = 'vocab:study:view'
  AND NOT EXISTS (SELECT 1 FROM `sys_permission` WHERE `code` = 'vocab:dictionary:view');

INSERT INTO `sys_permission`
    (`parent_id`, `name`, `code`, `kind`, `path`, `icon`, `sort_order`, `enabled`)
SELECT p.`id`, '新建和删除词典', 'vocab:dictionary:manage', 'button', '', '', 11, 1
FROM `sys_permission` p
WHERE p.`code` = 'vocab:study:view'
  AND NOT EXISTS (SELECT 1 FROM `sys_permission` WHERE `code` = 'vocab:dictionary:manage');

INSERT INTO `sys_permission`
    (`parent_id`, `name`, `code`, `kind`, `path`, `icon`, `sort_order`, `enabled`)
SELECT p.`id`, '学习统计', 'vocab:stats:view', 'menu', '/vocab/stats', 'chart', 20, 1
FROM `sys_permission` p
WHERE p.`code` = 'vocab:study:view'
  AND NOT EXISTS (SELECT 1 FROM `sys_permission` WHERE `code` = 'vocab:stats:view');

-- 每个自助注册的用户都是学习者：登录后就看得到这个菜单。超级管理员不逐条关联权限；内容管理员先不给。
INSERT INTO `sys_role_permission` (`role_id`, `permission_id`)
SELECT r.`id`, p.`id`
FROM `sys_role` r
JOIN `sys_permission` p ON p.`code` IN ('vocab:study:view', 'vocab:dictionary:view', 'vocab:dictionary:manage', 'vocab:stats:view')
WHERE r.`code` = 'learner'
  AND NOT EXISTS (
      SELECT 1 FROM `sys_role_permission` existing
      WHERE existing.`role_id` = r.`id` AND existing.`permission_id` = p.`id`
  );

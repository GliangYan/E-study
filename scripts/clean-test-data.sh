#!/usr/bin/env bash
# Empty the data tables of the test database `estudy_test` (127.0.0.1:3307).
#
# Usage:
#   scripts/clean-test-data.sh
#
# A test that fails half-way cannot clean up after itself, and what it leaves
# behind can matter: a user it never removed may still hold a role, and a
# rule about "the only super administrator" stops being testable.
#
# - Removed: users, who holds which role, both logs, practice sessions with
#   their turns, the pool of words with the dictionaries and everything kept
#   about studying them, and roles that are not built in (tests make their
#   own, and the seed has only the three).
# - Kept: the built-in roles and every permission, which are the seed.
# - The business database `estudy` is never touched.
# - Do not run it while the test suite is running: it would pull the data out
#   from under the tests.
set -euo pipefail

source "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

TEST_DATABASE=estudy_test
ADMIN_CNF="$REPO_ROOT/infra/local/.runtime/mysql-admin.cnf"
MYSQL="$(dotenv_get ESTUDY_MYSQL_BASEDIR)/bin/mysql"

# sql <mysql arguments...>: run the client as the instance administrator.
sql() { "$MYSQL" --defaults-extra-file="$ADMIN_CNF" "$@"; }

[ -f "$ADMIN_CNF" ] || die "找不到 MySQL 管理员配置：先运行 make infra-up。"

step "清空 ${TEST_DATABASE} 的数据表"
# The database is named here once and passed as an argument, never spelled
# inside the SQL: there is no way for this to reach another database.
sql "$TEST_DATABASE" --table --execute="
    SELECT '之前' AS 阶段,
           (SELECT COUNT(*) FROM sys_user) AS 用户,
           (SELECT COUNT(*) FROM sys_user_role) AS 用户角色,
           (SELECT COUNT(*) FROM sys_role WHERE is_builtin = 0) AS 自定义角色,
           (SELECT COUNT(*) FROM biz_practice_session) AS 练习局,
           (SELECT COUNT(*) FROM biz_vocab_word) AS 词;

    DELETE FROM sys_operation_log;
    DELETE FROM sys_login_log;
    DELETE FROM sys_user_role;
    DELETE FROM sys_user;

    -- 没有外键：先删一轮一轮的，再删一局一局的。
    DELETE FROM biz_practice_turn;
    DELETE FROM biz_practice_session;

    -- 词库、词典和学单词的记录也清空：测试自己造词，留下一本词典会让后面
    -- 读词典库的测试多看到一本。
    DELETE FROM biz_vocab_dictionary_word;
    DELETE FROM biz_vocab_study;
    DELETE FROM biz_vocab_daily;
    DELETE FROM biz_vocab_task;
    DELETE FROM biz_vocab_card;
    DELETE FROM biz_vocab_my_dictionary;
    DELETE FROM biz_vocab_dictionary;
    DELETE FROM biz_vocab_word;

    DELETE FROM sys_role_permission
     WHERE role_id IN (SELECT id FROM (
         SELECT id FROM sys_role WHERE is_builtin = 0) AS not_builtin);
    DELETE FROM sys_role WHERE is_builtin = 0;

    SELECT '之后' AS 阶段,
           (SELECT COUNT(*) FROM sys_user) AS 用户,
           (SELECT COUNT(*) FROM sys_user_role) AS 用户角色,
           (SELECT COUNT(*) FROM sys_role WHERE is_builtin = 0) AS 自定义角色,
           (SELECT COUNT(*) FROM biz_practice_session) AS 练习局,
           (SELECT COUNT(*) FROM biz_vocab_word) AS 词;
"

info "测试库的数据表已清空。内置角色和全部权限没有动，业务库 estudy 没有碰。"

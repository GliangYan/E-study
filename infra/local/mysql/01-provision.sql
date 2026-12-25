-- E study —— 项目自有 MySQL 实例里的库和账号。
-- 由 infra/local/ctl.sh 渲染后执行：密码来自 .env，仓库里不保存任何明文密码。
-- 可以重复执行。

-- -------------------------------------------------------------------------------
-- 库：estudy 是业务库；estudy_test 供自动化测试使用；estudy_sandbox 供测试随意建表、删表。
-- （estudy_backupcheck 不在这里建：它由 scripts/backup-db.sh 按需创建，只用来验证备份。）
-- -------------------------------------------------------------------------------
CREATE DATABASE IF NOT EXISTS `estudy` CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci;
CREATE DATABASE IF NOT EXISTS `estudy_test` CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci;
CREATE DATABASE IF NOT EXISTS `estudy_sandbox` CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci;

-- -------------------------------------------------------------------------------
-- 管理员：密码与 .env 保持一致。
-- -------------------------------------------------------------------------------
ALTER USER 'root'@'localhost' IDENTIFIED BY '{{ESTUDY_MYSQL_ROOT_PASSWORD}}';

-- -------------------------------------------------------------------------------
-- estudy_app：Rust 后端的运行账号。只能读写数据，不能改表结构。
-- 账号同时授予 localhost 与 127.0.0.1 两种来源，TCP 连接不依赖主机名解析。
-- -------------------------------------------------------------------------------
CREATE USER IF NOT EXISTS 'estudy_app'@'localhost' IDENTIFIED BY '{{ESTUDY_DATABASE__PASSWORD}}';
CREATE USER IF NOT EXISTS 'estudy_app'@'127.0.0.1' IDENTIFIED BY '{{ESTUDY_DATABASE__PASSWORD}}';
ALTER USER 'estudy_app'@'localhost' IDENTIFIED BY '{{ESTUDY_DATABASE__PASSWORD}}';
ALTER USER 'estudy_app'@'127.0.0.1' IDENTIFIED BY '{{ESTUDY_DATABASE__PASSWORD}}';
GRANT SELECT, INSERT, UPDATE, DELETE ON `estudy`.* TO 'estudy_app'@'localhost';
GRANT SELECT, INSERT, UPDATE, DELETE ON `estudy`.* TO 'estudy_app'@'127.0.0.1';
GRANT SELECT, INSERT, UPDATE, DELETE ON `estudy_test`.* TO 'estudy_app'@'localhost';
GRANT SELECT, INSERT, UPDATE, DELETE ON `estudy_test`.* TO 'estudy_app'@'127.0.0.1';

-- -------------------------------------------------------------------------------
-- estudy_ddl：只给 `make migrate` 使用。能改表结构，不参与日常运行。
-- -------------------------------------------------------------------------------
CREATE USER IF NOT EXISTS 'estudy_ddl'@'localhost' IDENTIFIED BY '{{ESTUDY_MIGRATION__PASSWORD}}';
CREATE USER IF NOT EXISTS 'estudy_ddl'@'127.0.0.1' IDENTIFIED BY '{{ESTUDY_MIGRATION__PASSWORD}}';
ALTER USER 'estudy_ddl'@'localhost' IDENTIFIED BY '{{ESTUDY_MIGRATION__PASSWORD}}';
ALTER USER 'estudy_ddl'@'127.0.0.1' IDENTIFIED BY '{{ESTUDY_MIGRATION__PASSWORD}}';
GRANT SELECT, INSERT, UPDATE, DELETE, CREATE, ALTER, DROP, INDEX, REFERENCES, CREATE TEMPORARY TABLES, LOCK TABLES
    ON `estudy`.* TO 'estudy_ddl'@'localhost';
GRANT SELECT, INSERT, UPDATE, DELETE, CREATE, ALTER, DROP, INDEX, REFERENCES, CREATE TEMPORARY TABLES, LOCK TABLES
    ON `estudy`.* TO 'estudy_ddl'@'127.0.0.1';
GRANT SELECT, INSERT, UPDATE, DELETE, CREATE, ALTER, DROP, INDEX, REFERENCES, CREATE TEMPORARY TABLES, LOCK TABLES
    ON `estudy_test`.* TO 'estudy_ddl'@'localhost';
GRANT SELECT, INSERT, UPDATE, DELETE, CREATE, ALTER, DROP, INDEX, REFERENCES, CREATE TEMPORARY TABLES, LOCK TABLES
    ON `estudy_test`.* TO 'estudy_ddl'@'127.0.0.1';
GRANT ALL PRIVILEGES ON `estudy_sandbox`.* TO 'estudy_ddl'@'localhost';
GRANT ALL PRIVILEGES ON `estudy_sandbox`.* TO 'estudy_ddl'@'127.0.0.1';

FLUSH PRIVILEGES;

-- 独立保存情景听力的剧本快照、作答进度和结算。最高分行同时串行化同级奖励。
CREATE TABLE biz_listening_session (
    id CHAR(36) PRIMARY KEY,
    user_id BIGINT NOT NULL,
    snapshot JSON NOT NULL,
    progress JSON NOT NULL,
    summary_json JSON NOT NULL,
    updated_at DATETIME(3) NOT NULL DEFAULT CURRENT_TIMESTAMP(3) ON UPDATE CURRENT_TIMESTAMP(3),
    KEY idx_listening_user (user_id, updated_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE biz_listening_best (
    user_id BIGINT NOT NULL,
    scene VARCHAR(64) NOT NULL,
    difficulty VARCHAR(32) NOT NULL,
    points BIGINT NOT NULL DEFAULT 0,
    accuracy INT NOT NULL DEFAULT 0,
    PRIMARY KEY (user_id, scene, difficulty)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

INSERT INTO sys_permission (parent_id,name,code,kind,path,icon,sort_order,enabled)
VALUES (NULL,'情景听力','practice:listening:view','menu','/listening','sound',101,1);
INSERT INTO sys_role_permission (role_id,permission_id)
SELECT r.id,p.id FROM sys_role r JOIN sys_permission p ON p.code='practice:listening:view'
WHERE r.code='learner';

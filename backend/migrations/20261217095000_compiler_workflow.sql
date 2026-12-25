-- The graph is a cursor. The immutable ledger of attempts stays in MySQL.
CREATE TABLE biz_compiler_flow (
 session_id CHAR(36) PRIMARY KEY,
 user_id BIGINT NOT NULL,
 thread_id CHAR(36) NOT NULL UNIQUE,
 settings JSON NOT NULL,
 parent_session CHAR(36),
 parent_attempt CHAR(36),
 status VARCHAR(32) NOT NULL DEFAULT 'running',
 head JSON NULL,
 pending JSON NULL,
 lease CHAR(36) NULL,
 expires_at DATETIME(3) NULL,
 events JSON NOT NULL,
 created_at DATETIME(3) NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
 updated_at DATETIME(3) NOT NULL DEFAULT CURRENT_TIMESTAMP(3) ON UPDATE CURRENT_TIMESTAMP(3),
 INDEX ix_flow_user(user_id,updated_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
CREATE TABLE biz_compiler_action (
 session_id CHAR(36) NOT NULL,
 request_id CHAR(36) NOT NULL,
 action VARCHAR(24) NOT NULL,
 before_checkpoint CHAR(64),
 interrupt_id CHAR(64),
 outcome VARCHAR(24),
 exercise_id CHAR(36),
 created_at DATETIME(3) NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
 PRIMARY KEY(session_id,request_id),
 UNIQUE KEY uk_consumed(session_id,interrupt_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
ALTER TABLE biz_compiler_usage ADD COLUMN session_id CHAR(36) NULL, ADD INDEX ix_flow_tokens(user_id, session_id);
ALTER TABLE biz_compiler_task ADD COLUMN outcome VARCHAR(24) NOT NULL DEFAULT 'unfinished';


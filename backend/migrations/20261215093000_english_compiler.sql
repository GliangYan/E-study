-- Immutable tasks may be shared for built-in books. All progress and submitted text are private.
CREATE TABLE biz_compiler_exercise (
    id CHAR(36) PRIMARY KEY,
    word_id BIGINT NOT NULL,
    spec VARCHAR(100) NOT NULL,
    content JSON NOT NULL,
    created_at DATETIME(3) NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_compiler_pool (spec, word_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE biz_compiler_session (
    id CHAR(36) PRIMARY KEY,
    user_id BIGINT NOT NULL,
    settings JSON NOT NULL,
    created_at DATETIME(3) NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_compiler_history (user_id, id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE biz_compiler_task (
    session_id CHAR(36) NOT NULL,
    exercise_id CHAR(36) NOT NULL,
    position INT NOT NULL,
    hints INT NOT NULL DEFAULT 0,
    revealed BOOLEAN NOT NULL DEFAULT FALSE,
    attempts INT NOT NULL DEFAULT 0,
    first_pass BOOLEAN NULL,
    completed_at DATETIME(3) NULL,
    PRIMARY KEY (session_id, exercise_id),
    KEY ix_compiler_seen (exercise_id, session_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE biz_compiler_attempt (
    id CHAR(36) PRIMARY KEY,
    user_id BIGINT NOT NULL,
    session_id CHAR(36) NOT NULL,
    exercise_id CHAR(36) NOT NULL,
    answer TEXT NOT NULL,
    result JSON NOT NULL,
    cache_key CHAR(64) NOT NULL,
    created_at DATETIME(3) NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_compiler_attempt (user_id, session_id, exercise_id, id),
    KEY ix_compiler_cache (user_id, cache_key)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE biz_compiler_usage (
    id BIGINT AUTO_INCREMENT PRIMARY KEY,
    user_id BIGINT NOT NULL,
    operation VARCHAR(16) NOT NULL,
    meta JSON NOT NULL,
    created_at DATETIME(3) NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
    KEY ix_compiler_usage (user_id, created_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

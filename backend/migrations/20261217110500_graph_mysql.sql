-- Final schema of langgraph-checkpoint-mysql 3.0.0, migrations 0 through 21.
-- Owned by the migration user. The application user never executes setup() / DDL.
CREATE TABLE checkpoint_migrations (v INTEGER PRIMARY KEY) ENGINE=InnoDB;
CREATE TABLE checkpoints (
 thread_id VARCHAR(150) NOT NULL, checkpoint_ns VARCHAR(2000) NOT NULL DEFAULT '',
 checkpoint_ns_hash BINARY(16) NOT NULL, checkpoint_id VARCHAR(150) NOT NULL,
 parent_checkpoint_id VARCHAR(150), type VARCHAR(150),
 checkpoint JSON NOT NULL, metadata JSON NOT NULL DEFAULT ('{}'),
 PRIMARY KEY(thread_id,checkpoint_ns_hash,checkpoint_id),
 KEY checkpoints_checkpoint_id_idx(checkpoint_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin;
CREATE TABLE checkpoint_blobs (
 thread_id VARCHAR(150) NOT NULL, checkpoint_ns VARCHAR(2000) NOT NULL DEFAULT '',
 checkpoint_ns_hash BINARY(16) NOT NULL, channel VARCHAR(150) NOT NULL,
 version VARCHAR(150) NOT NULL, type VARCHAR(150) NOT NULL, `blob` LONGBLOB,
 PRIMARY KEY(thread_id,checkpoint_ns_hash,channel,version)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin;
CREATE TABLE checkpoint_writes (
 thread_id VARCHAR(150) NOT NULL, checkpoint_ns VARCHAR(2000) NOT NULL DEFAULT '',
 checkpoint_ns_hash BINARY(16) NOT NULL, checkpoint_id VARCHAR(150) NOT NULL,
 task_id VARCHAR(150) NOT NULL, idx INTEGER NOT NULL, channel VARCHAR(150) NOT NULL,
 type VARCHAR(150), `blob` LONGBLOB NOT NULL, task_path VARCHAR(2000) NOT NULL DEFAULT '',
 PRIMARY KEY(thread_id,checkpoint_ns_hash,checkpoint_id,task_id,idx)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin;
INSERT INTO checkpoint_migrations(v) VALUES (0),(1),(2),(3),(4),(5),(6),(7),(8),(9),(10),(11),(12),(13),(14),(15),(16),(17),(18),(19),(20),(21);

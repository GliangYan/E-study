-- Running totals, not extra spelling attempts. Closing a task reconciles the credited duration.
CREATE TABLE biz_vocab_elapsed (
 task_id BIGINT NOT NULL,
 word_id BIGINT NOT NULL,
 ms_spent INT NOT NULL,
 PRIMARY KEY(task_id,word_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

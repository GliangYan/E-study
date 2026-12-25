-- Run offline. Preview by default. In this same connection, set
-- @compiler_apply=1 to prune terminal checkpoints. Set @compiler_deleted_user
-- as well to erase compiler records of ONE already-deleted account.
SET @cutoff = DATE_SUB(NOW(3), INTERVAL 90 DAY);
SET @apply = COALESCE(@compiler_apply, 0) = 1;
START TRANSACTION;
SET @uid = (SELECT id FROM sys_user WHERE id = @compiler_deleted_user AND status='deleted' FOR UPDATE);
SELECT @apply AS apply_changes, @uid AS deleted_user,
  COUNT(*) AS expired_flows FROM biz_compiler_flow f
  WHERE f.status IN ('completed','cancelled') AND f.updated_at < @cutoff;
-- A pending fork can still need its parent's exact historical checkpoint.
DELETE cp FROM checkpoint_writes cp
  JOIN biz_compiler_flow f ON cp.thread_id=f.thread_id COLLATE utf8mb4_bin
  LEFT JOIN biz_compiler_flow child ON child.parent_session=f.session_id AND child.pending IS NOT NULL
  LEFT JOIN biz_compiler_session s ON s.id=f.session_id
  WHERE @apply AND (f.user_id=@uid OR (child.session_id IS NULL AND f.updated_at < @cutoff AND
    (f.status IN ('completed','cancelled') OR (s.id IS NULL AND f.status='failed'))));
DELETE cp FROM checkpoint_blobs cp
  JOIN biz_compiler_flow f ON cp.thread_id=f.thread_id COLLATE utf8mb4_bin
  LEFT JOIN biz_compiler_flow child ON child.parent_session=f.session_id AND child.pending IS NOT NULL
  LEFT JOIN biz_compiler_session s ON s.id=f.session_id
  WHERE @apply AND (f.user_id=@uid OR (child.session_id IS NULL AND f.updated_at < @cutoff AND
    (f.status IN ('completed','cancelled') OR (s.id IS NULL AND f.status='failed'))));
DELETE cp FROM checkpoints cp
  JOIN biz_compiler_flow f ON cp.thread_id=f.thread_id COLLATE utf8mb4_bin
  LEFT JOIN biz_compiler_flow child ON child.parent_session=f.session_id AND child.pending IS NOT NULL
  LEFT JOIN biz_compiler_session s ON s.id=f.session_id
  WHERE @apply AND (f.user_id=@uid OR (child.session_id IS NULL AND f.updated_at < @cutoff AND
    (f.status IN ('completed','cancelled') OR (s.id IS NULL AND f.status='failed'))));
-- Completed records remain readable. Retrying uses the original exercise.
UPDATE biz_compiler_action a JOIN biz_compiler_flow f ON a.session_id=f.session_id
  LEFT JOIN biz_compiler_flow child ON child.parent_session=f.session_id AND child.pending IS NOT NULL
  SET a.before_checkpoint=NULL
  WHERE @apply AND child.session_id IS NULL AND f.updated_at < @cutoff AND f.status IN ('completed','cancelled');
DELETE a FROM biz_compiler_action a JOIN biz_compiler_flow f ON f.session_id=a.session_id
  WHERE @apply AND f.user_id=@uid;
DELETE f FROM biz_compiler_flow f LEFT JOIN biz_compiler_session s ON s.id=f.session_id
  WHERE @apply AND (f.user_id=@uid OR (s.id IS NULL AND f.status='failed' AND f.updated_at < @cutoff));
DELETE t FROM biz_compiler_task t JOIN biz_compiler_session s ON s.id=t.session_id
  WHERE @apply AND s.user_id=@uid;
DELETE FROM biz_compiler_attempt WHERE @apply AND user_id=@uid;
DELETE FROM biz_compiler_usage WHERE @apply AND user_id=@uid;
DELETE FROM biz_compiler_session WHERE @apply AND user_id=@uid;
DELETE FROM biz_compiler_exercise WHERE @apply AND spec=CONCAT('private:',@uid);
COMMIT;
SET @compiler_apply=NULL, @compiler_deleted_user=NULL, @uid=NULL;

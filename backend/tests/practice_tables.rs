//! The tables a dialogue session is kept in, and the menu that leads to it.
//!
//! The built-in migrations are run on `estudy_sandbox`, so this file always
//! sees the schema this binary was compiled with.

#[allow(dead_code)]
mod common;

use common::{SANDBOX_LOCK, migrate_sandbox, reset_sandbox, sandbox_pool};
use estudy_backend::permission::seed;
use sqlx::MySqlPool;

/// The sandbox, emptied and brought to the current schema.
async fn migrated() -> MySqlPool {
    let pool = sandbox_pool().await;
    reset_sandbox(&pool).await;
    migrate_sandbox(&pool).await;
    pool
}

/// A session with everything a started one has.
async fn start_a_session(pool: &MySqlPool, public_id: &str) -> Result<i64, sqlx::Error> {
    sqlx::query(
        "INSERT INTO `biz_practice_session`
            (`public_id`, `user_id`, `source`, `topic`, `category`, `difficulty`,
             `title_zh`, `title_en`, `setting_en`, `other_name`, `other_role`, `other_gender`,
             `other_look_en`, `player_role`, `goal_en`, `status`, `total_turns`, `current_turn`,
             `score`, `first_try_turns`, `hints_used`, `scene_image`, `portrait_image`,
             `model`, `prompt_version`, `generation_ms`, `input_tokens`, `output_tokens`, `retries`, `is_demo`)
         VALUES (?, 7, 'given', '餐厅点餐', '餐饮', 'B1',
                 '餐厅点餐', 'Ordering at a Restaurant', 'A small Italian restaurant.', 'Daniel', 'a waiter', 'male',
                 'A man in his thirties with a beard.', 'a customer', 'Order a meal.', 'active', 4, 1,
                 0, 0, 0, NULL, NULL,
                 'qwen3.7-flash', 1, 4200, 900, 1500, 0, 0)",
    )
    .bind(public_id)
    .execute(pool)
    .await
    .map(|kept| i64::try_from(kept.last_insert_id()).expect("an auto-increment id fits in i64"))
}

async fn add_a_turn(
    pool: &MySqlPool,
    session_id: i64,
    turn_no: i32,
) -> Result<sqlx::mysql::MySqlQueryResult, sqlx::Error> {
    sqlx::query(
        "INSERT INTO `biz_practice_turn`
            (`session_id`, `turn_no`, `other_line`, `other_line_zh`, `options_json`, `hint`, `expressions_json`)
         VALUES (?, ?, 'Good evening!', '晚上好！',
                 '[{\"text\": \"Good evening.\", \"correct\": true, \"why\": \"礼貌的回应\"}, {\"text\": \"Bye.\", \"correct\": false, \"why\": \"答非所问\"}]',
                 '对方在跟你打招呼。', '[{\"text\": \"Good evening\", \"meaning\": \"晚上好\"}]')",
    )
    .bind(session_id)
    .bind(turn_no)
    .execute(pool)
    .await
}

#[tokio::test]
async fn a_session_is_kept_with_its_turns() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = migrated().await;

    let session = start_a_session(&pool, "0192b6c0-7c3f-7cc8-9f0f-3d6f4b2c9a11")
        .await
        .expect("start a session");
    add_a_turn(&pool, session, 1).await.expect("the first turn");
    add_a_turn(&pool, session, 2)
        .await
        .expect("the second turn");

    // A JSON column is read as JSON, never as text: the database keeps it parsed.
    let turns: Vec<(i32, String, serde_json::Value, Option<i8>, i8, i32)> = sqlx::query_as(
        "SELECT `turn_no`, `status`, `attempts_json`, `solved_on_try`, `hint_used`, `points`
         FROM `biz_practice_turn` WHERE `session_id` = ? ORDER BY `turn_no`",
    )
    .bind(session)
    .fetch_all(&pool)
    .await
    .expect("the turns");
    assert_eq!(turns.len(), 2);
    assert_eq!(
        turns[0],
        (1, "pending".to_owned(), serde_json::json!([]), None, 0, 0)
    );
    let options: serde_json::Value = sqlx::query_scalar(
        "SELECT `options_json` FROM `biz_practice_turn` WHERE `session_id` = ? AND `turn_no` = 1",
    )
    .bind(session)
    .fetch_one(&pool)
    .await
    .expect("the options as JSON");
    assert_eq!(options[0]["text"], "Good evening.");
    assert_eq!(options[1]["correct"], false);
}

#[tokio::test]
async fn what_breaks_the_rules_is_refused_by_the_database() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = migrated().await;
    let session = start_a_session(&pool, "0192b6c0-7c3f-7cc8-9f0f-3d6f4b2c9a12")
        .await
        .expect("start a session");

    for (statement, value) in [
        (
            "UPDATE `biz_practice_session` SET `status` = 'paused' WHERE `id` = ?",
            "status",
        ),
        (
            "UPDATE `biz_practice_session` SET `difficulty` = 'X9' WHERE `id` = ?",
            "difficulty",
        ),
        (
            "UPDATE `biz_practice_session` SET `other_gender` = 'unknown' WHERE `id` = ?",
            "gender",
        ),
        (
            "UPDATE `biz_practice_session` SET `source` = 'guessed' WHERE `id` = ?",
            "source",
        ),
    ] {
        let refused = sqlx::query(statement).bind(session).execute(&pool).await;
        assert!(refused.is_err(), "{value} outside its rule was accepted");
    }
    add_a_turn(&pool, session, 1).await.expect("a turn");
    let refused =
        sqlx::query("UPDATE `biz_practice_turn` SET `status` = 'skipped' WHERE `session_id` = ?")
            .bind(session)
            .execute(&pool)
            .await;
    assert!(
        refused.is_err(),
        "a turn's status outside its rule was accepted"
    );
}

#[tokio::test]
async fn a_turn_number_is_used_once_in_a_session() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = migrated().await;
    let session = start_a_session(&pool, "0192b6c0-7c3f-7cc8-9f0f-3d6f4b2c9a13")
        .await
        .expect("start a session");

    add_a_turn(&pool, session, 1).await.expect("the first turn");
    assert!(
        add_a_turn(&pool, session, 1).await.is_err(),
        "the same turn twice"
    );
}

#[tokio::test]
async fn an_address_names_one_session() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = migrated().await;

    let address = "0192b6c0-7c3f-7cc8-9f0f-3d6f4b2c9a21";
    start_a_session(&pool, address)
        .await
        .expect("start a session");

    // Two sessions never share an address: it is what a player's request names.
    assert!(
        start_a_session(&pool, address).await.is_err(),
        "the same address was kept twice"
    );
}

#[tokio::test]
async fn every_learner_is_shown_the_dialogue_and_nobody_else_is() {
    common::init_tracing();
    let _turn = SANDBOX_LOCK.lock().await;
    let pool = migrated().await;

    let held: Vec<(String, i64)> = sqlx::query_as(
        "SELECT r.`code`, COUNT(*) FROM `sys_role_permission` rp
         JOIN `sys_role` r ON r.`id` = rp.`role_id`
         JOIN `sys_permission` p ON p.`id` = rp.`permission_id`
         WHERE p.`code` = ?
         GROUP BY r.`code`",
    )
    .bind(seed::PRACTICE_DIALOGUE)
    .fetch_all(&pool)
    .await
    .expect("who holds it");

    assert_eq!(held, vec![(seed::LEARNER_ROLE.to_owned(), 1)]);
    let menu: (String, String, String, Option<i64>) = sqlx::query_as(
        "SELECT `name`, `kind`, `path`, `parent_id` FROM `sys_permission` WHERE `code` = ?",
    )
    .bind(seed::PRACTICE_DIALOGUE)
    .fetch_one(&pool)
    .await
    .expect("the menu is seeded");
    assert_eq!(
        menu,
        (
            "情景对话".to_owned(),
            "menu".to_owned(),
            "/practice".to_owned(),
            None
        )
    );
}

//! SQL for `biz_practice_session` and `biz_practice_turn`. No business rule
//! lives here.
//!
//! Every change to a session, or to a turn of one, starts with [`lock`]: the
//! session's row is held until the transaction ends, so two changes asked
//! for at once take turns instead of racing.

use sqlx::{MySql, MySqlPool, QueryBuilder, Transaction};

use super::domain::{NewSession, SessionRow, TurnRow, TurnStatus};
use crate::error::AppError;

/// The columns of a session as far as playing it goes. How its dialogue was
/// made — the model, the tokens — is for the record and is not read back.
const SESSION: &str = "`id`, `public_id`, `user_id`, `source`, `topic`, `category`, `difficulty`, \
     `title_zh`, `title_en`, `setting_en`, `other_name`, `other_role`, `other_gender`, \
     `player_role`, `goal_en`, `status`, `total_turns`, `current_turn`, `score`, \
     `first_try_turns`, `hints_used`, `scene_image`, `portrait_image`, `is_demo`";
const TURN: &str = "`turn_no`, `other_line`, `other_line_zh`, `options_json`, `hint`, \
     `expressions_json`, `status`, `attempts_json`, `solved_on_try`, `hint_used`, `points`";

/// The session `public_id` names, if it is `user_id`'s. Somebody else's is
/// not found: a session is its player's alone.
pub async fn find(
    db: &MySqlPool,
    public_id: &str,
    user_id: i64,
) -> Result<Option<SessionRow>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {SESSION} FROM `biz_practice_session`
         WHERE `public_id` = ? AND `user_id` = ?"
    ))
    .bind(public_id)
    .bind(user_id)
    .fetch_optional(db)
    .await
    .map_err(AppError::upstream)
}

/// The same, held until the transaction ends.
pub async fn lock(
    db: &mut Transaction<'_, MySql>,
    public_id: &str,
    user_id: i64,
) -> Result<Option<SessionRow>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {SESSION} FROM `biz_practice_session`
         WHERE `public_id` = ? AND `user_id` = ? FOR UPDATE"
    ))
    .bind(public_id)
    .bind(user_id)
    .fetch_optional(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// One turn of a session.
pub async fn turn(
    db: &MySqlPool,
    session_id: i64,
    turn_no: i64,
) -> Result<Option<TurnRow>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {TURN} FROM `biz_practice_turn` WHERE `session_id` = ? AND `turn_no` = ?"
    ))
    .bind(session_id)
    .bind(turn_no)
    .fetch_optional(db)
    .await
    .map_err(AppError::upstream)
}

/// The same, held until the transaction ends. Taken after [`lock`] on the
/// session the turn belongs to, which already keeps every other request out.
pub async fn lock_turn(
    db: &mut Transaction<'_, MySql>,
    session_id: i64,
    turn_no: i64,
) -> Result<Option<TurnRow>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {TURN} FROM `biz_practice_turn`
         WHERE `session_id` = ? AND `turn_no` = ? FOR UPDATE"
    ))
    .bind(session_id)
    .bind(turn_no)
    .fetch_optional(&mut **db)
    .await
    .map_err(AppError::upstream)
}

/// Every turn of a session, in order.
pub async fn turns(db: &MySqlPool, session_id: i64) -> Result<Vec<TurnRow>, AppError> {
    sqlx::query_as(&format!(
        "SELECT {TURN} FROM `biz_practice_turn` WHERE `session_id` = ? ORDER BY `turn_no`"
    ))
    .bind(session_id)
    .fetch_all(db)
    .await
    .map_err(AppError::upstream)
}

/// Keep the session with every turn of it, ready to be played from its
/// first. The caller holds the transaction: a session and its turns are
/// written together or not at all.
pub async fn insert(
    db: &mut Transaction<'_, MySql>,
    session: &NewSession<'_>,
) -> Result<(), AppError> {
    let scenario = session.scenario;
    let meta = session.meta;
    // What is for the record is kept in the width of its column; no real
    // dialogue has numbers anywhere near that wide.
    let narrow = |number: u64| i32::try_from(number).unwrap_or(i32::MAX);
    let made = sqlx::query(
        "INSERT INTO `biz_practice_session`
            (`public_id`, `user_id`, `source`, `topic`, `category`, `difficulty`,
             `title_zh`, `title_en`, `setting_en`, `other_name`, `other_role`, `other_gender`,
             `other_look_en`, `player_role`, `goal_en`, `status`, `total_turns`, `current_turn`,
             `score`, `first_try_turns`, `hints_used`, `scene_image`, `portrait_image`,
             `model`, `prompt_version`, `generation_ms`, `input_tokens`, `output_tokens`,
             `retries`, `is_demo`)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'active', ?, 1, 0, 0, 0, ?, ?,
                 ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(session.public_id)
    .bind(session.user_id)
    .bind(session.source)
    .bind(session.topic)
    .bind(&scenario.category)
    .bind(session.difficulty)
    .bind(&scenario.title_zh)
    .bind(&scenario.title_en)
    .bind(&scenario.setting_en)
    .bind(&scenario.other_name)
    .bind(&scenario.other_role)
    .bind(scenario.other_gender.as_str())
    // For the record: it is what the two pictures were drawn from.
    .bind(&scenario.other_look_en)
    .bind(&scenario.player_role)
    .bind(&scenario.goal_en)
    .bind(i32::try_from(session.turns.len()).unwrap_or(i32::MAX))
    .bind(session.scene_image)
    .bind(session.portrait_image)
    .bind(&meta.model)
    .bind(i32::try_from(meta.prompt_version).unwrap_or(i32::MAX))
    .bind(narrow(meta.elapsed_ms))
    .bind(narrow(meta.input_tokens))
    .bind(narrow(meta.output_tokens))
    .bind(meta.retries)
    .bind(meta.demo)
    .execute(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    let session_id =
        i64::try_from(made.last_insert_id()).expect("an auto-increment id fits in i64");

    let mut turns = QueryBuilder::<MySql>::new(
        "INSERT INTO `biz_practice_turn`
            (`session_id`, `turn_no`, `other_line`, `other_line_zh`, `options_json`, `hint`,
             `expressions_json`)",
    );
    turns.push_values(
        session.turns.iter().enumerate(),
        |mut row, (index, turn)| {
            row.push_bind(session_id)
                .push_bind(i32::try_from(index + 1).expect("fewer turns than an int holds"))
                .push_bind(&turn.other_line)
                .push_bind(&turn.other_line_zh)
                // As it came: the AI service has shuffled the options already.
                .push_bind(serde_json::to_value(&turn.options).expect("options are JSON"))
                .push_bind(&turn.hint)
                .push_bind(serde_json::to_value(&turn.expressions).expect("expressions are JSON"));
        },
    );
    turns
        .build()
        .execute(&mut **db)
        .await
        .map_err(AppError::upstream)?;
    Ok(())
}

/// Write down a choice. `over` says the turn ended with it — how, on which
/// try it was solved (`None` when it was not), and what it was worth; left
/// out, the turn goes on.
pub async fn record_choice(
    db: &mut Transaction<'_, MySql>,
    session_id: i64,
    turn_no: i64,
    attempts: &[i64],
    over: Option<(TurnStatus, Option<i8>, i64)>,
) -> Result<(), AppError> {
    let (status, solved_on_try, points) = over
        .map(|(status, solved_on_try, points)| (Some(status), Some(solved_on_try), Some(points)))
        .unwrap_or((None, None, None));
    sqlx::query(
        "UPDATE `biz_practice_turn`
         SET `attempts_json` = ?,
             `status` = COALESCE(?, `status`),
             `solved_on_try` = COALESCE(?, `solved_on_try`),
             `points` = COALESCE(?, `points`)
         WHERE `session_id` = ? AND `turn_no` = ?",
    )
    .bind(serde_json::to_value(attempts).expect("a list of numbers is JSON"))
    .bind(status)
    .bind(solved_on_try)
    .bind(points)
    .bind(session_id)
    .bind(turn_no)
    .execute(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    Ok(())
}

/// The hint of a turn was taken.
pub async fn take_hint(
    db: &mut Transaction<'_, MySql>,
    session_id: i64,
    turn_no: i64,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE `biz_practice_turn` SET `hint_used` = 1 WHERE `session_id` = ? AND `turn_no` = ?",
    )
    .bind(session_id)
    .bind(turn_no)
    .execute(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    Ok(())
}

/// A turn is over. What it was worth joins the session's score, and the
/// session moves on to the next turn — or, if that was the last one, is
/// completed. Only a session that is being played moves on: one that was
/// given up meanwhile keeps what it had.
pub async fn move_on(
    db: &mut Transaction<'_, MySql>,
    session_id: i64,
    completed: bool,
    points: i64,
    first_try: bool,
    hint: bool,
) -> Result<(), AppError> {
    let done = sqlx::query(
        "UPDATE `biz_practice_session`
         SET `score` = `score` + ?,
             `first_try_turns` = `first_try_turns` + ?,
             `hints_used` = `hints_used` + ?,
             `current_turn` = IF(?, `current_turn`, `current_turn` + 1),
             `status` = IF(?, 'completed', `status`),
             `finished_at` = IF(?, NOW(3), `finished_at`)
         WHERE `id` = ? AND `status` = 'active'",
    )
    .bind(points)
    .bind(first_try)
    .bind(hint)
    .bind(completed)
    .bind(completed)
    .bind(completed)
    .bind(session_id)
    .execute(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    if done.rows_affected() == 0 {
        return Err(AppError::bug(
            "a session that is being played is no longer being played",
        ));
    }
    Ok(())
}

/// The session is given up on.
pub async fn abandon(db: &mut Transaction<'_, MySql>, session_id: i64) -> Result<(), AppError> {
    let done = sqlx::query(
        "UPDATE `biz_practice_session`
         SET `status` = 'abandoned', `finished_at` = NOW(3)
         WHERE `id` = ? AND `status` = 'active'",
    )
    .bind(session_id)
    .execute(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    if done.rows_affected() == 0 {
        return Err(AppError::bug(
            "a session that was locked changed under the lock",
        ));
    }
    Ok(())
}

/// How many of `user_id`'s sessions are over: those completed, finished from
/// `since` on, and every completed one. The home page and the statistics page
/// show them beside the numbers of the vocabulary study.
pub async fn sessions_finished(
    db: &mut Transaction<'_, MySql>,
    user_id: i64,
    since: chrono::DateTime<chrono::Utc>,
) -> Result<(i64, i64), AppError> {
    let (today, total): (i64, i64) = sqlx::query_as(
        "SELECT CAST(COALESCE(SUM(`finished_at` >= ?), 0) AS SIGNED), COUNT(*)
         FROM `biz_practice_session`
         WHERE `user_id` = ? AND `status` = 'completed'",
    )
    .bind(since)
    .bind(user_id)
    .fetch_one(&mut **db)
    .await
    .map_err(AppError::upstream)?;
    Ok((today, total))
}

/// Read a bounded page of the learner's own finished sessions.
pub async fn history(
    db: &MySqlPool,
    user_id: i64,
    page: u32,
) -> Result<Vec<super::domain::HistoryItem>, AppError> {
    sqlx::query_as(
        "SELECT public_id AS id, title_zh AS title, difficulty,
 CAST(score AS SIGNED) AS score, CAST(total_turns AS SIGNED) AS turns,
 DATE_FORMAT(finished_at, '%Y-%m-%d %H:%i') AS finished,
 (status = 'completed') AS completed FROM biz_practice_session
 WHERE user_id = ? AND finished_at IS NOT NULL AND status IN ('completed','abandoned')
 ORDER BY finished_at DESC, id DESC LIMIT 21 OFFSET ?",
    )
    .bind(user_id)
    .bind(u64::from(page.saturating_sub(1)) * 20)
    .fetch_all(db)
    .await
    .map_err(AppError::upstream)
}

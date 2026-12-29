use super::domain::*;
use crate::error::{AppError, AppResult};
use sqlx::{MySql, MySqlPool, Transaction, types::Json};

pub async fn home(db: &MySqlPool, user: i64) -> AppResult<ListeningHome> {
    let records = sqlx::query_scalar::<_, Json<ListeningRecord>>(
        "SELECT summary_json FROM biz_listening_session
         WHERE user_id=? ORDER BY updated_at DESC, id DESC",
    )
    .bind(user)
    .fetch_all(db)
    .await
    .map_err(AppError::upstream)?
    .into_iter()
    .map(|r| r.0)
    .collect();
    Ok(ListeningHome { records })
}

pub async fn insert(
    db: &MySqlPool,
    user: i64,
    s: &Snapshot,
    p: &ListeningSession,
) -> AppResult<()> {
    sqlx::query(
        "INSERT INTO biz_listening_session(id,user_id,snapshot,progress,summary_json)
         VALUES (?,?,?,?,?)",
    )
    .bind(&p.id)
    .bind(user)
    .bind(Json(s))
    .bind(Json(p))
    .bind(Json(p.summary()))
    .execute(db)
    .await
    .map_err(AppError::upstream)?;
    Ok(())
}

pub async fn read(
    tx: &mut Transaction<'_, MySql>,
    user: i64,
    id: &str,
) -> AppResult<(Snapshot, ListeningSession)> {
    let (s, p): (Json<Snapshot>, Json<ListeningSession>) = sqlx::query_as(
        "SELECT snapshot,progress FROM biz_listening_session WHERE user_id=? AND id=? FOR UPDATE",
    )
    .bind(user)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(AppError::upstream)?
    .ok_or_else(|| AppError::not_found("找不到该听力记录"))?;
    Ok((s.0, p.0))
}

pub async fn save(
    tx: &mut Transaction<'_, MySql>,
    user: i64,
    p: &ListeningSession,
) -> AppResult<()> {
    sqlx::query(
        "UPDATE biz_listening_session SET progress=?,summary_json=? WHERE user_id=? AND id=?",
    )
    .bind(Json(p))
    .bind(Json(p.summary()))
    .bind(user)
    .bind(&p.id)
    .execute(&mut **tx)
    .await
    .map_err(AppError::upstream)?;
    Ok(())
}

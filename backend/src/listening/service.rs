use super::{domain::*, repository};
use crate::error::{AppError, AppResult};
use sqlx::MySqlPool;

pub async fn review(db: &MySqlPool, user: i64, r: ListeningStart) -> AppResult<ListeningSession> {
    let mut tx = db.begin().await.map_err(AppError::upstream)?;
    let (source, original) = repository::read(&mut tx, user, &r.review_of).await?;
    tx.commit().await.map_err(AppError::upstream)?;
    let s = source.mistakes(&original)?;
    let p = ListeningSession::new(&s, Some(r.review_of));
    repository::insert(db, user, &s, &p).await?;
    Ok(p)
}
pub async fn session(
    db: &MySqlPool,
    user: i64,
    id: &str,
    command: Option<ListeningMove>,
) -> AppResult<ListeningSession> {
    let mut tx = db.begin().await.map_err(AppError::upstream)?;
    let (s, mut p) = repository::read(&mut tx, user, id).await?;
    if let Some(m) = command
        && p.apply(&s, m)?
    {
        repository::save(&mut tx, user, &p).await?;
    }
    tx.commit().await.map_err(AppError::upstream)?;
    Ok(p)
}

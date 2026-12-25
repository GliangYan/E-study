//! Credit time after each prompt, while keeping one FSRS result per finished word.
use super::{domain::Progress, repository};
use crate::{
    auth::extract::CurrentUser,
    error::{AppError, AppResult},
    response::{Api, ApiEnvelope},
    state::AppState,
};
use axum::{
    Json,
    extract::{Path, State},
    response::Response,
};
use chrono::Local;
use std::sync::Arc;

#[derive(serde::Deserialize, serde::Serialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Elapsed {
    pub word_id: i64,
    pub ms_spent: i64,
}

#[utoipa::path(post,path="/api/v1/vocab/tasks/{id}/elapsed",operation_id="credit_study_duration",tag="vocab",
summary="同步学习时长",description="同步当前任务中该词累计的练习毫秒数，只计新增时长，不提交拼写成绩。",
params(("id"=String,Path,description="任务编号")), request_body=Elapsed,extensions(("x-required-permission"=json!("vocab:study:view"))),
responses((status=200,description="已计入时长",body=ApiEnvelope<Elapsed>)))]
pub(crate) async fn update(
    api: Api,
    user: CurrentUser,
    State(s): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(value): Json<Elapsed>,
) -> Response {
    api.result(credit(&s, user.user_id, &id, value).await)
}

async fn credit(s: &AppState, uid: i64, id: &str, mut v: Elapsed) -> AppResult<Elapsed> {
    if v.ms_spent < 0 {
        return Err(AppError::validation("ms_spent", "时长不能为负数"));
    }
    let mut tx = s.db.begin().await.map_err(AppError::upstream)?;
    repository::hold(&mut tx, uid).await?;
    let task = repository::task_in(&mut tx, id, uid)
        .await?
        .ok_or_else(|| AppError::not_found("找不到学习任务"))?;
    if !task.new_ids()?.contains(&v.word_id) && !task.review_ids()?.contains(&v.word_id) {
        return Err(AppError::validation("word_id", "不是本组单词"));
    }
    let old = already(&mut tx, task.id, v.word_id).await?;
    let finished: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM biz_vocab_study WHERE task_id=? AND word_id=?)",
    )
    .bind(task.id)
    .bind(v.word_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(AppError::upstream)?;
    let total = v
        .ms_spent
        .min(s.config.vocab.max_word_ms)
        .min(i64::from(i32::MAX)) as i32;
    if !finished && total > old {
        sqlx::query("INSERT INTO biz_vocab_elapsed(task_id,word_id,ms_spent) VALUES(?,?,?) ON DUPLICATE KEY UPDATE ms_spent=?").bind(task.id).bind(v.word_id).bind(total).bind(total).execute(&mut *tx).await.map_err(AppError::upstream)?;
        let by = Progress {
            first_pass: false,
            is_new: false,
            mistakes: 0,
            ms_spent: total - old,
        };
        repository::advance_task(&mut tx, task.id, &by).await?;
        repository::advance_day(
            &mut tx,
            uid,
            Local::now().date_naive(),
            task.dictionary_id,
            &by,
        )
        .await?;
        v.ms_spent = total.into();
    } else {
        v.ms_spent = old.into()
    }
    tx.commit().await.map_err(AppError::upstream)?;
    Ok(v)
}
pub(super) async fn already(
    tx: &mut sqlx::Transaction<'_, sqlx::MySql>,
    tid: i64,
    wid: i64,
) -> AppResult<i32> {
    Ok(
        sqlx::query_scalar("SELECT ms_spent FROM biz_vocab_elapsed WHERE task_id=? AND word_id=?")
            .bind(tid)
            .bind(wid)
            .fetch_optional(&mut **tx)
            .await
            .map_err(AppError::upstream)?
            .unwrap_or(0),
    )
}

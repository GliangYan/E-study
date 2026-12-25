//! Word lookup reads only the dictionary, including existing examples.
use crate::{
    error::{AppError, AppResult},
    state::AppState,
    vocab::{domain::VocabWordView, repository, words::Meaning},
};
use std::sync::Arc;

pub async fn shown(state: &Arc<AppState>, user_id: i64, id: i64) -> AppResult<VocabWordView> {
    let row = repository::word_visible(&state.db, user_id, id)
        .await?
        .ok_or_else(|| AppError::not_found("没有这个词"))?;
    let meanings: Vec<Meaning> =
        serde_json::from_value(row.meaning_json.clone()).map_err(AppError::internal)?;
    Ok(VocabWordView {
        word_id: id,
        headword: row.headword,
        phonetic: row.phonetic,
        meaning: meanings,
        definition: row.definition,
        sentence_en: row.sentence_en,
        sentence_zh: row.sentence_zh,
    })
}

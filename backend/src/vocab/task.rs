//! Today's task: what opening the study page finds, or makes.
//!
//! A task is a group of words. Its new words come from the dictionary being
//! studied, from the place the last one was left at; its reviews are every
//! card of the user's that is due, from whichever dictionary the word was
//! learned in — so that changing dictionaries does not lose what is due.
//!
//! Opening the page takes up the task of the day that is not finished, and
//! makes one only when there is none. A task is never empty, and its words
//! never change once it is made: what falls due afterwards is for the next
//! one.
//!
//! Everything happens under the user's own lock ([`repository::hold`]), so two
//! tabs opening the page at once get one task between them.
//!
//! The task only contains previously stored dictionary content.

use std::{collections::HashMap, sync::Arc};

use axum::http::StatusCode;
use chrono::{Local, NaiveDate};
use sqlx::{MySql, MySqlPool, Transaction};

use crate::{
    error::{AppError, AppResult},
    state::AppState,
    vocab::{
        domain::{
            BriefRow, CurrentRow, DictionaryRow, FirstTryRow, NEW, NewTask, RELEARN, REVIEW,
            TaskRow, VocabFirstTry, VocabStudyView, VocabTaskView, VocabWordBrief,
        },
        repository,
    },
};

/// What opening the study page gives the user: the task of the day that is
/// not finished — made now, when there was none — and the words of it that
/// are still to be passed.
pub async fn open(
    state: &Arc<AppState>,
    user_id: i64,
    smart: bool,
    review: Option<bool>,
) -> AppResult<VocabStudyView> {
    let today = Local::now().date_naive();
    let mut tx = state.db.begin().await.map_err(AppError::upstream)?;
    repository::hold(&mut tx, user_id).await?;
    let Some(current) = repository::current_in(&mut tx, user_id).await? else {
        return Err(no_current_dictionary());
    };
    let task =
        match repository::unfinished_in(&mut tx, user_id, current.dictionary.id, today, review)
            .await?
        {
            Some(task) => task,
            None => {
                make(
                    &mut tx,
                    user_id,
                    &current,
                    today,
                    i64::from(state.config.vocab.review_cap_multiple),
                    smart,
                    review,
                )
                .await?
            }
        };
    let passed = repository::passed_words(&mut tx, task.id).await?;
    let failed = repository::failed_words(&mut tx, task.id).await?;
    // How the words tried so far went the first time: the page, opened again, saw none of it.
    let tried = repository::first_tries(&mut tx, task.id).await?;
    tx.commit().await.map_err(AppError::upstream)?;
    let mut view = shown(
        &state.db,
        &task,
        &current.dictionary,
        &passed,
        &failed,
        &tried,
    )
    .await?;
    if smart {
        let ids: Vec<_> = view.queue.iter().map(|w| w.word_id).collect();
        view.memory=Some(sqlx::query_as("SELECT word_id, CAST(TIMESTAMPDIFF(MICROSECOND,'1970-01-01',created_at) DIV 1000 AS SIGNED) AS at_ms, wrong_count AS mistakes FROM biz_vocab_study WHERE user_id=? AND word_id IN (SELECT id FROM JSON_TABLE(?, '$[*]' COLUMNS(id BIGINT PATH '$')) j) ORDER BY created_at,id").bind(user_id).bind(sqlx::types::Json(ids)).fetch_all(&state.db).await.map_err(AppError::upstream)?);
    }
    Ok(view)
}

/// Make the task of the day: as many new words as the daily goal asks for and
/// the dictionary still has, and as many due cards as `goals` goals allow.
async fn make(
    tx: &mut Transaction<'static, MySql>,
    user_id: i64,
    current: &CurrentRow,
    today: NaiveDate,
    goals: i64,
    smart: bool,
    review: Option<bool>,
) -> AppResult<TaskRow> {
    let goal = i64::from(current.per_day);
    let dictionary_id = current.dictionary.id;
    let new_ids = if review == Some(true) {
        vec![]
    } else {
        repository::new_words(tx, user_id, dictionary_id, current.next_position, goal).await?
    };
    let mut review_ids = if review == Some(false) {
        vec![]
    } else {
        repository::due_cards(tx, user_id, dictionary_id, today, goal * goals, smart).await?
    };
    if review == Some(true) {
        // Do not schedule a card that an older, mixed session is still working on.
        if let Some(mixed) =
            repository::unfinished_in(tx, user_id, dictionary_id, today, Some(false)).await?
        {
            let busy = mixed.review_ids()?;
            review_ids.retain(|id| !busy.contains(id));
        }
        if review_ids.is_empty() {
            return Err(AppError::rejected(
                "NO_DUE_REVIEWS",
                StatusCode::CONFLICT,
                "当前词典没有待复习的单词",
            ));
        }
    }
    // An empty task would read as a group that was walked through.
    if new_ids.is_empty() && review_ids.is_empty() {
        return Err(nothing_to_study());
    }
    let seq = repository::next_seq(tx, user_id, dictionary_id, today).await?;
    let public_id = uuid::Uuid::now_v7().to_string();
    let id = repository::insert_task(
        tx,
        &NewTask {
            public_id: &public_id,
            user_id,
            dictionary_id,
            task_date: today,
            seq,
            new_ids: &new_ids,
            review_ids: &review_ids,
        },
    )
    .await?;
    Ok(TaskRow {
        id,
        public_id,
        user_id,
        dictionary_id,
        task_date: today,
        seq,
        new_ids_json: serde_json::to_value(&new_ids).expect("a list of numbers is JSON"),
        review_ids_json: serde_json::to_value(&review_ids).expect("a list of numbers is JSON"),
        new_total: i32::try_from(new_ids.len()).expect("no task holds two billion words"),
        review_total: i32::try_from(review_ids.len()).expect("no task holds two billion words"),
        done: 0,
        new_done: 0,
        review_done: 0,
        wrong: 0,
        study_ms: 0,
        finished_at: None,
    })
}

/// The task as the page shows it, with the words of it that are still to be
/// passed, the new ones first, and how the words tried in it went the first
/// time. A word that was tried in the task and not passed comes round again.
async fn shown(
    db: &MySqlPool,
    task: &TaskRow,
    dictionary: &DictionaryRow,
    passed: &[i64],
    failed: &[i64],
    tried: &[FirstTryRow],
) -> AppResult<VocabStudyView> {
    let mut order: Vec<(i64, &str)> = Vec::new();
    for word_id in task.new_ids()? {
        order.push((word_id, NEW));
    }
    for word_id in task.review_ids()? {
        order.push((word_id, REVIEW));
    }
    let left: Vec<i64> = order
        .iter()
        .map(|(word_id, _)| *word_id)
        .filter(|word_id| !passed.contains(word_id))
        .collect();
    let words: HashMap<i64, BriefRow> = repository::briefs(db, &left)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let mut queue = Vec::with_capacity(left.len());
    for (word_id, kind) in order {
        if passed.contains(&word_id) {
            continue;
        }
        let Some(row) = words.get(&word_id) else {
            return Err(AppError::bug("a task holds a word that is not in the pool"));
        };
        let kind = if failed.contains(&word_id) {
            RELEARN
        } else {
            kind
        };
        queue.push(VocabWordBrief::of(row, kind)?);
    }
    let remaining = i64::try_from(queue.len()).expect("no task holds two billion words");
    Ok(VocabStudyView {
        memory: None,
        task: VocabTaskView::of(task, dictionary, remaining),
        queue,
        tried: tried.iter().map(VocabFirstTry::of).collect(),
    })
}

/// The user has no dictionary to study now, and has to pick one.
pub fn no_current_dictionary() -> AppError {
    AppError::rejected(
        "NO_CURRENT_DICTIONARY",
        StatusCode::CONFLICT,
        "先选一本词典",
    )
}

/// Every word of the dictionary is started, and no card is due.
pub fn nothing_to_study() -> AppError {
    AppError::rejected(
        "NOTHING_TO_STUDY",
        StatusCode::CONFLICT,
        "这本词典学完了，今天也没有要复习的词",
    )
}

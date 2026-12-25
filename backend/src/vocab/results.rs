//! Recording how a word of a task went: what `POST /vocab/tasks/{id}/results`
//! does.
//!
//! The page tells what happened — how many mistakes, whether the word was
//! given up on, how long it took — and the server decides what it comes to,
//! and moves everything that follows:
//!
//! - the record of the practice, once for each attempt: the same attempt sent
//!   again changes nothing, and is answered with how things stand;
//! - the place the next task of the dictionary starts from, once a new word
//!   has had its first result;
//! - the card of the word, by SM-2;
//! - the task: a word counts as passed the first time it is passed in it,
//!   and the task is over once every word of it has had a result;
//! - the day's entry, under the dictionary the task was made from, on the day
//!   the result comes in.
//!
//! All of it is one transaction under the user's own lock
//! ([`repository::hold`]), so two results that come at once both count.

use std::sync::Arc;

use axum::http::StatusCode;
use chrono::Local;

use crate::{
    error::{AppError, AppResult},
    state::AppState,
    vocab::{
        domain::{
            NEW, NewStudy, Progress, RELEARN, REVIEW, VocabResultRequest, VocabResultView,
            VocabTaskView,
        },
        repository, sm2,
    },
};

/// The quality of a practice, in the width the column keeps.
fn kept_quality(quality: u8) -> i8 {
    i8::try_from(quality).expect("a quality is 0 to 5")
}

/// How many words are left, in the width the view keeps.
fn how_many_left(left: usize) -> i64 {
    i64::try_from(left).expect("no task holds two billion words")
}

/// How many results a task takes for each of its words: the first pass, and
/// two more tries. A result is still taken after the task is over, but
/// nothing grows without end.
const TRIES_PER_WORD: i64 = 3;

/// Keep how a word of the user's task went, and give the task as it stands
/// and what became of the word.
pub async fn record(
    state: &Arc<AppState>,
    user_id: i64,
    task: &str,
    asked: VocabResultRequest,
) -> AppResult<VocabResultView> {
    let interval = asked.fsrs_minutes;
    if interval.is_some_and(|v| !(1..=52_560_000).contains(&v)) {
        return Err(AppError::validation("fsrs_minutes", "复习间隔超出范围"));
    }
    let asked = asked.checked()?;
    let quality = asked.quality();
    let passed = interval.is_some() || sm2::is_passed(quality);
    let today = Local::now().date_naive();
    let word_id = asked.word_id;

    let mut tx = state.db.begin().await.map_err(AppError::upstream)?;
    repository::hold(&mut tx, user_id).await?;
    let Some(task) = repository::task_in(&mut tx, task, user_id).await? else {
        return Err(AppError::not_found("任务不存在"));
    };
    let dictionary = repository::dictionary_of(&mut tx, task.dictionary_id)
        .await?
        .ok_or_else(|| AppError::bug("a task was made from a dictionary that is not there"))?;

    // The same attempt again — the browser lost the answer, and sent it
    // again — changes nothing, and is answered with how things stand.
    if let Some(kept) = repository::attempt_kept(&mut tx, &asked.attempt_id).await? {
        let passed_words = repository::passed_words(&mut tx, task.id).await?;
        let due_date = repository::card_of(&mut tx, user_id, kept.word_id)
            .await?
            .map(|card| card.due_date)
            .unwrap_or(today);
        let remaining = how_many_left(task.left(&passed_words)?);
        return Ok(VocabResultView {
            task: VocabTaskView::of(&task, &dictionary, remaining),
            quality: i64::from(kept.quality),
            passed: kept.passed,
            due_date,
        });
    }

    // Only a word of this task can have a result in it.
    let is_new = task.new_ids()?.contains(&word_id);
    let is_review = task.review_ids()?.contains(&word_id);
    if !is_new && !is_review {
        return Err(AppError::rejected(
            "WORD_NOT_IN_TASK",
            StatusCode::CONFLICT,
            "这个词不在这份任务里",
        ));
    }
    let words = i64::from(task.new_total) + i64::from(task.review_total);
    if repository::results_count(&mut tx, task.id).await? >= TRIES_PER_WORD * words {
        return Err(AppError::rejected(
            "TOO_MANY_RESULTS",
            StatusCode::CONFLICT,
            "这份任务的结果已经够多了",
        ));
    }

    // A word that has a record in the task already is tried again.
    let passed_before = repository::passed_words(&mut tx, task.id).await?;
    let failed_before = repository::failed_words(&mut tx, task.id).await?;
    let tried_before = passed_before.contains(&word_id) || failed_before.contains(&word_id);
    let kind = if tried_before {
        RELEARN
    } else if is_new {
        NEW
    } else {
        REVIEW
    };

    let mistakes = asked.mistakes();
    // However long the page says it took, a word is worth no more than the
    // limit: a tab left open does not read as hours of work.
    let ms_spent = asked
        .ms_spent
        .min(state.config.vocab.max_word_ms)
        .min(i64::from(i32::MAX));
    let ms_kept = i32::try_from(ms_spent).expect("capped to what a column keeps");
    repository::insert_study(
        &mut tx,
        &NewStudy {
            attempt_id: &asked.attempt_id,
            task_id: task.id,
            user_id,
            word_id,
            kind,
            wrong_count: mistakes,
            quality: kept_quality(quality),
            passed,
            ms_spent: ms_kept,
        },
    )
    .await?;

    // A new word that has had its first result is started, and the next
    // task looks for new words after it. Not until then: the words a task
    // held that were never got to are still new tomorrow.
    if kind == NEW
        && let Some(position) =
            repository::place_of_word(&mut tx, task.dictionary_id, word_id).await?
    {
        repository::start_after(
            &mut tx,
            user_id,
            task.dictionary_id,
            position.saturating_add(1),
        )
        .await?;
    }

    let not_passed = i32::from(!passed);
    let schedule = |reps: i64, ease: f64, days: i64| {
        if let Some(minutes) = interval {
            let due_date = (Local::now() + chrono::Duration::minutes(minutes)).date_naive();
            sm2::Scheduled {
                repetitions: reps + 1,
                easiness: ease,
                interval_days: (due_date - today).num_days(),
                due_date,
            }
        } else {
            sm2::schedule(reps, ease, days, quality, today)
        }
    };
    let standing = match repository::card_of(&mut tx, user_id, word_id).await? {
        // The word was never studied: its card starts here.
        None => {
            let standing = schedule(0, sm2::STARTING_EASINESS, 0);
            repository::start_card(
                &mut tx,
                user_id,
                word_id,
                &standing,
                kept_quality(quality),
                not_passed,
                mistakes,
            )
            .await?;
            standing
        }
        Some(card) => {
            let standing = schedule(
                i64::from(card.repetitions),
                card.easiness,
                i64::from(card.interval_days),
            );
            repository::move_card(
                &mut tx,
                card.id,
                &standing,
                kept_quality(quality),
                not_passed,
                mistakes,
            )
            .await?;
            standing
        }
    };

    // The word counts as passed the first time it is passed in the task.
    let credited = if tried_before {
        0
    } else {
        super::elapsed::already(&mut tx, task.id, word_id).await?
    };
    let by = Progress {
        first_pass: passed && !passed_before.contains(&word_id),
        is_new,
        mistakes,
        ms_spent: (ms_kept - credited).max(0),
    };
    repository::advance_task(&mut tx, task.id, &by).await?;
    repository::advance_day(&mut tx, user_id, today, task.dictionary_id, &by).await?;
    repository::finish_if_walked_through(&mut tx, task.id).await?;

    // The task as all of that left it.
    let task = repository::task_by_id(&mut tx, task.id)
        .await?
        .ok_or_else(|| AppError::bug("a task that was locked changed under the lock"))?;
    let mut passed_now = passed_before;
    if by.first_pass {
        passed_now.push(word_id);
    }
    let remaining = how_many_left(task.left(&passed_now)?);
    tx.commit().await.map_err(AppError::upstream)?;
    Ok(VocabResultView {
        task: VocabTaskView::of(&task, &dictionary, remaining),
        quality: i64::from(quality),
        passed,
        due_date: standing.due_date,
    })
}

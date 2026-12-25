//! The numbers of the vocabulary study: what the home page asks for at once
//! (`GET /vocab/overview`), what the statistics page shows (`GET /vocab/stats`),
//! and its days (`GET /vocab/stats/days`).
//!
//! Looking at the numbers changes nothing: no task is made by it, and the
//! user's row is not held. All that a page shows is read in one transaction,
//! so every part of it shows the study as it stood at one moment.
//!
//! A day is the calendar day of the server's clock, as everywhere in the
//! study.

use std::{collections::HashMap, sync::Arc};

use chrono::{DateTime, Local, NaiveDate, TimeZone, Utc};
use sqlx::{MySql, Transaction};

use crate::{
    error::{AppError, AppResult},
    practice,
    state::AppState,
    vocab::{
        dictionaries::{learned, shown},
        domain::{
            DIALOGUE_GOAL_A_DAY, DoneRow, VocabDayRange, VocabDayRow, VocabDayView, VocabDialogue,
            VocabDictionaryProgress, VocabDictionaryView, VocabMine, VocabOverviewView,
            VocabStatsView, VocabTaskView, VocabTotals,
        },
        repository,
    },
};

/// What the home page asks for at once. With no dictionary being studied,
/// there is nothing of a dictionary's own to say, and the daily goal shown
/// is the default one.
pub async fn overview(
    state: &Arc<AppState>,
    user_id: i64,
    smart: bool,
) -> AppResult<VocabOverviewView> {
    let today = Local::now().date_naive();
    let mut tx = opened(state).await?;
    let current = repository::current_in(&mut tx, user_id).await?;
    let studied = studied_in_each(&mut tx, user_id).await?;
    let mine = repository::mine_in(&mut tx, user_id).await?;
    let mut view = VocabOverviewView {
        current: None,
        per_day: i64::from(state.config.vocab.per_day_default),
        new_words_left: 0,
        due_review_count: 0,
        task: None,
        sets_finished_today: 0,
        unpassed_today: 0,
        today_for_current: VocabTotals::default(),
        today: VocabTotals::default(),
        total_days: 0,
        total: VocabTotals::default(),
        words_learned: 0,
        mine: mine.iter().map(|row| shown(row, &studied)).collect(),
        dialogue: VocabDialogue {
            completed_today: 0,
            completed_total: 0,
            daily_goal: DIALOGUE_GOAL_A_DAY,
        },
    };
    if let Some(current) = &current {
        let id = current.dictionary.id;
        view.current = Some(VocabDictionaryView::of(
            &current.dictionary,
            Some(VocabMine::kept(
                current.per_day,
                true,
                learned(&studied, id),
            )),
        ));
        view.per_day = i64::from(current.per_day);
        view.new_words_left =
            repository::unlearned_from(&mut tx, user_id, id, current.next_position).await?;
        // The task of the day that is not finished, when there is one. None
        // is made by looking.
        if let Some(open) =
            repository::unfinished_in(&mut tx, user_id, id, today, smart.then_some(false)).await?
        {
            let passed = repository::passed_words(&mut tx, open.id).await?;
            let remaining =
                i64::try_from(open.left(&passed)?).expect("no task holds two billion words");
            view.task = Some(VocabTaskView::of(&open, &current.dictionary, remaining));
        }
        view.sets_finished_today = repository::sets_finished(&mut tx, user_id, id, today).await?;
        view.unpassed_today = repository::unpassed_today(&mut tx, user_id, id, today).await?;
        view.today_for_current = repository::done_under(&mut tx, user_id, today, id)
            .await?
            .into();
    }
    view.due_review_count = if smart {
        if let Some(current) = current {
            let limit =
                i64::from(current.per_day) * i64::from(state.config.vocab.review_cap_multiple);
            let ids =
                repository::due_cards(&mut tx, user_id, current.dictionary.id, today, limit, true)
                    .await?;
            i64::try_from(ids.len()).expect("within configured limit")
        } else {
            0
        }
    } else {
        repository::due_count(&mut tx, user_id, today).await?
    };
    view.today = repository::done_on(&mut tx, user_id, today).await?.into();
    view.total = repository::done_ever(&mut tx, user_id).await?.into();
    view.total_days = repository::days_done(&mut tx, user_id).await?;
    view.words_learned = repository::words_learned(&mut tx, user_id).await?;
    view.dialogue = dialogue_done(&mut tx, user_id, today).await?;
    tx.commit().await.map_err(AppError::upstream)?;
    Ok(view)
}

/// What the statistics page shows.
pub async fn statistics(state: &Arc<AppState>, user_id: i64) -> AppResult<VocabStatsView> {
    let today = Local::now().date_naive();
    let mut tx = opened(state).await?;
    let studied = studied_in_each(&mut tx, user_id).await?;
    let due: HashMap<i64, i64> = repository::due_by_dictionary(&mut tx, user_id, today)
        .await?
        .into_iter()
        .map(|row| (row.dictionary_id, row.due))
        .collect();
    let mine = repository::mine_in(&mut tx, user_id).await?;
    let dictionaries = mine
        .iter()
        .map(|row| {
            let id = row.dictionary.id;
            VocabDictionaryProgress {
                dictionary_id: row.dictionary.public_id.clone(),
                dictionary_name: row.dictionary.name.clone(),
                word_count: i64::from(row.dictionary.word_count),
                learned: learned(&studied, id),
                due_today: learned(&due, id),
            }
        })
        .collect();
    let done_today = repository::done_on(&mut tx, user_id, today).await?.into();
    let total = repository::done_ever(&mut tx, user_id).await?.into();
    let total_days = repository::days_done(&mut tx, user_id).await?;
    let words_learned = repository::words_learned(&mut tx, user_id).await?;
    let dialogue = dialogue_done(&mut tx, user_id, today).await?;
    tx.commit().await.map_err(AppError::upstream)?;
    Ok(VocabStatsView {
        today: done_today,
        total,
        total_days,
        words_learned,
        dictionaries,
        dialogue,
    })
}

/// The days of the stretch that a word was passed on, oldest first, each
/// with what was done on it under every dictionary. A day nothing was passed
/// on is not in the list.
pub async fn days(
    state: &Arc<AppState>,
    user_id: i64,
    stretch: VocabDayRange,
) -> AppResult<Vec<VocabDayView>> {
    let mut tx = opened(state).await?;
    let days = repository::days_between(&mut tx, user_id, stretch.from, stretch.to).await?;
    tx.commit().await.map_err(AppError::upstream)?;
    Ok(days
        .into_iter()
        .map(|day| {
            let DoneRow {
                study_ms,
                words_done,
                new_count,
                review_count,
                wrong_count,
            } = day.done;
            VocabDayView {
                date: day.stat_date,
                study_ms,
                words_done,
                new_count,
                review_count,
                wrong_count,
            }
        })
        .collect())
}

/// What was done on `day`, under each dictionary, in the order they were
/// studied that day.
pub async fn day(
    state: &Arc<AppState>,
    user_id: i64,
    day: NaiveDate,
) -> AppResult<Vec<VocabDayRow>> {
    let mut tx = opened(state).await?;
    let entries = repository::entries_on(&mut tx, user_id, day).await?;
    tx.commit().await.map_err(AppError::upstream)?;
    Ok(entries
        .into_iter()
        .map(|entry| {
            let DoneRow {
                study_ms,
                words_done,
                new_count,
                review_count,
                wrong_count,
            } = entry.done;
            VocabDayRow {
                dictionary_id: entry.public_id,
                dictionary_name: entry.name,
                study_ms,
                words_done,
                new_count,
                review_count,
                wrong_count,
            }
        })
        .collect())
}

/// A transaction to read the numbers in: everything read in it stands still.
async fn opened(state: &AppState) -> AppResult<Transaction<'static, MySql>> {
    state.db.begin().await.map_err(AppError::upstream)
}

/// How many words of each dictionary the user has a card for, by the
/// dictionary's number.
async fn studied_in_each(
    tx: &mut Transaction<'static, MySql>,
    user_id: i64,
) -> AppResult<HashMap<i64, i64>> {
    Ok(repository::learned_in_each(tx, user_id)
        .await?
        .into_iter()
        .map(|row| (row.dictionary_id, row.learned))
        .collect())
}

/// The dialogue game's numbers: the sessions completed today, and every one
/// completed. A session is over at the moment the database wrote down, which
/// it does by the UTC clock.
async fn dialogue_done(
    tx: &mut Transaction<'static, MySql>,
    user_id: i64,
    today: NaiveDate,
) -> AppResult<VocabDialogue> {
    let (completed_today, completed_total) =
        practice::repository::sessions_finished(tx, user_id, morning_of(today)).await?;
    Ok(VocabDialogue {
        completed_today,
        completed_total,
        daily_goal: DIALOGUE_GOAL_A_DAY,
    })
}

/// When `day` began, in UTC, by the clock of the machine this runs on. Where
/// the clock jumps there can be two of a small hour: the first is when the
/// day began.
fn morning_of(day: NaiveDate) -> DateTime<Utc> {
    let midnight = day.and_hms_opt(0, 0, 0).expect("midnight is a time");
    match Local.from_local_datetime(&midnight).earliest() {
        Some(morning) => morning.with_timezone(&Utc),
        // And where the clock jumps over midnight altogether, that moment is.
        None => midnight.and_utc(),
    }
}

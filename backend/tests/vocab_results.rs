//! Telling the server how a word of a task went, through the HTTP surface:
//! what `POST /vocab/tasks/{id}/results` moves — the task, the card, the
//! day's entry — and what it leaves alone.
//!
//! Every test makes words, dictionaries and cards of its own, and takes them
//! away again. The tests run against the real `estudy_test` and Redis.

#[allow(dead_code)]
mod common;

use axum::http::{Method, StatusCode};
use chrono::NaiveDate;
use common::vocab::{
    Dictionary, Rig, a_built_in, a_card, a_word, add, answered, counted, days_ago, days_ahead,
    forget, queue, rig, say, standing, study, tasks_kept, the_task, today,
};
use common::*;
use serde_json::{Value, json};
use sqlx::MySqlPool;

/// A card as it stands: how many times in a row the word was passed, how
/// easy it is, the last interval, when it is due, the last quality, how many
/// times it was not passed, how many mistakes were made, how many times it
/// was studied.
type KeptCard = (i32, f64, i32, NaiveDate, Option<i8>, i32, i32, i32);

/// A day's entry under a dictionary: time spent, words passed, of which new,
/// of which reviews, and mistakes.
type KeptDay = (i64, i32, i32, i32, i32);

/// The record of one practice: the word, what it was in the task, the
/// mistakes, the quality, whether it passed, and how long it took.
type KeptStudy = (i64, String, i16, i8, bool, i32);

/// How long a practice takes, in the tests.
const A_MOMENT: i64 = 1_000;

fn an_attempt() -> String {
    uuid::Uuid::now_v7().to_string()
}

fn results_uri(task: &str) -> String {
    format!("/api/v1/vocab/tasks/{task}/results")
}

/// What the page says of one practice: the word, the mistakes, whether the
/// word was given up on, and how long it took.
fn telling(word_id: i64, wrong_count: i64, gave_up: bool, ms_spent: i64) -> Value {
    json!({
        "attempt_id": an_attempt(),
        "word_id": word_id,
        "wrong_count": wrong_count,
        "gave_up": gave_up,
        "ms_spent": ms_spent,
    })
}

/// Send what the page says of one practice, and give the status and the
/// envelope of the answer.
async fn send(rig: &Rig, token: &str, task: &str, told: &Value) -> (StatusCode, Value) {
    say(rig, Method::POST, token, &results_uri(task), Some(told)).await
}

/// Tell the server how a word of the task went, once; the answer.
async fn a_result(
    rig: &Rig,
    token: &str,
    task: &str,
    word_id: i64,
    wrong_count: i64,
    gave_up: bool,
    ms_spent: i64,
) -> Value {
    answered(
        rig,
        Method::POST,
        token,
        &results_uri(task),
        Some(&telling(word_id, wrong_count, gave_up, ms_spent)),
        StatusCode::OK,
    )
    .await
}

/// The word was passed with no mistake.
async fn passed(rig: &Rig, token: &str, task: &str, word_id: i64) -> Value {
    a_result(rig, token, task, word_id, 0, false, A_MOMENT).await
}

/// The word was given up on.
async fn given_up(rig: &Rig, token: &str, task: &str, word_id: i64) -> Value {
    a_result(rig, token, task, word_id, 0, true, A_MOMENT).await
}

async fn the_card(db: &MySqlPool, user_id: i64, word_id: i64) -> Option<KeptCard> {
    sqlx::query_as(
        "SELECT `repetitions`, CAST(`easiness` AS DOUBLE), `interval_days`, `due_date`,
                `last_quality`, `lapses`, `total_wrong`, `studied_count`
         FROM `biz_vocab_card` WHERE `user_id` = ? AND `word_id` = ?",
    )
    .bind(user_id)
    .bind(word_id)
    .fetch_optional(db)
    .await
    .expect("the card")
}

async fn the_day(
    db: &MySqlPool,
    user_id: i64,
    day: NaiveDate,
    dictionary: &Dictionary,
) -> Option<KeptDay> {
    sqlx::query_as(
        "SELECT `study_ms`, `words_done`, `new_count`, `review_count`, `wrong_count`
         FROM `biz_vocab_daily`
         WHERE `user_id` = ? AND `stat_date` = ? AND `dictionary_id` = ?",
    )
    .bind(user_id)
    .bind(day)
    .bind(dictionary.id)
    .fetch_optional(db)
    .await
    .expect("the day's entry")
}

async fn the_records(db: &MySqlPool, task: &str) -> Vec<KeptStudy> {
    sqlx::query_as(
        "SELECT s.`word_id`, s.`kind`, s.`wrong_count`, s.`quality`, s.`passed`, s.`ms_spent`
         FROM `biz_vocab_study` s JOIN `biz_vocab_task` t ON t.`id` = s.`task_id`
         WHERE t.`public_id` = ?
         ORDER BY s.`id`",
    )
    .bind(task)
    .fetch_all(db)
    .await
    .expect("the records")
}

async fn where_the_next_starts(db: &MySqlPool, user_id: i64, dictionary: &Dictionary) -> i32 {
    sqlx::query_scalar(
        "SELECT `next_position` FROM `biz_vocab_my_dictionary`
         WHERE `user_id` = ? AND `dictionary_id` = ?",
    )
    .bind(user_id)
    .bind(dictionary.id)
    .fetch_one(db)
    .await
    .expect("where the next task starts")
}

/// A user who studies a dictionary of the words, with a daily goal, and has
/// opened the study page. Gives them, the dictionary and what the page gave.
async fn opened(rig: &Rig, name: &str, words: &[i64], per_day: i64) -> (Actor, Dictionary, Value) {
    let dictionary = a_built_in(&rig.state.db, name, words).await;
    let actor = new_user(&rig.state).await;
    add(rig, &actor.token, &dictionary, per_day).await;
    let view = study(rig, &actor.token).await;
    (actor, dictionary, view)
}

fn id_of(view: &Value) -> String {
    the_task(view)["id"]
        .as_str()
        .expect("the task's id")
        .to_owned()
}

#[tokio::test]
async fn a_result_moves_the_progress_on() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (w3, _) = a_word(&rig.state.db, "three").await;
    let (actor, a, opened) = opened(&rig, "大学英语四级", &[w1, w2, w3], 3).await;
    let task = id_of(&opened);

    let answer = a_result(&rig, &actor.token, &task, w1, 2, false, 1_500).await;

    // The task has moved on by this one word.
    assert_eq!(standing(&answer), [3, 0, 1, 1, 0, 2, 1_500, 2]);
    assert_eq!(the_task(&answer)["finished"], false);
    assert_eq!(answer["data"]["quality"], 3);
    assert_eq!(answer["data"]["passed"], true);
    assert_eq!(answer["data"]["due_date"], days_ahead(1).to_string());

    // Its card is started: passed once, with two mistakes.
    assert_eq!(
        the_card(&rig.state.db, actor.id, w1).await,
        Some((1, 2.36, 1, days_ahead(1), Some(3), 0, 2, 1))
    );
    // A record of the practice is kept.
    assert_eq!(
        the_records(&rig.state.db, &task).await,
        [(w1, "new".to_owned(), 2, 3, true, 1_500)]
    );
    // So is the day, under the dictionary being studied.
    assert_eq!(
        the_day(&rig.state.db, actor.id, today(), &a).await,
        Some((1_500, 1, 1, 0, 2))
    );

    // The page no longer gives the word that was passed.
    let again = study(&rig, &actor.token).await;
    assert_eq!(the_task(&again)["id"], task);
    assert_eq!(
        queue(&again),
        [(w2, "new".to_owned()), (w3, "new".to_owned())]
    );
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2, w3]).await;
}

#[tokio::test]
async fn the_same_attempt_sent_twice_counts_once() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (actor, a, opened) = opened(&rig, "大学英语四级", &[w1, w2], 2).await;
    let task = id_of(&opened);
    let attempt = an_attempt();
    let told = json!({
        "attempt_id": attempt,
        "word_id": w1,
        "wrong_count": 1,
        "gave_up": false,
        "ms_spent": 900,
    });

    let (first, again) = (
        send(&rig, &actor.token, &task, &told).await,
        // The browser lost the answer, and sent the same again.
        send(&rig, &actor.token, &task, &told).await,
    );

    assert_eq!(first.0, StatusCode::OK, "{}", first.1);
    assert_eq!(again.0, StatusCode::OK, "{}", again.1);
    assert_eq!(
        again.1["data"], first.1["data"],
        "the progress as it stands"
    );
    assert_eq!(standing(&again.1), [2, 0, 1, 1, 0, 1, 900, 1]);
    assert_eq!(the_records(&rig.state.db, &task).await.len(), 1);
    assert_eq!(
        the_day(&rig.state.db, actor.id, today(), &a).await,
        Some((900, 1, 1, 0, 1))
    );
    assert_eq!(
        the_card(&rig.state.db, actor.id, w1)
            .await
            .map(|card| card.7),
        Some(1),
        "studied once"
    );
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2]).await;
}

#[tokio::test]
async fn a_passed_word_is_counted_once() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (actor, a, opened) = opened(&rig, "大学英语四级", &[w1, w2], 2).await;
    let task = id_of(&opened);

    given_up(&rig, &actor.token, &task, w1).await;
    let first = passed(&rig, &actor.token, &task, w1).await;
    // Passed once more in the same group.
    let again = passed(&rig, &actor.token, &task, w1).await;

    assert_eq!(standing(&first)[2..5], [1, 1, 0], "passed, as a new word");
    assert_eq!(standing(&again)[2..5], [1, 1, 0], "and only once");
    let kinds: Vec<String> = the_records(&rig.state.db, &task)
        .await
        .iter()
        .map(|record| record.1.clone())
        .collect();
    assert_eq!(kinds, ["new", "relearn", "relearn"]);
    assert_eq!(
        the_day(&rig.state.db, actor.id, today(), &a).await,
        Some((3 * A_MOMENT, 1, 1, 0, 3))
    );
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2]).await;
}

#[tokio::test]
async fn giving_up_leaves_the_card_due_today() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (actor, a, opened) = opened(&rig, "大学英语四级", &[w1, w2], 2).await;
    let task = id_of(&opened);

    let answer = given_up(&rig, &actor.token, &task, w1).await;

    assert_eq!(answer["data"]["quality"], 2);
    assert_eq!(answer["data"]["passed"], false);
    assert_eq!(answer["data"]["due_date"], today().to_string());
    assert_eq!(standing(&answer), [2, 0, 0, 0, 0, 3, A_MOMENT, 2]);
    assert_eq!(
        the_card(&rig.state.db, actor.id, w1).await,
        Some((0, 2.18, 1, today(), Some(2), 1, 3, 1))
    );

    // The group is not over, and the word is still in it: to be tried again.
    assert_eq!(the_task(&answer)["finished"], false);
    let again = study(&rig, &actor.token).await;
    assert_eq!(the_task(&again)["id"], task);
    assert_eq!(
        queue(&again),
        [(w1, "relearn".to_owned()), (w2, "new".to_owned())]
    );
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2]).await;
}

#[tokio::test]
async fn a_word_passed_on_the_second_try_counts() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (actor, a, opened) = opened(&rig, "大学英语四级", &[w1, w2], 2).await;
    let task = id_of(&opened);

    given_up(&rig, &actor.token, &task, w1).await;
    let answer = passed(&rig, &actor.token, &task, w1).await;

    assert_eq!(standing(&answer)[2..5], [1, 1, 0]);
    assert_eq!(answer["data"]["due_date"], days_ahead(1).to_string());
    // The card is passed, from where the failure left it.
    assert_eq!(
        the_card(&rig.state.db, actor.id, w1).await,
        Some((1, 2.28, 1, days_ahead(1), Some(5), 1, 3, 2))
    );
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2]).await;
}

#[tokio::test]
async fn the_page_opened_again_is_told_how_each_word_went_the_first_time() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (w3, _) = a_word(&rig.state.db, "three").await;
    let (w4, _) = a_word(&rig.state.db, "four").await;
    let (actor, a, view) = opened(&rig, "大学英语四级", &[w1, w2, w3, w4], 4).await;
    let task = id_of(&view);

    // Nothing was tried: nothing to tell.
    assert_eq!(view["data"]["tried"], json!([]));
    passed(&rig, &actor.token, &task, w1).await;
    a_result(&rig, &actor.token, &task, w2, 2, false, A_MOMENT).await;
    given_up(&rig, &actor.token, &task, w3).await;

    // The page is opened again. It could not know by itself how the words
    // it no longer shows went the first time.
    let again = study(&rig, &actor.token).await;
    let tried = json!([
        {"word_id": w1, "clean": true},
        {"word_id": w2, "clean": false},
        {"word_id": w3, "clean": false},
    ]);
    assert_eq!(again["data"]["tried"], tried);

    // The word given up on is passed on its second go: the first try is what it was.
    passed(&rig, &actor.token, &task, w3).await;
    let after = study(&rig, &actor.token).await;
    assert_eq!(after["data"]["tried"], tried);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2, w3, w4]).await;
}

#[tokio::test]
async fn a_task_is_over_when_every_word_has_a_result() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (w3, _) = a_word(&rig.state.db, "three").await;
    let (actor, a, opened) = opened(&rig, "大学英语四级", &[w1, w2, w3], 3).await;
    let task = id_of(&opened);

    passed(&rig, &actor.token, &task, w1).await;
    assert_eq!(tasks_kept(&rig.state.db, actor.id).await, [(1, false)]);
    passed(&rig, &actor.token, &task, w2).await;
    assert_eq!(tasks_kept(&rig.state.db, actor.id).await, [(1, false)]);
    // The last word is given up on: the group is over all the same.
    let answer = given_up(&rig, &actor.token, &task, w3).await;

    assert_eq!(the_task(&answer)["finished"], true);
    assert_eq!(standing(&answer), [3, 0, 2, 2, 0, 3, 3 * A_MOMENT, 1]);
    assert_eq!(tasks_kept(&rig.state.db, actor.id).await, [(1, true)]);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2, w3]).await;
}

#[tokio::test]
async fn a_result_after_the_task_is_over_is_still_taken() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (actor, a, opened) = opened(&rig, "大学英语四级", &[w1, w2], 2).await;
    let task = id_of(&opened);
    passed(&rig, &actor.token, &task, w1).await;
    given_up(&rig, &actor.token, &task, w2).await;

    // The group is over; the word is tried once more before the page is left.
    let answer = passed(&rig, &actor.token, &task, w2).await;

    assert_eq!(the_task(&answer)["finished"], true);
    assert_eq!(standing(&answer), [2, 0, 2, 2, 0, 3, 3 * A_MOMENT, 0]);
    assert_eq!(
        the_records(&rig.state.db, &task).await.len(),
        3,
        "every practice has its record"
    );
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2]).await;
}

#[tokio::test]
async fn after_a_finished_task_comes_a_new_one() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (w3, _) = a_word(&rig.state.db, "three").await;
    let (w4, _) = a_word(&rig.state.db, "four").await;
    let (actor, a, opened) = opened(&rig, "大学英语四级", &[w1, w2, w3, w4], 2).await;
    let first = id_of(&opened);
    passed(&rig, &actor.token, &first, w1).await;
    given_up(&rig, &actor.token, &first, w2).await;

    let next = study(&rig, &actor.token).await;

    // A new task, the second of the day: the word that was not passed comes
    // back as a review, and the new words go on from where the last one was.
    assert_ne!(id_of(&next), first);
    assert_eq!(the_task(&next)["date"], today().to_string());
    assert_eq!(
        queue(&next),
        [
            (w3, "new".to_owned()),
            (w4, "new".to_owned()),
            (w2, "review".to_owned())
        ]
    );
    assert_eq!(standing(&next), [2, 1, 0, 0, 0, 0, 0, 3]);
    assert_eq!(
        tasks_kept(&rig.state.db, actor.id).await,
        [(1, true), (2, false)]
    );
    // Both words of the first task were started: the one passed and the one
    // given up on.
    assert_eq!(where_the_next_starts(&rig.state.db, actor.id, &a).await, 3);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2, w3, w4]).await;
}

#[tokio::test]
async fn a_review_of_another_dictionary_is_counted_under_the_one_being_studied() {
    let rig = rig().await;
    let (n1, _) = a_word(&rig.state.db, "new").await;
    let (x, _) = a_word(&rig.state.db, "xray").await;
    let current = a_built_in(&rig.state.db, "大学英语四级", &[n1]).await;
    let other = a_built_in(&rig.state.db, "大学英语六级", &[x]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &current, 5).await;
    add(&rig, &actor.token, &other, 5).await;
    a_card(&rig.state.db, actor.id, x, today()).await;
    let task = id_of(&study(&rig, &actor.token).await);

    let answer = passed(&rig, &actor.token, &task, x).await;

    // The new word of the task is still to be learned.
    assert_eq!(standing(&answer), [1, 1, 1, 0, 1, 0, A_MOMENT, 1]);
    assert_eq!(
        the_records(&rig.state.db, &task).await,
        [(
            x,
            "review".to_owned(),
            0,
            5,
            true,
            i32::try_from(A_MOMENT).expect("a moment")
        )]
    );
    // The day is written under the dictionary being studied, not the one the
    // word was learned in.
    assert_eq!(
        the_day(&rig.state.db, actor.id, today(), &current).await,
        Some((A_MOMENT, 1, 0, 1, 0))
    );
    assert_eq!(
        the_day(&rig.state.db, actor.id, today(), &other).await,
        None
    );
    // The place the other dictionary starts from is not moved by it.
    assert_eq!(
        where_the_next_starts(&rig.state.db, actor.id, &current).await,
        1
    );
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[current, other], &[n1, x]).await;
}

#[tokio::test]
async fn a_new_word_moves_the_pointer_one_step() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (w3, _) = a_word(&rig.state.db, "three").await;
    let (y, _) = a_word(&rig.state.db, "yak").await;
    let current = a_built_in(&rig.state.db, "大学英语四级", &[w1, w2, w3]).await;
    let other = a_built_in(&rig.state.db, "大学英语六级", &[y]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &current, 5).await;
    add(&rig, &actor.token, &other, 5).await;
    // The second word was started elsewhere; a card of the other dictionary's
    // is due.
    a_card(&rig.state.db, actor.id, w2, days_ahead(10)).await;
    a_card(&rig.state.db, actor.id, y, today()).await;
    let opened = study(&rig, &actor.token).await;
    let task = id_of(&opened);
    assert_eq!(
        queue(&opened),
        [
            (w1, "new".to_owned()),
            (w3, "new".to_owned()),
            (y, "review".to_owned())
        ]
    );

    // A review moves nothing.
    passed(&rig, &actor.token, &task, y).await;
    assert_eq!(
        where_the_next_starts(&rig.state.db, actor.id, &current).await,
        1
    );
    // A new word moves it to the place after its own, given up on or passed.
    given_up(&rig, &actor.token, &task, w1).await;
    assert_eq!(
        where_the_next_starts(&rig.state.db, actor.id, &current).await,
        2
    );
    passed(&rig, &actor.token, &task, w3).await;
    assert_eq!(
        where_the_next_starts(&rig.state.db, actor.id, &current).await,
        4
    );
    // And it does not move under the dictionary the review came from.
    assert_eq!(
        where_the_next_starts(&rig.state.db, actor.id, &other).await,
        1
    );
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[current, other], &[w1, w2, w3, y]).await;
}

#[tokio::test]
async fn a_word_not_in_the_task_is_refused() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (w3, _) = a_word(&rig.state.db, "three").await;
    let (stray, _) = a_word(&rig.state.db, "stray").await;
    let (actor, a, opened) = opened(&rig, "大学英语四级", &[w1, w2, w3], 2).await;
    let task = id_of(&opened);

    let (status, body) = send(
        &rig,
        &actor.token,
        &task,
        &telling(stray, 0, false, A_MOMENT),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "WORD_NOT_IN_TASK", "{body}");
    assert!(the_records(&rig.state.db, &task).await.is_empty());
    assert_eq!(counted(&rig.state.db, "biz_vocab_card", actor.id).await, 0);
    assert_eq!(counted(&rig.state.db, "biz_vocab_daily", actor.id).await, 0);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2, w3, stray]).await;
}

#[tokio::test]
async fn too_many_results_are_refused() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (actor, a, opened) = opened(&rig, "大学英语四级", &[w1, w2], 2).await;
    let task = id_of(&opened);

    // Two words, three records each: the first pass, and two more tries.
    for word in [w1, w2, w1, w2, w1, w2] {
        passed(&rig, &actor.token, &task, word).await;
    }
    let (status, body) = send(&rig, &actor.token, &task, &telling(w1, 0, false, A_MOMENT)).await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "TOO_MANY_RESULTS", "{body}");
    // The attempt that was refused was not kept.
    assert_eq!(counted(&rig.state.db, "biz_vocab_study", actor.id).await, 6);
    assert_eq!(the_records(&rig.state.db, &task).await.len(), 6);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2]).await;
}

#[tokio::test]
async fn the_daily_row_follows_the_clock_not_the_task() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (actor, a, opened) = opened(&rig, "大学英语四级", &[w1, w2], 2).await;
    let task = id_of(&opened);
    // The task was made yesterday…
    sqlx::query("UPDATE `biz_vocab_task` SET `task_date` = ? WHERE `public_id` = ?")
        .bind(days_ago(1))
        .bind(&task)
        .execute(&rig.state.db)
        .await
        .expect("the task was made yesterday");
    // …and yesterday has an entry of its own.
    sqlx::query(
        "INSERT INTO `biz_vocab_daily`
            (`user_id`, `stat_date`, `dictionary_id`, `study_ms`, `words_done`, `new_count`,
             `review_count`, `wrong_count`, `first_studied_at`, `last_studied_at`)
         VALUES (?, ?, ?, 500, 1, 1, 0, 0, NOW(3), NOW(3))",
    )
    .bind(actor.id)
    .bind(days_ago(1))
    .bind(a.id)
    .execute(&rig.state.db)
    .await
    .expect("yesterday's entry");

    passed(&rig, &actor.token, &task, w1).await;

    // What was studied was studied today, though the task was yesterday's.
    assert_eq!(
        the_day(&rig.state.db, actor.id, days_ago(1), &a).await,
        Some((500, 1, 1, 0, 0)),
        "yesterday is left as it was"
    );
    assert_eq!(
        the_day(&rig.state.db, actor.id, today(), &a).await,
        Some((A_MOMENT, 1, 1, 0, 0))
    );
    // Yesterday's task is not opened again: the page makes today's.
    let again = study(&rig, &actor.token).await;
    assert_ne!(the_task(&again)["id"], task);
    assert_eq!(the_task(&again)["date"], today().to_string());
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2]).await;
}

#[tokio::test]
async fn a_result_for_someone_elses_task_is_not_found() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (actor, a, opened) = opened(&rig, "大学英语四级", &[w1, w2], 2).await;
    let task = id_of(&opened);
    let other = new_user(&rig.state).await;

    let (status, body) = send(&rig, &other.token, &task, &telling(w1, 0, false, A_MOMENT)).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    // Nor is there a task that never was.
    let (status, body) = send(
        &rig,
        &actor.token,
        "not-a-task",
        &telling(w1, 0, false, A_MOMENT),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(the_records(&rig.state.db, &task).await.is_empty());
    clean_up(&rig.state, &[&actor, &other], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2]).await;
}

#[tokio::test]
async fn a_bad_result_is_refused() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (actor, a, opened) = opened(&rig, "大学英语四级", &[w1], 1).await;
    let task = id_of(&opened);

    for (field, said) in [
        ("attempt_id", json!("not-a-number")),
        ("wrong_count", json!(256)),
        ("wrong_count", json!(-1)),
        ("ms_spent", json!(-5)),
    ] {
        let mut told = telling(w1, 0, false, A_MOMENT);
        told[field] = said;
        let (status, answer) = send(&rig, &actor.token, &task, &told).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{field}: {answer}");
        assert_eq!(answer["code"], "VALIDATION_ERROR", "{field}: {answer}");
        assert_eq!(answer["data"]["field"], field, "{field}: {answer}");
    }
    assert!(
        the_records(&rig.state.db, &task).await.is_empty(),
        "a refused result keeps nothing"
    );

    // Both ends of the rule are inside it.
    for (wrong_count, quality) in [(0, 5), (255, 2)] {
        let answer = a_result(&rig, &actor.token, &task, w1, wrong_count, false, A_MOMENT).await;
        assert_eq!(answer["data"]["quality"], quality);
    }
    assert_eq!(the_records(&rig.state.db, &task).await.len(), 2);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1]).await;
}

#[tokio::test]
async fn a_word_counts_for_no_longer_than_the_limit() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let most = rig.state.config.vocab.max_word_ms;
    let (actor, a, opened) = opened(&rig, "大学英语四级", &[w1, w2], 2).await;
    let task = id_of(&opened);

    // A tab left open overnight.
    let answer = a_result(&rig, &actor.token, &task, w1, 0, false, 9_999_999).await;

    assert_eq!(the_task(&answer)["study_ms"], most);
    assert_eq!(
        the_day(&rig.state.db, actor.id, today(), &a).await,
        Some((most, 1, 1, 0, 0))
    );
    assert_eq!(
        the_records(&rig.state.db, &task).await[0].5,
        i32::try_from(most).expect("the limit fits in a column")
    );
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2]).await;
}

#[tokio::test]
async fn giving_up_counts_as_three_mistakes() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (actor, a, opened) = opened(&rig, "大学英语四级", &[w1, w2], 2).await;
    let task = id_of(&opened);

    // Two were typed wrong before the word was given up on.
    let answer = a_result(&rig, &actor.token, &task, w1, 2, true, A_MOMENT).await;

    assert_eq!(the_task(&answer)["wrong"], 3);
    assert_eq!(the_records(&rig.state.db, &task).await[0].2, 3);
    assert_eq!(
        the_card(&rig.state.db, actor.id, w1)
            .await
            .map(|card| card.6),
        Some(3),
        "the card's mistakes"
    );
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2]).await;
}

#[tokio::test]
async fn two_results_at_once_are_both_counted() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (w3, _) = a_word(&rig.state.db, "three").await;
    let (actor, a, opened) = opened(&rig, "大学英语四级", &[w1, w2, w3], 3).await;
    let task = id_of(&opened);
    let (for_one, for_other) = (
        telling(w1, 0, false, A_MOMENT),
        telling(w2, 1, false, A_MOMENT),
    );

    // Two tabs finish a word each, at the same moment.
    let (one, other) = tokio::join!(
        send(&rig, &actor.token, &task, &for_one),
        send(&rig, &actor.token, &task, &for_other)
    );

    assert_eq!(one.0, StatusCode::OK, "{}", one.1);
    assert_eq!(other.0, StatusCode::OK, "{}", other.1);
    // Neither answer was lost behind the other's: the task came to both.
    let after = study(&rig, &actor.token).await;
    assert_eq!(the_task(&after)["id"], task);
    assert_eq!(standing(&after), [3, 0, 2, 2, 0, 1, 2 * A_MOMENT, 1]);
    assert_eq!(the_records(&rig.state.db, &task).await.len(), 2);
    assert_eq!(
        the_day(&rig.state.db, actor.id, today(), &a).await,
        Some((2 * A_MOMENT, 2, 2, 0, 1))
    );
    assert_eq!(where_the_next_starts(&rig.state.db, actor.id, &a).await, 3);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2, w3]).await;
}

#[tokio::test]
async fn a_test_leaves_nothing_of_its_users() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (actor, a, opened) = opened(&rig, "大学英语四级", &[w1], 1).await;
    passed(&rig, &actor.token, &id_of(&opened), w1).await;
    for table in [
        "biz_vocab_card",
        "biz_vocab_task",
        "biz_vocab_study",
        "biz_vocab_daily",
    ] {
        assert_eq!(counted(&rig.state.db, table, actor.id).await, 1, "{table}");
    }

    clean_up(&rig.state, &[&actor], &[]).await;

    for table in [
        "biz_vocab_card",
        "biz_vocab_task",
        "biz_vocab_study",
        "biz_vocab_daily",
        "biz_vocab_my_dictionary",
    ] {
        assert_eq!(counted(&rig.state.db, table, actor.id).await, 0, "{table}");
    }
    forget(&rig.state.db, &[a], &[w1]).await;
}

#[tokio::test]
async fn prompt_time_is_visible_before_finishing_and_never_counted_twice() {
    let rig = rig().await;
    let (w, _) = a_word(&rig.state.db, "timer").await;
    let (actor, a, view) = opened(&rig, "累计时长", &[w], 1).await;
    let task = id_of(&view);
    let path = format!("/api/v1/vocab/tasks/{task}/elapsed");
    for ms in [2500, 9000, 2500, 9000] {
        answered(
            &rig,
            Method::POST,
            &actor.token,
            &path,
            Some(&json!({"word_id":w,"ms_spent":ms})),
            StatusCode::OK,
        )
        .await;
    }
    assert_eq!(
        the_day(&rig.state.db, actor.id, today(), &a).await,
        Some((9000, 0, 0, 0, 0))
    );
    assert!(the_records(&rig.state.db, &task).await.is_empty());
    let answer = a_result(&rig, &actor.token, &task, w, 0, false, 11000).await;
    assert_eq!(standing(&answer)[6], 11000);
    answered(
        &rig,
        Method::POST,
        &actor.token,
        &path,
        Some(&json!({"word_id":w,"ms_spent":13000})),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        the_day(&rig.state.db, actor.id, today(), &a).await,
        Some((11000, 1, 1, 0, 0))
    );
    sqlx::query("DELETE FROM biz_vocab_elapsed WHERE word_id=?")
        .bind(w)
        .execute(&rig.state.db)
        .await
        .unwrap();
    forget(&rig.state.db, &[a], &[w]).await;
    clean_up(&rig.state, &[&actor], &[]).await;
}

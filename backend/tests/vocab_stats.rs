//! The numbers of the vocabulary study, through the HTTP surface: what the
//! home page asks for at once (`GET /vocab/overview`), what the statistics
//! page shows (`GET /vocab/stats`), and the days (`GET /vocab/stats/days`).
//!
//! Every test makes words, dictionaries, cards and entries of its own, and
//! takes them away again. The tests run against the real `estudy_test` and
//! Redis.

#[allow(dead_code)]
mod common;

use axum::http::{Method, StatusCode};
use chrono::{DateTime, Local, NaiveDate, TimeZone, Utc};
use common::vocab::{
    Dictionary, Rig, a_built_in, a_card, a_word, add, answered, counted, days_ago, days_ahead,
    forget, one_holding, rig, say, study, the_task, today,
};
use common::*;
use serde_json::{Value, json};
use sqlx::MySqlPool;

const OVERVIEW: &str = "/api/v1/vocab/overview";
const STATS: &str = "/api/v1/vocab/stats";

/// What was done in an entry: time spent, words passed, of which new, of
/// which reviews, and mistakes.
#[derive(Debug, Clone, Copy)]
struct Done {
    study_ms: i64,
    words_done: i64,
    new_count: i64,
    review_count: i64,
    wrong_count: i64,
}

const NOTHING: Done = Done {
    study_ms: 0,
    words_done: 0,
    new_count: 0,
    review_count: 0,
    wrong_count: 0,
};

/// The five numbers as the pages say them.
fn said(done: Done) -> Value {
    json!({
        "study_ms": done.study_ms,
        "words_done": done.words_done,
        "new_count": done.new_count,
        "review_count": done.review_count,
        "wrong_count": done.wrong_count,
    })
}

/// An entry of a day under a dictionary, put straight into the database.
async fn a_day(db: &MySqlPool, user_id: i64, day: NaiveDate, dictionary: &Dictionary, done: Done) {
    a_day_started_at(db, user_id, day, dictionary, done, Utc::now()).await;
}

/// The same, with when the day's studying under that dictionary began.
async fn a_day_started_at(
    db: &MySqlPool,
    user_id: i64,
    day: NaiveDate,
    dictionary: &Dictionary,
    done: Done,
    first_studied_at: DateTime<Utc>,
) {
    sqlx::query(
        "INSERT INTO `biz_vocab_daily`
            (`user_id`, `stat_date`, `dictionary_id`, `study_ms`, `words_done`, `new_count`,
             `review_count`, `wrong_count`, `first_studied_at`, `last_studied_at`)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(user_id)
    .bind(day)
    .bind(dictionary.id)
    .bind(done.study_ms)
    .bind(done.words_done)
    .bind(done.new_count)
    .bind(done.review_count)
    .bind(done.wrong_count)
    .bind(first_studied_at)
    .bind(first_studied_at)
    .execute(db)
    .await
    .expect("a day's entry");
}

/// An hour of `day`, by the server's clock.
fn at_hour(day: NaiveDate, hour: u32) -> DateTime<Utc> {
    let time = day.and_hms_opt(hour, 0, 0).expect("an hour is a time");
    Local
        .from_local_datetime(&time)
        .earliest()
        .expect("an hour is a time here")
        .with_timezone(&Utc)
}

/// A dialogue session of the user's, over, the way `status` says.
async fn a_dialogue(db: &MySqlPool, user_id: i64, status: &str, finished: DateTime<Utc>) {
    sqlx::query(
        "INSERT INTO `biz_practice_session`
            (`public_id`, `user_id`, `source`, `category`, `difficulty`, `title_zh`, `title_en`,
             `setting_en`, `other_name`, `other_role`, `other_gender`, `other_look_en`,
             `player_role`, `goal_en`, `status`, `total_turns`, `model`, `prompt_version`,
             `generation_ms`, `input_tokens`, `output_tokens`, `retries`, `finished_at`)
         VALUES (?, ?, 'given', '餐饮', 'A2', '在餐厅', 'At a restaurant', 'A restaurant', 'Ada',
                 'a waiter', 'female', 'tall', 'a guest', 'order a meal', ?, 4, 'scripted', 1,
                 10, 10, 10, 0, ?)",
    )
    .bind(uuid::Uuid::now_v7().to_string())
    .bind(user_id)
    .bind(status)
    .bind(finished)
    .execute(db)
    .await
    .expect("a dialogue session");
}

async fn the_overview(rig: &Rig, token: &str) -> Value {
    answered(rig, Method::GET, token, OVERVIEW, None, StatusCode::OK).await
}

async fn the_statistics(rig: &Rig, token: &str) -> Value {
    answered(rig, Method::GET, token, STATS, None, StatusCode::OK).await
}

async fn the_days(rig: &Rig, token: &str, from: NaiveDate, to: NaiveDate) -> (StatusCode, Value) {
    say(
        rig,
        Method::GET,
        token,
        &format!("{STATS}/days?from={from}&to={to}"),
        None,
    )
    .await
}

/// Tell the task how the word went: passed, or given up on.
async fn a_result(rig: &Rig, token: &str, task: &str, word: i64, gave_up: bool) {
    answered(
        rig,
        Method::POST,
        token,
        &format!("/api/v1/vocab/tasks/{task}/results"),
        Some(&json!({
            "attempt_id": uuid::Uuid::now_v7().to_string(),
            "word_id": word,
            "wrong_count": 0,
            "gave_up": gave_up,
            "ms_spent": 2_000,
        })),
        StatusCode::OK,
    )
    .await;
}

/// A line of a list of days: the date, then the numbers.
fn a_day_line(day: NaiveDate, done: Done) -> Value {
    let mut line = said(done);
    line["date"] = json!(day.to_string());
    line
}

/// A line of a day's entries: the dictionary, then the numbers.
fn an_entry_line(dictionary: &Dictionary, name: &str, done: Done) -> Value {
    let mut line = said(done);
    line["dictionary_id"] = json!(dictionary.public_id);
    line["dictionary_name"] = json!(name);
    line
}

#[tokio::test]
async fn a_day_is_counted_once_however_many_dictionaries() {
    let rig = rig().await;
    let d1 = a_built_in(&rig.state.db, "大学英语四级", &[]).await;
    let d2 = a_built_in(&rig.state.db, "大学英语六级", &[]).await;
    let actor = new_user(&rig.state).await;
    a_day(
        &rig.state.db,
        actor.id,
        today(),
        &d1,
        Done {
            study_ms: 60_000,
            words_done: 3,
            new_count: 3,
            ..NOTHING
        },
    )
    .await;
    a_day(
        &rig.state.db,
        actor.id,
        today(),
        &d2,
        Done {
            study_ms: 30_000,
            words_done: 2,
            review_count: 2,
            wrong_count: 4,
            ..NOTHING
        },
    )
    .await;
    // The day before: time was spent, and nothing was passed. It is not a
    // day that counts.
    a_day(
        &rig.state.db,
        actor.id,
        days_ago(1),
        &d1,
        Done {
            study_ms: 5_000,
            wrong_count: 2,
            ..NOTHING
        },
    )
    .await;

    let shown = the_statistics(&rig, &actor.token).await;

    assert_eq!(
        shown["data"]["today"],
        said(Done {
            study_ms: 90_000,
            words_done: 5,
            new_count: 3,
            review_count: 2,
            wrong_count: 4
        })
    );
    assert_eq!(
        shown["data"]["total"],
        said(Done {
            study_ms: 95_000,
            words_done: 5,
            new_count: 3,
            review_count: 2,
            wrong_count: 6
        })
    );
    assert_eq!(
        shown["data"]["total_days"], 1,
        "one day, not one per dictionary"
    );
    let overview = the_overview(&rig, &actor.token).await;
    assert_eq!(overview["data"]["total_days"], 1);
    assert_eq!(overview["data"]["today"], shown["data"]["today"]);
    assert_eq!(overview["data"]["total"], shown["data"]["total"]);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[d1, d2], &[]).await;
}

#[tokio::test]
async fn a_stretch_of_days_has_its_days_and_gaps() {
    let rig = rig().await;
    let d1 = a_built_in(&rig.state.db, "大学英语四级", &[]).await;
    let d2 = a_built_in(&rig.state.db, "大学英语六级", &[]).await;
    let actor = new_user(&rig.state).await;
    a_day(
        &rig.state.db,
        actor.id,
        days_ago(5),
        &d1,
        Done {
            study_ms: 10_000,
            words_done: 1,
            new_count: 1,
            ..NOTHING
        },
    )
    .await;
    a_day(
        &rig.state.db,
        actor.id,
        days_ago(2),
        &d1,
        Done {
            study_ms: 20_000,
            words_done: 2,
            review_count: 2,
            wrong_count: 1,
            ..NOTHING
        },
    )
    .await;
    a_day(
        &rig.state.db,
        actor.id,
        days_ago(2),
        &d2,
        Done {
            study_ms: 30_000,
            words_done: 3,
            new_count: 3,
            ..NOTHING
        },
    )
    .await;
    // Time was spent on this day and no word was passed: it is not a day
    // that was studied on.
    a_day(
        &rig.state.db,
        actor.id,
        days_ago(4),
        &d1,
        Done {
            study_ms: 7_000,
            wrong_count: 3,
            ..NOTHING
        },
    )
    .await;
    // Outside the stretch that is asked for.
    a_day(
        &rig.state.db,
        actor.id,
        days_ago(20),
        &d1,
        Done {
            study_ms: 99_000,
            words_done: 9,
            new_count: 9,
            ..NOTHING
        },
    )
    .await;

    let (status, shown) = the_days(&rig, &actor.token, days_ago(10), today()).await;

    assert_eq!(status, StatusCode::OK, "{shown}");
    // Only the days something was done on, oldest first; a day is one line,
    // however many dictionaries its entries are under.
    assert_eq!(
        shown["data"],
        json!([
            a_day_line(
                days_ago(5),
                Done {
                    study_ms: 10_000,
                    words_done: 1,
                    new_count: 1,
                    ..NOTHING
                }
            ),
            a_day_line(
                days_ago(2),
                Done {
                    study_ms: 50_000,
                    words_done: 5,
                    new_count: 3,
                    review_count: 2,
                    wrong_count: 1
                }
            ),
        ])
    );
    // Both ends of the stretch count.
    let (status, shown) = the_days(&rig, &actor.token, days_ago(5), days_ago(2)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(shown["data"].as_array().expect("days").len(), 2);
    // A stretch with nothing in it is empty, not an error.
    let (status, shown) = the_days(&rig, &actor.token, days_ago(9), days_ago(6)).await;
    assert_eq!((status, shown["data"].clone()), (StatusCode::OK, json!([])));
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[d1, d2], &[]).await;
}

#[tokio::test]
async fn a_range_longer_than_a_year_is_refused() {
    let rig = rig().await;
    let actor = new_user(&rig.state).await;

    for (from, to, field) in [
        (days_ago(366), today(), "to"),
        (days_ago(3), days_ago(4), "to"),
    ] {
        let (status, shown) = the_days(&rig, &actor.token, from, to).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{from} to {to}: {shown}");
        assert_eq!(shown["code"], "VALIDATION_ERROR", "{shown}");
        assert_eq!(shown["data"]["field"], field, "{shown}");
    }
    // A year to the day is inside it.
    let (status, _) = the_days(&rig, &actor.token, days_ago(365), today()).await;
    assert_eq!(status, StatusCode::OK);
    // A shape that is not a date's is refused, and so is leaving an end out.
    for query in [
        format!("{STATS}/days?from=today&to={}", today()),
        format!("{STATS}/days?from={}", today()),
        format!("{STATS}/days?from={}&to=2026-12-32", days_ago(3)),
        format!("{STATS}/days"),
    ] {
        let (status, shown) = say(&rig, Method::GET, &actor.token, &query, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}: {shown}");
        assert_eq!(shown["code"], "VALIDATION_ERROR", "{query}: {shown}");
    }
    clean_up(&rig.state, &[&actor], &[]).await;
}

#[tokio::test]
async fn a_day_lists_one_entry_per_dictionary() {
    let rig = rig().await;
    let d1 = a_built_in(&rig.state.db, "大学英语四级", &[]).await;
    let d2 = a_built_in(&rig.state.db, "大学英语六级", &[]).await;
    let actor = new_user(&rig.state).await;
    // Under the sixth first, then under the fourth.
    a_day_started_at(
        &rig.state.db,
        actor.id,
        days_ago(1),
        &d2,
        Done {
            study_ms: 30_000,
            words_done: 3,
            new_count: 3,
            ..NOTHING
        },
        Utc.with_ymd_and_hms(2026, 1, 1, 1, 0, 0)
            .single()
            .expect("a moment"),
    )
    .await;
    a_day_started_at(
        &rig.state.db,
        actor.id,
        days_ago(1),
        &d1,
        Done {
            study_ms: 20_000,
            words_done: 2,
            review_count: 2,
            wrong_count: 1,
            ..NOTHING
        },
        Utc.with_ymd_and_hms(2026, 1, 1, 2, 0, 0)
            .single()
            .expect("a moment"),
    )
    .await;

    let shown = answered(
        &rig,
        Method::GET,
        &actor.token,
        &format!("{STATS}/days/{}", days_ago(1)),
        None,
        StatusCode::OK,
    )
    .await;

    // In the order they were studied that day.
    assert_eq!(
        shown["data"],
        json!([
            an_entry_line(
                &d2,
                "大学英语六级",
                Done {
                    study_ms: 30_000,
                    words_done: 3,
                    new_count: 3,
                    ..NOTHING
                }
            ),
            an_entry_line(
                &d1,
                "大学英语四级",
                Done {
                    study_ms: 20_000,
                    words_done: 2,
                    review_count: 2,
                    wrong_count: 1,
                    ..NOTHING
                }
            ),
        ])
    );
    // A day nothing was done on has nothing to list.
    let quiet = answered(
        &rig,
        Method::GET,
        &actor.token,
        &format!("{STATS}/days/{}", days_ago(9)),
        None,
        StatusCode::OK,
    )
    .await;
    assert_eq!(quiet["data"], json!([]));
    // A day that is no date at all is not there.
    for path in ["not-a-date", "2026-13-45", "20261211"] {
        let (status, shown) = say(
            &rig,
            Method::GET,
            &actor.token,
            &format!("{STATS}/days/{path}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}: {shown}");
    }
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[d1, d2], &[]).await;
}

#[tokio::test]
async fn the_overview_does_not_make_a_task() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (w3, _) = a_word(&rig.state.db, "three").await;
    let (x, _) = a_word(&rig.state.db, "xray").await;
    let current = a_built_in(&rig.state.db, "大学英语四级", &[w1, w2, w3]).await;
    let other = a_built_in(&rig.state.db, "大学英语六级", &[x]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &current, 7).await;
    add(&rig, &actor.token, &other, 5).await;
    a_card(&rig.state.db, actor.id, w2, today()).await;
    a_card(&rig.state.db, actor.id, x, days_ago(3)).await;
    a_card(&rig.state.db, actor.id, w1, days_ahead(1)).await;
    // Something was studied today, under the other dictionary.
    a_day(
        &rig.state.db,
        actor.id,
        today(),
        &other,
        Done {
            study_ms: 8_000,
            words_done: 1,
            review_count: 1,
            ..NOTHING
        },
    )
    .await;

    let shown = the_overview(&rig, &actor.token).await;

    let data = &shown["data"];
    assert_eq!(data["task"], Value::Null, "nothing is made by looking");
    assert_eq!(counted(&rig.state.db, "biz_vocab_task", actor.id).await, 0);
    // Every card that is due, from whichever dictionary, and however many.
    assert_eq!(data["due_review_count"], 2);
    assert_eq!(data["current"]["id"], current.public_id);
    assert_eq!(data["per_day"], 7);
    // Of the current dictionary's three words, two are started: one is left.
    assert_eq!(data["new_words_left"], 1);
    let mine: Vec<Value> = data["mine"]
        .as_array()
        .expect("mine")
        .iter()
        .map(|shown| shown["id"].clone())
        .collect();
    assert_eq!(mine, [json!(current.public_id), json!(other.public_id)]);
    assert_eq!(data["sets_finished_today"], 0);
    assert_eq!(data["today_for_current"], said(NOTHING));
    // What was done under the other dictionary is today's, not the current one's.
    assert_eq!(
        data["today"],
        said(Done {
            study_ms: 8_000,
            words_done: 1,
            review_count: 1,
            ..NOTHING
        })
    );
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[current, other], &[w1, w2, w3, x]).await;
}

#[tokio::test]
async fn the_overview_tells_a_finished_set_from_an_unfinished_one() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let current = a_built_in(&rig.state.db, "大学英语四级", &[w1, w2]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &current, 2).await;
    let opened = study(&rig, &actor.token).await;
    let task = the_task(&opened)["id"]
        .as_str()
        .expect("the task's id")
        .to_owned();

    // A set in hand: the page says which one.
    let data = the_overview(&rig, &actor.token).await;
    assert_eq!(data["data"]["task"]["id"], task);
    assert_eq!(data["data"]["task"]["remaining"], 2);
    assert_eq!(data["data"]["sets_finished_today"], 0);
    assert_eq!(data["data"]["today_for_current"], said(NOTHING));
    assert_eq!(counted(&rig.state.db, "biz_vocab_task", actor.id).await, 1);

    for word in [w1, w2] {
        answered(
            &rig,
            Method::POST,
            &actor.token,
            &format!("/api/v1/vocab/tasks/{task}/results"),
            Some(&json!({
                "attempt_id": uuid::Uuid::now_v7().to_string(),
                "word_id": word,
                "wrong_count": 0,
                "gave_up": false,
                "ms_spent": 2_000,
            })),
            StatusCode::OK,
        )
        .await;
    }

    // Over: the page says so with a set finished, and what the day came to.
    // Looking makes no second task.
    let data = the_overview(&rig, &actor.token).await;
    assert_eq!(data["data"]["task"], Value::Null, "the day's task is over");
    assert_eq!(data["data"]["sets_finished_today"], 1);
    assert_eq!(
        data["data"]["today_for_current"],
        said(Done {
            study_ms: 4_000,
            words_done: 2,
            new_count: 2,
            ..NOTHING
        })
    );
    assert_eq!(data["data"]["today"], data["data"]["today_for_current"]);
    assert_eq!(data["data"]["total_days"], 1);
    assert_eq!(
        data["data"]["new_words_left"], 0,
        "the dictionary is started through"
    );
    assert_eq!(counted(&rig.state.db, "biz_vocab_task", actor.id).await, 1);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[current], &[w1, w2]).await;
}

#[tokio::test]
async fn the_overview_counts_the_words_that_will_come_again() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let current = a_built_in(&rig.state.db, "大学英语四级", &[w1, w2]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &current, 2).await;
    let opened = study(&rig, &actor.token).await;
    let task = the_task(&opened)["id"]
        .as_str()
        .expect("the task's id")
        .to_owned();
    a_result(&rig, &actor.token, &task, w1, true).await;
    a_result(&rig, &actor.token, &task, w2, false).await;

    // The set is over, and one word of it is not remembered: the page says
    // how many will come round again. Giving up starts a card, so both words
    // are learned.
    let data = the_overview(&rig, &actor.token).await;
    assert_eq!(data["data"]["task"], Value::Null, "{data}");
    assert_eq!(data["data"]["unpassed_today"], 1, "{data}");
    assert_eq!(data["data"]["words_learned"], 2, "{data}");

    // The next set brings the word back. Passed there, it is remembered.
    let opened = study(&rig, &actor.token).await;
    let queue = opened["data"]["queue"].as_array().expect("the queue");
    assert_eq!(queue.len(), 1, "{opened}");
    assert_eq!(queue[0]["word_id"], w1);
    let next = the_task(&opened)["id"]
        .as_str()
        .expect("the next task's id")
        .to_owned();
    a_result(&rig, &actor.token, &next, w1, false).await;
    let data = the_overview(&rig, &actor.token).await;
    assert_eq!(data["data"]["unpassed_today"], 0, "{data}");
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[current], &[w1, w2]).await;
}

#[tokio::test]
async fn the_overview_counts_the_dialogue_sessions_of_today() {
    let rig = rig().await;
    let actor = new_user(&rig.state).await;
    let other = new_user(&rig.state).await;
    a_dialogue(&rig.state.db, actor.id, "completed", Utc::now()).await;
    // One in the small hours of today, by the server's clock. In a time zone
    // east of UTC that is still yesterday by UTC: the server's day is what
    // counts.
    a_dialogue(&rig.state.db, actor.id, "completed", at_hour(today(), 1)).await;
    a_dialogue(
        &rig.state.db,
        actor.id,
        "completed",
        at_hour(days_ago(1), 12),
    )
    .await;
    a_dialogue(&rig.state.db, actor.id, "abandoned", Utc::now()).await;
    a_dialogue(&rig.state.db, other.id, "completed", Utc::now()).await;

    let shown = the_overview(&rig, &actor.token).await;

    // Completed ones only, the user's own only, today's by the server's clock.
    let dialogue = json!({"completed_today": 2, "completed_total": 3, "daily_goal": 1});
    assert_eq!(shown["data"]["dialogue"], dialogue);
    assert_eq!(
        the_statistics(&rig, &actor.token).await["data"]["dialogue"],
        dialogue
    );
    clean_up(&rig.state, &[&actor, &other], &[]).await;
}

#[tokio::test]
async fn the_statistics_show_how_far_each_dictionary_is() {
    let rig = rig().await;
    let (a1, _) = a_word(&rig.state.db, "one").await;
    let (a2, _) = a_word(&rig.state.db, "two").await;
    let (a3, _) = a_word(&rig.state.db, "three").await;
    let (b1, _) = a_word(&rig.state.db, "four").await;
    let (b2, _) = a_word(&rig.state.db, "five").await;
    let (stray, _) = a_word(&rig.state.db, "stray").await;
    let first = a_built_in(&rig.state.db, "大学英语四级", &[a1, a2, a3]).await;
    let second = a_built_in(&rig.state.db, "大学英语六级", &[b1, b2]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &first, 5).await;
    add(&rig, &actor.token, &second, 5).await;
    a_card(&rig.state.db, actor.id, a1, days_ago(2)).await;
    a_card(&rig.state.db, actor.id, a2, days_ahead(9)).await;
    a_card(&rig.state.db, actor.id, b1, today()).await;
    // Learned somewhere else: in no dictionary of the user's.
    a_card(&rig.state.db, actor.id, stray, today()).await;
    // Another user's cards are not this one's learned words, even for a word
    // of a dictionary this one has.
    let other = new_user(&rig.state).await;
    a_card(&rig.state.db, other.id, a3, today()).await;

    let shown = the_statistics(&rig, &actor.token).await;

    let far = |dictionary: &Dictionary, name: &str, count: i64, learned: i64, due: i64| {
        json!({
            "dictionary_id": dictionary.public_id,
            "dictionary_name": name,
            "word_count": count,
            "learned": learned,
            "due_today": due,
        })
    };
    assert_eq!(
        shown["data"]["dictionaries"],
        json!([
            far(&first, "大学英语四级", 3, 2, 1),
            far(&second, "大学英语六级", 2, 1, 1),
        ])
    );
    // Each word once, and the one learned in no dictionary of the user's too.
    assert_eq!(shown["data"]["words_learned"], 4);
    assert_eq!(
        the_overview(&rig, &actor.token).await["data"]["words_learned"],
        4
    );
    clean_up(&rig.state, &[&actor, &other], &[]).await;
    forget(
        &rig.state.db,
        &[first, second],
        &[a1, a2, a3, b1, b2, stray],
    )
    .await;
}

#[tokio::test]
async fn the_overview_says_how_many_new_words_are_left() {
    let rig = rig().await;
    let words = [
        a_word(&rig.state.db, "one").await.0,
        a_word(&rig.state.db, "two").await.0,
        a_word(&rig.state.db, "three").await.0,
        a_word(&rig.state.db, "four").await.0,
    ];
    let current = a_built_in(&rig.state.db, "大学英语四级", &words).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &current, 5).await;
    // The first two are started, and the last: of four words one is left to
    // be taken as new.
    for word in [words[0], words[1], words[3]] {
        a_card(&rig.state.db, actor.id, word, days_ahead(4)).await;
    }

    let shown = the_overview(&rig, &actor.token).await;

    assert_eq!(shown["data"]["new_words_left"], 1, "{shown}");
    // With no dictionary being studied there is nothing to be left.
    let other = new_user(&rig.state).await;
    let shown = the_overview(&rig, &other.token).await;
    assert_eq!(shown["data"]["new_words_left"], 0);
    clean_up(&rig.state, &[&actor, &other], &[]).await;
    forget(&rig.state.db, &[current], &words).await;
}

#[tokio::test]
async fn without_a_dictionary_the_pages_are_empty_but_polite() {
    let rig = rig().await;
    let actor = new_user(&rig.state).await;
    let goal = i64::from(rig.state.config.vocab.per_day_default);
    let dialogue = json!({"completed_today": 0, "completed_total": 0, "daily_goal": 1});

    let shown = the_overview(&rig, &actor.token).await;
    assert_eq!(
        shown["data"],
        json!({
            "current": null,
            "per_day": goal,
            "new_words_left": 0,
            "due_review_count": 0,
            "task": null,
            "sets_finished_today": 0,
            "unpassed_today": 0,
            "today_for_current": said(NOTHING),
            "today": said(NOTHING),
            "total_days": 0,
            "total": said(NOTHING),
            "words_learned": 0,
            "mine": [],
            "dialogue": dialogue,
        })
    );

    let shown = the_statistics(&rig, &actor.token).await;
    assert_eq!(
        shown["data"],
        json!({
            "today": said(NOTHING),
            "total": said(NOTHING),
            "total_days": 0,
            "words_learned": 0,
            "dictionaries": [],
            "dialogue": dialogue,
        })
    );
    clean_up(&rig.state, &[&actor], &[]).await;
}

#[tokio::test]
async fn the_pages_take_their_own_permissions() {
    let rig = rig().await;
    let (studier, studier_role) = one_holding(&rig.state, &["vocab:study:view"]).await;
    let (counter, counter_role) = one_holding(&rig.state, &["vocab:stats:view"]).await;

    // The home page is the studier's; the statistics are the counter's.
    let (status, _) = say(&rig, Method::GET, &studier.token, OVERVIEW, None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, shown) = say(&rig, Method::GET, &studier.token, STATS, None).await;
    assert_eq!(
        (status, shown["code"].clone()),
        (StatusCode::FORBIDDEN, json!("FORBIDDEN"))
    );
    let (status, _) = say(&rig, Method::GET, &counter.token, STATS, None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = say(
        &rig,
        Method::GET,
        &counter.token,
        &format!("{STATS}/days?from={}&to={}", days_ago(3), today()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = say(&rig, Method::GET, &counter.token, OVERVIEW, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // What one user studied is nobody else's to add up.
    let d = a_built_in(&rig.state.db, "大学英语四级", &[]).await;
    a_day(
        &rig.state.db,
        studier.id,
        today(),
        &d,
        Done {
            study_ms: 1_000,
            words_done: 1,
            new_count: 1,
            ..NOTHING
        },
    )
    .await;
    assert_eq!(
        the_statistics(&rig, &counter.token).await["data"]["today"],
        said(NOTHING)
    );
    clean_up(
        &rig.state,
        &[&studier, &counter],
        &[studier_role, counter_role],
    )
    .await;
    forget(&rig.state.db, &[d], &[]).await;
}

#[tokio::test]
async fn a_test_leaves_nothing_of_its_users() {
    let rig = rig().await;
    let d = a_built_in(&rig.state.db, "大学英语四级", &[]).await;
    let actor = new_user(&rig.state).await;
    a_day(
        &rig.state.db,
        actor.id,
        today(),
        &d,
        Done {
            study_ms: 1_000,
            words_done: 1,
            new_count: 1,
            ..NOTHING
        },
    )
    .await;
    a_dialogue(&rig.state.db, actor.id, "completed", Utc::now()).await;
    assert_eq!(counted(&rig.state.db, "biz_vocab_daily", actor.id).await, 1);
    assert_eq!(
        counted(&rig.state.db, "biz_practice_session", actor.id).await,
        1
    );

    clean_up(&rig.state, &[&actor], &[]).await;

    assert_eq!(counted(&rig.state.db, "biz_vocab_daily", actor.id).await, 0);
    assert_eq!(
        counted(&rig.state.db, "biz_practice_session", actor.id).await,
        0
    );
    forget(&rig.state.db, &[d], &[]).await;
}

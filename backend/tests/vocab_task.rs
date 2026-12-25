//! Today's task of the vocabulary study, through the HTTP surface: what
//! opening the study page gives, and what a task is made of.
//!
//! Every test makes words, dictionaries and cards of its own, and takes them
//! away again. The tests run against the real `estudy_test` and Redis.

#[allow(dead_code)]
mod common;

use axum::http::{Method, StatusCode};
use common::vocab::{
    STUDY, a_built_in, a_card, a_word, add, answered, counted, days_ago, days_ahead, forget,
    make_current, mine_uri, queue, rig, say, standing, study, studying_from, tasks_kept, the_task,
    today,
};
use common::*;
use serde_json::{Value, json};

#[tokio::test]
async fn a_first_task_holds_the_new_words_from_the_start() {
    let rig = rig().await;
    let (w1, s1) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (w3, _) = a_word(&rig.state.db, "three").await;
    let (w4, _) = a_word(&rig.state.db, "four").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1, w2, w3, w4]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &a, 3).await;

    let view = study(&rig, &actor.token).await;

    let task = the_task(&view);
    assert!(
        uuid::Uuid::parse_str(task["id"].as_str().unwrap()).is_ok(),
        "{task}"
    );
    assert_eq!(task["date"], today().to_string());
    assert_eq!(task["dictionary_id"], a.public_id);
    assert_eq!(task["dictionary_name"], "大学英语四级");
    assert_eq!(standing(&view), [3, 0, 0, 0, 0, 0, 0, 3]);
    assert_eq!(task["finished"], false);
    assert_eq!(
        queue(&view),
        [
            (w1, "new".to_owned()),
            (w2, "new".to_owned()),
            (w3, "new".to_owned())
        ]
    );
    assert_eq!(
        view["data"]["queue"][0],
        json!({
            "word_id": w1,
            "headword": s1,
            "phonetic": "zu:",
            "meaning": [{"pos": "vt.", "zh": "取消"}],
            "definition": null,
            "forms": [],
            "frequency_rank": null,
            "exam_tags": "",
            "sentence_en": null,
            "sentence_zh": null,
            "kind": "new",
        })
    );

    // One task is kept, the first of the dictionary's day, holding its three
    // words in the order they are learned. The place the next task starts
    // from has not moved: nothing was studied yet.
    let kept: (i32, Value, Value) = sqlx::query_as(
        "SELECT `seq`, `new_ids_json`, `review_ids_json` FROM `biz_vocab_task` WHERE `user_id` = ?",
    )
    .bind(actor.id)
    .fetch_one(&rig.state.db)
    .await
    .expect("the task");
    assert_eq!(kept, (1, json!([w1, w2, w3]), json!([])));
    let next: i32 = sqlx::query_scalar(
        "SELECT `next_position` FROM `biz_vocab_my_dictionary` WHERE `user_id` = ?",
    )
    .bind(actor.id)
    .fetch_one(&rig.state.db)
    .await
    .expect("where the next task starts");
    assert_eq!(next, 1);

    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2, w3, w4]).await;
}

#[tokio::test]
async fn only_what_is_left_is_taken() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (w3, _) = a_word(&rig.state.db, "three").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1, w2, w3]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &a, 7).await;
    a_card(&rig.state.db, actor.id, w1, days_ahead(10)).await;

    // The goal asks for seven; two are left before it.
    let view = study(&rig, &actor.token).await;

    assert_eq!(
        queue(&view),
        [(w2, "new".to_owned()), (w3, "new".to_owned())]
    );
    assert_eq!(standing(&view), [2, 0, 0, 0, 0, 0, 0, 2]);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2, w3]).await;
}

#[tokio::test]
async fn a_word_with_a_card_is_never_new() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (w3, _) = a_word(&rig.state.db, "three").await;
    let (w4, _) = a_word(&rig.state.db, "four").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1, w2, w3, w4]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &a, 3).await;
    // Started somewhere else, and not due for days.
    a_card(&rig.state.db, actor.id, w2, days_ahead(10)).await;

    let view = study(&rig, &actor.token).await;

    // It is passed over, and the goal is still met: the third place goes to
    // the fourth word.
    assert_eq!(
        queue(&view),
        [
            (w1, "new".to_owned()),
            (w3, "new".to_owned()),
            (w4, "new".to_owned())
        ]
    );
    assert_eq!(standing(&view)[..2], [3, 0]);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2, w3, w4]).await;
}

#[tokio::test]
async fn a_word_that_was_not_passed_comes_back_as_a_review() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (w3, _) = a_word(&rig.state.db, "three").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1, w2, w3]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &a, 2).await;
    // Started before, and not passed: its card is due today.
    a_card(&rig.state.db, actor.id, w1, today()).await;

    let view = study(&rig, &actor.token).await;

    // It is not new any more, and comes after the new words.
    assert_eq!(
        queue(&view),
        [
            (w2, "new".to_owned()),
            (w3, "new".to_owned()),
            (w1, "review".to_owned())
        ]
    );
    assert_eq!(standing(&view), [2, 1, 0, 0, 0, 0, 0, 3]);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2, w3]).await;
}

#[tokio::test]
async fn due_cards_come_as_review_the_oldest_first() {
    let rig = rig().await;
    let (n1, _) = a_word(&rig.state.db, "new").await;
    let (x, _) = a_word(&rig.state.db, "xray").await;
    let (y, _) = a_word(&rig.state.db, "yak").await;
    let (z, _) = a_word(&rig.state.db, "zebra").await;
    let (later, _) = a_word(&rig.state.db, "late").await;
    let current = a_built_in(&rig.state.db, "大学英语四级", &[n1]).await;
    let other = a_built_in(&rig.state.db, "大学英语六级", &[x, y, z, later]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &current, 5).await;
    add(&rig, &actor.token, &other, 5).await;
    a_card(&rig.state.db, actor.id, x, days_ago(3)).await;
    a_card(&rig.state.db, actor.id, y, today()).await;
    a_card(&rig.state.db, actor.id, z, days_ago(1)).await;
    a_card(&rig.state.db, actor.id, later, days_ahead(1)).await;

    let view = study(&rig, &actor.token).await;

    // Three days overdue, then yesterday's, then today's. Tomorrow's is left
    // for tomorrow.
    assert_eq!(
        queue(&view),
        [
            (n1, "new".to_owned()),
            (x, "review".to_owned()),
            (z, "review".to_owned()),
            (y, "review".to_owned())
        ]
    );
    assert_eq!(standing(&view)[..2], [1, 3]);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[current, other], &[n1, x, y, z, later]).await;
}

#[tokio::test]
async fn the_current_dictionary_is_reviewed_first() {
    let rig = rig().await;
    let (n1, _) = a_word(&rig.state.db, "new").await;
    let (y, _) = a_word(&rig.state.db, "yak").await;
    let (x, _) = a_word(&rig.state.db, "xray").await;
    let first = a_built_in(&rig.state.db, "大学英语四级", &[n1, y]).await;
    let second = a_built_in(&rig.state.db, "大学英语六级", &[x]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &first, 1).await;
    add(&rig, &actor.token, &second, 1).await;
    a_card(&rig.state.db, actor.id, y, days_ago(2)).await;
    a_card(&rig.state.db, actor.id, x, days_ago(5)).await;

    // While the first is the one studied, its word comes before a older one
    // of the other dictionary's.
    let view = study(&rig, &actor.token).await;
    assert_eq!(
        queue(&view),
        [
            (n1, "new".to_owned()),
            (y, "review".to_owned()),
            (x, "review".to_owned())
        ]
    );

    make_current(&rig, &actor.token, &second).await;
    let view = study(&rig, &actor.token).await;

    // With the other one current there is nothing new to take from it, and
    // the card that has waited longest comes first.
    assert_eq!(
        queue(&view),
        [(x, "review".to_owned()), (y, "review".to_owned())]
    );
    assert_eq!(standing(&view)[..2], [0, 2]);
    assert_eq!(the_task(&view)["dictionary_name"], "大学英语六级");
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[first, second], &[n1, y, x]).await;
}

#[tokio::test]
async fn reviews_are_capped_at_three_times_the_daily_goal() {
    let rig = rig().await;
    let (n1, _) = a_word(&rig.state.db, "new").await;
    let mut old = Vec::new();
    for _ in 0..9 {
        old.push(a_word(&rig.state.db, "old").await.0);
    }
    let current = a_built_in(&rig.state.db, "大学英语四级", &[n1]).await;
    let other = a_built_in(&rig.state.db, "大学英语六级", &old).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &current, 2).await;
    add(&rig, &actor.token, &other, 2).await;
    // The first has waited longest.
    for (index, word) in old.iter().enumerate() {
        let waited = 20 - i64::try_from(index).expect("a count");
        a_card(&rig.state.db, actor.id, *word, days_ago(waited)).await;
    }

    let view = study(&rig, &actor.token).await;

    // Twice three is six: the six that have waited longest.
    let mut expected = vec![(n1, "new".to_owned())];
    expected.extend(old[..6].iter().map(|word| (*word, "review".to_owned())));
    assert_eq!(queue(&view), expected);
    assert_eq!(standing(&view)[..2], [1, 6]);
    clean_up(&rig.state, &[&actor], &[]).await;
    let mut words = vec![n1];
    words.extend_from_slice(&old);
    forget(&rig.state.db, &[current, other], &words).await;
}

#[tokio::test]
async fn an_unfinished_task_is_taken_up_again() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (w3, _) = a_word(&rig.state.db, "three").await;
    let (w4, _) = a_word(&rig.state.db, "four").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1, w2, w3, w4]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &a, 3).await;
    let first = study(&rig, &actor.token).await;

    // A card falls due, and the daily goal changes: the task is the one
    // already made, word for word.
    a_card(&rig.state.db, actor.id, w4, today()).await;
    answered(
        &rig,
        Method::PATCH,
        &actor.token,
        &mine_uri(&a.public_id),
        Some(&json!({ "per_day": 5 })),
        StatusCode::OK,
    )
    .await;
    let again = study(&rig, &actor.token).await;

    assert_eq!(the_task(&again)["id"], the_task(&first)["id"]);
    assert_eq!(queue(&again), queue(&first));
    // The new goal is for the task after this one.
    assert_eq!(standing(&again)[0], 3);
    assert_eq!(tasks_kept(&rig.state.db, actor.id).await, [(1, false)]);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2, w3, w4]).await;
}

#[tokio::test]
async fn two_tabs_opening_at_once_get_one_task() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (w3, _) = a_word(&rig.state.db, "three").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1, w2, w3]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &a, 3).await;

    let (first, second) = tokio::join!(
        say(&rig, Method::GET, &actor.token, STUDY, None),
        say(&rig, Method::GET, &actor.token, STUDY, None)
    );

    assert_eq!(first.0, StatusCode::OK, "{}", first.1);
    assert_eq!(second.0, StatusCode::OK, "{}", second.1);
    assert_eq!(the_task(&second.1)["id"], the_task(&first.1)["id"]);
    assert_eq!(queue(&second.1), queue(&first.1));
    assert_eq!(tasks_kept(&rig.state.db, actor.id).await, [(1, false)]);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2, w3]).await;
}

#[tokio::test]
async fn a_task_of_yesterday_is_not_opened_again() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1, w2]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &a, 2).await;
    // Yesterday's, never finished: the word it held that was not studied is
    // still where it was.
    sqlx::query(
        "INSERT INTO `biz_vocab_task`
            (`public_id`, `user_id`, `dictionary_id`, `task_date`, `seq`, `new_ids_json`,
             `review_ids_json`, `new_total`, `review_total`)
         VALUES (?, ?, ?, ?, 1, ?, '[]', 1, 0)",
    )
    .bind(uuid::Uuid::now_v7().to_string())
    .bind(actor.id)
    .bind(a.id)
    .bind(days_ago(1))
    .bind(json!([w1]))
    .execute(&rig.state.db)
    .await
    .expect("yesterday's task");

    let view = study(&rig, &actor.token).await;

    assert_eq!(the_task(&view)["date"], today().to_string());
    assert_eq!(
        queue(&view),
        [(w1, "new".to_owned()), (w2, "new".to_owned())]
    );
    assert_eq!(
        tasks_kept(&rig.state.db, actor.id).await,
        [(1, false), (1, false)]
    );
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2]).await;
}

#[tokio::test]
async fn a_finished_task_of_today_is_followed_by_a_second() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1, w2]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &a, 1).await;
    // Today's first, finished: its word was passed, and is not due again.
    sqlx::query(
        "INSERT INTO `biz_vocab_task`
            (`public_id`, `user_id`, `dictionary_id`, `task_date`, `seq`, `new_ids_json`,
             `review_ids_json`, `new_total`, `review_total`, `done`, `finished_at`)
         VALUES (?, ?, ?, ?, 1, ?, '[]', 1, 0, 1, NOW(3))",
    )
    .bind(uuid::Uuid::now_v7().to_string())
    .bind(actor.id)
    .bind(a.id)
    .bind(today())
    .bind(json!([w1]))
    .execute(&rig.state.db)
    .await
    .expect("today's first task");
    studying_from(&rig.state.db, actor.id, &a, 2).await;

    let view = study(&rig, &actor.token).await;

    // Each dictionary's day counts its tasks from 1: this is the second.
    assert_eq!(queue(&view), [(w2, "new".to_owned())]);
    assert_eq!(
        tasks_kept(&rig.state.db, actor.id).await,
        [(1, true), (2, false)]
    );
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2]).await;
}

#[tokio::test]
async fn without_a_current_dictionary_it_says_so() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let actor = new_user(&rig.state).await;

    // With no dictionary at all.
    let refused = answered(
        &rig,
        Method::GET,
        &actor.token,
        STUDY,
        None,
        StatusCode::CONFLICT,
    )
    .await;
    assert_eq!(refused["code"], "NO_CURRENT_DICTIONARY", "{refused}");
    assert!(
        refused["message"]
            .as_str()
            .unwrap()
            .contains("先选一本词典"),
        "{refused}"
    );

    // With one that is not the one being studied.
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1]).await;
    add(&rig, &actor.token, &a, 3).await;
    answered(
        &rig,
        Method::PATCH,
        &actor.token,
        &mine_uri(&a.public_id),
        Some(&json!({ "make_current": false })),
        StatusCode::OK,
    )
    .await;
    let refused = answered(
        &rig,
        Method::GET,
        &actor.token,
        STUDY,
        None,
        StatusCode::CONFLICT,
    )
    .await;
    assert_eq!(refused["code"], "NO_CURRENT_DICTIONARY", "{refused}");
    assert_eq!(counted(&rig.state.db, "biz_vocab_task", actor.id).await, 0);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1]).await;
}

#[tokio::test]
async fn a_finished_dictionary_gives_only_reviews() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1, w2]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &a, 5).await;
    // Every word of it was started: the next new word is looked for past
    // the last.
    studying_from(&rig.state.db, actor.id, &a, 3).await;
    a_card(&rig.state.db, actor.id, w1, today()).await;

    let view = study(&rig, &actor.token).await;

    assert_eq!(queue(&view), [(w1, "review".to_owned())]);
    assert_eq!(standing(&view)[..2], [0, 1]);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2]).await;
}

#[tokio::test]
async fn a_dictionary_with_nothing_left_says_so_and_makes_no_task() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1, w2]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &a, 5).await;
    studying_from(&rig.state.db, actor.id, &a, 3).await;

    let refused = answered(
        &rig,
        Method::GET,
        &actor.token,
        STUDY,
        None,
        StatusCode::CONFLICT,
    )
    .await;

    assert_eq!(refused["code"], "NOTHING_TO_STUDY", "{refused}");
    assert!(
        refused["message"].as_str().unwrap().contains("学完"),
        "{refused}"
    );
    // An empty task would read as a group that was walked through.
    assert_eq!(counted(&rig.state.db, "biz_vocab_task", actor.id).await, 0);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2]).await;
}

#[tokio::test]
async fn nobody_sees_another_users_task() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let (w3, _) = a_word(&rig.state.db, "three").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1, w2, w3]).await;
    let mine = new_user(&rig.state).await;
    let theirs = new_user(&rig.state).await;
    add(&rig, &mine.token, &a, 3).await;
    add(&rig, &theirs.token, &a, 3).await;
    let first = study(&rig, &mine.token).await;

    // The first started a word; that reaches nobody else's task.
    a_card(&rig.state.db, mine.id, w1, today()).await;
    let other = study(&rig, &theirs.token).await;
    let again = study(&rig, &mine.token).await;

    assert_ne!(the_task(&other)["id"], the_task(&first)["id"]);
    assert_eq!(
        queue(&other),
        [
            (w1, "new".to_owned()),
            (w2, "new".to_owned()),
            (w3, "new".to_owned())
        ]
    );
    assert_eq!(queue(&again), queue(&first));
    clean_up(&rig.state, &[&mine, &theirs], &[]).await;
    forget(&rig.state.db, &[a], &[w1, w2, w3]).await;
}

#[tokio::test]
async fn the_study_page_takes_its_own_permission() {
    let rig = rig().await;
    let actor = new_user(&rig.state).await;
    sqlx::query("DELETE FROM `sys_user_role` WHERE `user_id` = ?")
        .bind(actor.id)
        .execute(&rig.state.db)
        .await
        .expect("drop the learner role");
    announce_change(&rig.state).await;

    let (status, body) = say(&rig, Method::GET, &actor.token, STUDY, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "FORBIDDEN");

    // A learner is let in from the start: with no dictionary the page says
    // so, rather than refusing.
    let learner = new_user(&rig.state).await;
    let (status, body) = say(&rig, Method::GET, &learner.token, STUDY, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "NO_CURRENT_DICTIONARY", "{body}");
    clean_up(&rig.state, &[&actor, &learner], &[]).await;
}

#[tokio::test]
async fn a_test_leaves_nothing_of_its_users() {
    let rig = rig().await;
    let (w1, _) = a_word(&rig.state.db, "one").await;
    let (w2, _) = a_word(&rig.state.db, "two").await;
    let a = a_built_in(&rig.state.db, "大学英语四级", &[w1, w2]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &a, 3).await;
    a_card(&rig.state.db, actor.id, w1, days_ahead(10)).await;
    study(&rig, &actor.token).await;
    assert_eq!(counted(&rig.state.db, "biz_vocab_task", actor.id).await, 1);
    assert_eq!(counted(&rig.state.db, "biz_vocab_card", actor.id).await, 1);

    clean_up(&rig.state, &[&actor], &[]).await;

    for table in [
        "biz_vocab_task",
        "biz_vocab_card",
        "biz_vocab_study",
        "biz_vocab_daily",
        "biz_vocab_my_dictionary",
    ] {
        assert_eq!(counted(&rig.state.db, table, actor.id).await, 0, "{table}");
    }
    forget(&rig.state.db, &[a], &[w1, w2]).await;
}

#[tokio::test]
async fn smart_study_uses_the_open_book_and_keeps_memory_history() {
    let rig = rig().await;
    let pool = &rig.state.db;
    for _ in 0..2 {
        estudy_backend::vocab::typewords::install(pool)
            .await
            .unwrap();
    }
    let (id, public_id): (i64, String) = sqlx::query_as(
        "SELECT id,public_id FROM biz_vocab_dictionary WHERE built_in_key='tw_cet4'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let d = common::vocab::Dictionary { id, public_id };
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &d, 7).await;
    let url = format!("{STUDY}?smart=true");
    let view = answered(&rig, Method::GET, &actor.token, &url, None, StatusCode::OK).await;
    assert_eq!(view["data"]["queue"][0]["headword"], "cancel");
    assert!(view["data"]["queue"][0]["extra"]["sentences"][0]["c"].is_string());
    let task = the_task(&view)["id"].as_str().unwrap();
    let word = queue(&view)[0].0;
    let results = format!("/api/v1/vocab/tasks/{task}/results");
    let result=answered(&rig,Method::POST,&actor.token,&results,Some(&json!({"word_id":word,"attempt_id":uuid::Uuid::now_v7().to_string(),"wrong_count":4,"gave_up":false,"ms_spent":3000,"fsrs_minutes":11520})),StatusCode::OK).await;
    assert_eq!(result["data"]["due_date"], days_ahead(8).to_string());
    sqlx::query("UPDATE biz_vocab_task SET finished_at=UTC_TIMESTAMP() WHERE user_id=?")
        .bind(actor.id)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE biz_vocab_card SET due_date=? WHERE user_id=?")
        .bind(today())
        .bind(actor.id)
        .execute(pool)
        .await
        .unwrap();
    let again = answered(&rig, Method::GET, &actor.token, &url, None, StatusCode::OK).await;
    assert_eq!(again["data"]["memory"][0]["mistakes"], 4);
    assert_eq!(again["data"]["memory"][0]["word_id"], word);
    #[cfg(target_os = "macos")]
    {
        let clip = answered(
            &rig,
            Method::POST,
            &actor.token,
            "/api/v1/vocab/voice",
            Some(&json!({"text":"The customer called to cancel.","voice":"Samantha"})),
            StatusCode::OK,
        )
        .await;
        assert!(clip["data"]["wav"].as_str().unwrap().starts_with("UklG"));
    }
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(pool, &[d], &[]).await;
    sqlx::query("DELETE FROM biz_vocab_word WHERE lookup LIKE 'tw:%'")
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn review_and_new_sessions_resume_independently() {
    let rig = rig().await;
    let db = &rig.state.db;
    let (a, _) = a_word(db, "apple").await;
    let (b, _) = a_word(db, "berry").await;
    let book = a_built_in(db, "复习室", &[a, b]).await;
    let actor = new_user(&rig.state).await;
    add(&rig, &actor.token, &book, 5).await;
    let review = format!("{STUDY}?review=true");
    let fresh = format!("{STUDY}?review=false");
    let empty = answered(
        &rig,
        Method::GET,
        &actor.token,
        &review,
        None,
        StatusCode::CONFLICT,
    )
    .await;
    assert_eq!(empty["code"], "NO_DUE_REVIEWS");
    assert_eq!(counted(db, "biz_vocab_task", actor.id).await, 0);
    a_card(db, actor.id, a, today()).await;
    for _ in 0..2 {
        let due = answered(
            &rig,
            Method::GET,
            &actor.token,
            &review,
            None,
            StatusCode::OK,
        )
        .await;
        assert_eq!(queue(&due), [(a, "review".to_owned())]);
        let new = answered(
            &rig,
            Method::GET,
            &actor.token,
            &fresh,
            None,
            StatusCode::OK,
        )
        .await;
        assert_eq!(queue(&new), [(b, "new".to_owned())]);
    }
    assert_eq!(counted(db, "biz_vocab_task", actor.id).await, 2);
    clean_up(&rig.state, &[&actor], &[]).await;
    forget(db, &[book], &[a, b]).await;
}
